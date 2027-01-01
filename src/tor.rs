//! Tor routing for Naut.
// CDN
use crate::Result;
use arti_client::{
    BootstrapBehavior, DataStream, IsolationToken, StreamPrefs, TorClient,
    config::TorClientConfigBuilder,
};

type Client = TorClient<tor_rtcompat::PreferredRuntime>;
use serde::Serialize;
use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU16, AtomicU64, Ordering},
    },
    task::{Context, Poll},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::watch,
};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, Microsoft::Web::WebView2::Win32::ICoreWebView2Settings2, take_pwstr,
    wait_with_pump,
};
use windows::core::{HSTRING, Interface, PWSTR};
use wry::{WebView, WebViewExtWindows};

pub const GUARD_SCRIPT: &str = include_str!("tor_guard.js");

pub const TOR_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(150);
const BOOTSTRAP_TIMEOUT: Duration = Duration::from_secs(180);
const SAFE_TOR_PORTS: &[u16] = &[80, 443, 8080, 8443];

static PROXY_PORT: AtomicU16 = AtomicU16::new(0);
static TOR_REQUESTED: AtomicBool = AtomicBool::new(false);


/// Tor or its kill switch is on, so nothing may connect outside the proxy.
/// This also holds when the Tor service itself could not start.
pub fn direct_traffic_blocked() -> bool {
    TOR_REQUESTED.load(Ordering::SeqCst)
}

pub fn proxy_port() -> u16 {
    PROXY_PORT.load(Ordering::SeqCst)
}

#[derive(Clone)]
enum Phase {
    Off,
    Connecting { fraction: u8, blocked: bool },
    Connected,
    Failed,
}


#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Info {
    pub available: bool,
    pub phase: &'static str,
    pub fraction: u8,
    pub blocking: bool,
    pub message: String,
}

type Notify = Arc<dyn Fn() + Send + Sync>;

struct DohCache {
    entries: HashMap<String, (Vec<IpAddr>, Instant)>,
}

impl DohCache {
    fn get(&self, host: &str) -> Option<Vec<IpAddr>> {
        let (ips, expires) = self.entries.get(host)?;
        (Instant::now() < *expires).then(|| ips.clone())
    }
    fn insert(&mut self, host: String, ips: Vec<IpAddr>) {
        let now = Instant::now();
        if self.entries.len() >= 256 {
            self.entries.retain(|_, (_, expires)| now < *expires);
            if self.entries.len() >= 256 && !self.entries.contains_key(&host)
                && let Some(oldest) = self.entries.iter().min_by_key(|(_, (_, expires))| *expires)
                    .map(|(key, _)| key.clone())
            {
                self.entries.remove(&oldest);
            }
        }
        self.entries.insert(host, (ips, now + Duration::from_secs(60)));
    }
}

// Requests for the same origin often arrive together. Share only work in
// progress, keeping ports and DNS policies separate and no new history.
type LookupKey = (String, u16, bool);
type LookupResult = std::result::Result<Vec<SocketAddr>, String>;
type LookupCell = Arc<tokio::sync::OnceCell<LookupResult>>;
#[derive(Default)]
struct Lookups {
    entries: Mutex<HashMap<LookupKey, (usize, LookupCell)>>,
}

impl Lookups {
    async fn resolve<F>(&self, key: LookupKey, lookup: impl FnOnce() -> F) -> LookupResult
    where
        F: std::future::Future<Output = LookupResult>,
    {
        struct Waiter<'a> {
            pool: &'a Lookups,
            key: LookupKey,
        }
        impl Drop for Waiter<'_> {
            fn drop(&mut self) {
                let mut active = self.pool.entries.lock().unwrap();
                let (count, _) = active.get_mut(&self.key).unwrap();
                *count -= 1;
                if *count == 0 {
                    active.remove(&self.key);
                }
            }
        }
        let cell = {
            let mut active = self.entries.lock().unwrap();
            let (count, cell) = active.entry(key.clone()).or_default();
            *count += 1;
            cell.clone()
        };
        let _waiter = Waiter { pool: self, key };
        cell.get_or_init(lookup).await.clone()
    }
}

struct Inner {
    available: bool,
    #[cfg_attr(not(test), allow(dead_code))]
    port: u16,
    enabled: AtomicBool,
    kill_switch: AtomicBool,
    doh: AtomicBool,
    phase: Mutex<Phase>,
    generation: AtomicU64,
    client: Mutex<Option<Arc<Client>>>,
    policy_tx: watch::Sender<u64>,
    direct_tx: watch::Sender<u64>,
    isolation: Mutex<HashMap<String, IsolationToken>>,
    doh_cache: Mutex<DohCache>,
    doh_agent: std::sync::OnceLock<ureq::Agent>,
    lookups: Lookups,
    notify: Notify,
    tor_dir: PathBuf,
    scratch: Mutex<Option<tempfile::TempDir>>,
    runtime: Option<tokio::runtime::Runtime>,
}

impl Inner {
    fn notify_policy(&self) {
        self.policy_tx.send_modify(|v| *v = v.wrapping_add(1));
    }
    fn abort_direct(&self) {
        self.direct_tx.send_modify(|v| *v = v.wrapping_add(1));
    }
    fn emit(&self) {
        (self.notify)();
    }
    fn stream_prefs(&self, host: &str) -> StreamPrefs {
        let key = host.trim_end_matches('.').to_ascii_lowercase();
        let token = {
            let mut map = self.isolation.lock().unwrap();
            if map.len() > 512 {
                map.clear();
            }
            *map.entry(key).or_insert_with(IsolationToken::new)
        };
        let mut prefs = StreamPrefs::new();
        prefs.set_isolation(token);
        prefs
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(Duration::from_millis(250));
        }
    }
}

#[derive(Clone)]
pub struct Service {
    inner: Arc<Inner>,
}

impl Service {

    pub fn start(data: &Path, notify: impl Fn() + Send + Sync + 'static) -> Self {
        Self::launch(data, Arc::new(notify), true)
    }

    fn launch(data: &Path, notify: Notify, publish: bool) -> Self {
        let tor_dir = data.join("Tor");
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            // Bursts of independent DNS lookups should not wait behind two slow hosts.
            .max_blocking_threads(6)
            .thread_stack_size(512 * 1024)
            .thread_name("naut-tor")
            .enable_all()
            .build();
        let listener = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|l| {
                l.set_nonblocking(true)?;
                Ok(l)
            });
        let (Ok(runtime), Ok(listener)) = (runtime, listener) else {
            let (policy_tx, _) = watch::channel(0);
            let (direct_tx, _) = watch::channel(0);
            return Self {
                inner: Arc::new(Inner {
                    available: false,
                    port: 0,
                    enabled: AtomicBool::new(false),
                    kill_switch: AtomicBool::new(false),
                    doh: AtomicBool::new(false),
                    phase: Mutex::new(Phase::Off),
                    generation: AtomicU64::new(0),
                    client: Mutex::new(None),
                    policy_tx,
                    direct_tx,
                    isolation: Mutex::new(HashMap::new()),
                    doh_cache: Mutex::new(DohCache {
                        entries: HashMap::new(),
                    }),
                    doh_agent: Default::default(),
                    lookups: Lookups::default(),
                    notify,
                    tor_dir,
                    scratch: Mutex::new(None),
                    runtime: None,
                }),
            };
        };
        let port = match listener.local_addr() {
            Ok(addr) => addr.port(),
            Err(_) => 0,
        };
        let (policy_tx, _) = watch::channel(0);
        let (direct_tx, _) = watch::channel(0);
        let inner = Arc::new(Inner {
            available: true,
            port,
            enabled: AtomicBool::new(false),
            kill_switch: AtomicBool::new(false),
            doh: AtomicBool::new(false),
            phase: Mutex::new(Phase::Off),
            generation: AtomicU64::new(0),
            client: Mutex::new(None),
            policy_tx,
            direct_tx,
            isolation: Mutex::new(HashMap::new()),
            doh_cache: Mutex::new(DohCache {
                entries: HashMap::new(),
            }),
            doh_agent: Default::default(),
            lookups: Lookups::default(),
            notify,
            tor_dir,
            scratch: Mutex::new(None),
            runtime: Some(runtime),
        });
        if publish {
            PROXY_PORT.store(port, Ordering::SeqCst);
        }
        let service = Self {
            inner: inner.clone(),
        };
        let accept_service = service.clone();
        if let Some(rt) = inner.runtime.as_ref() {
            rt.spawn(async move {
                let Ok(listener) = TcpListener::from_std(listener) else {
                    return;
                };
                loop {
                    match listener.accept().await {
                        Ok((stream, _)) => {
                            let state = accept_service.clone();
                            tokio::spawn(async move {
                                let _ = handle_connection(stream, state).await;
                            });
                        }
                        Err(_) => tokio::time::sleep(Duration::from_millis(40)).await,
                    }
                }
            });
        }
        service
    }


    pub fn enabled(&self) -> bool {
        self.inner.available && self.inner.enabled.load(Ordering::SeqCst)
    }

    pub fn info(&self) -> Info {
        let inner = &self.inner;
        if !inner.available {
            return Info {
                available: false,
                phase: "off",
                fraction: 0,
                blocking: false,
                message: "Tor is not available in this window.".into(),
            };
        }
        let phase = inner.phase.lock().unwrap().clone();
        let kill = inner.kill_switch.load(Ordering::SeqCst);
        match phase {
            Phase::Off => Info {
                available: true,
                phase: "off",
                fraction: 0,
                blocking: kill,
                message: if kill {
                    "Kill switch is on. Web traffic is blocked until Tor is on and connected."
                } else {
                    ""
                }
                .into(),
            },
            Phase::Connecting { fraction, blocked } => Info {
                available: true,
                phase: "connecting",
                fraction,
                blocking: true,
                message: if blocked {
                    "Waiting for access to the Tor network…".into()
                } else {
                    "Connecting to Tor…".into()
                },
            },
            Phase::Connected => Info {
                available: true,
                phase: "connected",
                fraction: 100,
                blocking: false,
                message: "Connected. Web traffic is routed through Tor.".into(),
            },
            Phase::Failed => Info {
                available: true,
                phase: "failed",
                fraction: 0,
                blocking: true,
                message: "Tor could not connect. Web traffic is blocked. Turn Tor off to browse without it."
                    .into(),
            },
        }
    }


    pub fn apply(&self, enabled: bool, kill_switch: bool, doh: bool) {
        let inner = &self.inner;
        TOR_REQUESTED.store(enabled || kill_switch, Ordering::SeqCst);
        inner.doh.store(doh, Ordering::Relaxed);
        if !inner.available {
            return;
        }
        let was_enabled = inner.enabled.swap(enabled, Ordering::SeqCst);
        let was_kill = inner.kill_switch.swap(kill_switch, Ordering::SeqCst);
        if (enabled && !was_enabled) || (kill_switch && !was_kill) {
            inner.abort_direct();
        }

        let restart = enabled
            && (!was_enabled || matches!(*inner.phase.lock().unwrap(), Phase::Failed));
        if restart {
            let generation = inner.generation.fetch_add(1, Ordering::SeqCst) + 1;
            *inner.client.lock().unwrap() = None;
            *inner.phase.lock().unwrap() = Phase::Connecting {
                fraction: 0,
                blocked: false,
            };
            inner.notify_policy();
            inner.emit();
            let state = self.clone();
            if let Some(rt) = inner.runtime.as_ref() {
                rt.spawn(bootstrap(state, generation));
            }
        } else if !enabled && was_enabled {
            inner.generation.fetch_add(1, Ordering::SeqCst);
            *inner.client.lock().unwrap() = None;
            *inner.phase.lock().unwrap() = Phase::Off;
            inner.notify_policy();
            inner.emit();
        } else if kill_switch != was_kill {
            inner.notify_policy();
            inner.emit();
        }
    }

    #[cfg(test)]
    fn local_port(&self) -> u16 {
        self.inner.port
    }


    #[cfg(test)]
    pub fn clear_proxy_port(&self) {
        PROXY_PORT.store(0, Ordering::SeqCst);
    }

    #[cfg(test)]
    fn force_phase(&self, enabled: bool, kill_switch: bool, phase: Phase) {
        self.inner.enabled.store(enabled, Ordering::SeqCst);
        self.inner.kill_switch.store(kill_switch, Ordering::SeqCst);
        *self.inner.phase.lock().unwrap() = phase;
        self.inner.notify_policy();
    }
}


fn create_client(inner: &Inner) -> std::result::Result<Arc<Client>, String> {
    let state = inner.tor_dir.join("state");
    let cache = inner.tor_dir.join("cache");
    let _ = std::fs::create_dir_all(&state);
    let _ = std::fs::create_dir_all(&cache);
    if let Ok(config) = TorClientConfigBuilder::from_directories(&state, &cache).build()
        && let Ok(client) = TorClient::builder()
            .config(config)
            .bootstrap_behavior(BootstrapBehavior::Manual)
            .create_unbootstrapped()
    {
        return Ok(client);
    }
    let scratch = tempfile::Builder::new()
        .prefix("Naut-Tor-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let config = TorClientConfigBuilder::from_directories(
        scratch.path().join("state"),
        scratch.path().join("cache"),
    )
    .build()
    .map_err(|e| e.to_string())?;
    let client = TorClient::builder()
        .config(config)
        .bootstrap_behavior(BootstrapBehavior::Manual)
        .create_unbootstrapped()
        .map_err(|e| e.to_string())?;
    *inner.scratch.lock().unwrap() = Some(scratch);
    Ok(client)
}

async fn bootstrap(state: Service, generation: u64) {
    let inner = state.inner.clone();
    let client = match create_client(&inner) {
        Ok(client) => client,
        Err(_) => {
            fail(&inner, generation);
            return;
        }
    };
    if inner.generation.load(Ordering::SeqCst) != generation {
        return;
    }
    *inner.client.lock().unwrap() = Some(client.clone());
    let poll_inner = inner.clone();
    let poll_client = client.clone();
    tokio::spawn(async move {
        let mut last: Option<(u8, bool)> = None;
        loop {
            if poll_inner.generation.load(Ordering::SeqCst) != generation {
                return;
            }
            let status = poll_client.bootstrap_status();
            if status.ready_for_traffic() {
                let mut phase = poll_inner.phase.lock().unwrap();
                if poll_inner.generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                let changed = !matches!(*phase, Phase::Connected);
                *phase = Phase::Connected;
                drop(phase);
                poll_inner.notify_policy();
                if changed {
                    poll_inner.emit();
                }
                return;
            }
            let fraction = (status.as_frac().clamp(0.0, 1.0) * 100.0).round() as u8;
            let blocked = status.blocked().is_some();
            if last != Some((fraction, blocked)) {
                last = Some((fraction, blocked));
                if poll_inner.generation.load(Ordering::SeqCst) == generation {
                    *poll_inner.phase.lock().unwrap() = Phase::Connecting { fraction, blocked };
                    poll_inner.emit();
                }
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    });
    match tokio::time::timeout(BOOTSTRAP_TIMEOUT, client.bootstrap()).await {
        Ok(Ok(())) => {
            if inner.generation.load(Ordering::SeqCst) == generation {
                let changed = {
                    let mut phase = inner.phase.lock().unwrap();
                    let changed = !matches!(*phase, Phase::Connected);
                    *phase = Phase::Connected;
                    changed
                };
                inner.notify_policy();
                if changed {
                    inner.emit();
                }
            }
        }
        Ok(Err(_)) | Err(_) => fail(&inner, generation),
    }
}

fn fail(inner: &Inner, generation: u64) {
    if inner.generation.load(Ordering::SeqCst) != generation {
        return;
    }
    {
        let mut phase = inner.phase.lock().unwrap();
        if inner.generation.load(Ordering::SeqCst) != generation {
            return;
        }
        *phase = Phase::Failed;
    }
    inner.client.lock().unwrap().take();
    inner.notify_policy();
    inner.emit();
}


pub fn install_guard(page: &WebView) -> Result<Option<String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let script = HSTRING::from(GUARD_SCRIPT);
    unsafe {
        page.webview().AddScriptToExecuteOnDocumentCreated(
            &script,
            &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                move |result, id| {
                    let _ = tx.send(result.ok().map(|_| id));
                    Ok(())
                },
            )),
        )?;
    }
    let id = wait_with_pump(rx)?;
    let _ = page.evaluate_script(GUARD_SCRIPT);
    Ok(id)
}

pub fn remove_guard(page: &WebView, id: &str) {
    unsafe {
        let _ = page
            .webview()
            .RemoveScriptToExecuteOnDocumentCreated(&HSTRING::from(id));
    }
}

fn page_settings(page: &WebView) -> Result<ICoreWebView2Settings2> {
    let settings = unsafe { page.webview().Settings()? };
    let settings2 = settings.cast::<ICoreWebView2Settings2>()?;
    Ok(settings2)
}


pub fn disguise_user_agent(page: &WebView) -> Result<Option<String>> {
    let settings = page_settings(page)?;
    let mut raw = PWSTR::null();
    let current = unsafe {
        settings.UserAgent(&mut raw)?;
        take_pwstr(raw)
    };
    if current == TOR_USER_AGENT {
        return Ok(None);
    }
    unsafe {
        settings.SetUserAgent(&HSTRING::from(TOR_USER_AGENT))?;
    }
    Ok(Some(current))
}

pub fn restore_user_agent(page: &WebView, previous: &str) {
    if let Ok(settings) = page_settings(page) {
        unsafe {
            let _ = settings.SetUserAgent(&HSTRING::from(previous));
        }
    }
}

// --- Proxy connection handling ---

enum Upstream {
    Direct(TcpStream),
    Tor(DataStream),
}

impl AsyncRead for Upstream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match &mut *self {
            Upstream::Direct(stream) => Pin::new(stream).poll_read(cx, buf),
            Upstream::Tor(stream) => Pin::new(stream).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Upstream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match &mut *self {
            Upstream::Direct(stream) => Pin::new(stream).poll_write(cx, buf),
            Upstream::Tor(stream) => Pin::new(stream).poll_write(cx, buf),
        }
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match &mut *self {
            Upstream::Direct(stream) => Pin::new(stream).poll_flush(cx),
            Upstream::Tor(stream) => Pin::new(stream).poll_flush(cx),
        }
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match &mut *self {
            Upstream::Direct(stream) => Pin::new(stream).poll_shutdown(cx),
            Upstream::Tor(stream) => Pin::new(stream).poll_shutdown(cx),
        }
    }
}

enum Route {
    Direct,
    Tor(Arc<Client>),
}

fn tor_port_allowed(port: u16) -> bool {
    SAFE_TOR_PORTS.contains(&port)
}


async fn route(service: &Service, port: u16) -> std::result::Result<Route, String> {
    let inner = &service.inner;
    // Ordinary connections need no Tor bootstrap timer or policy listener.
    // Subscribe to direct cancellation before resolving any destination.
    if !inner.enabled.load(Ordering::SeqCst) && !inner.kill_switch.load(Ordering::SeqCst) {
        return Ok(Route::Direct);
    }
    let deadline = tokio::time::Instant::now() + CONNECT_TIMEOUT;
    let mut rx = inner.policy_tx.subscribe();
    loop {
        let _ = rx.borrow_and_update();
        if inner.enabled.load(Ordering::SeqCst) {
            let phase = inner.phase.lock().unwrap().clone();
            match phase {
                Phase::Connected => {
                    if let Some(client) = inner.client.lock().unwrap().clone() {
                        if tor_port_allowed(port) {
                            return Ok(Route::Tor(client));
                        }
                        return Err("Blocked by Tor network policy. Only web ports are allowed."
                            .into());
                    }
                }
                Phase::Failed => {
                    return Err("Tor is not connected. Web traffic is blocked.".into());
                }
                Phase::Off | Phase::Connecting { .. } => {}
            }
            if tokio::time::Instant::now() >= deadline {
                return Err("Tor is still connecting. Web traffic is blocked.".into());
            }
            let _ = tokio::time::timeout_at(deadline, rx.changed()).await;
        } else if inner.kill_switch.load(Ordering::SeqCst) {
            return Err("Kill switch is on. Web traffic is blocked until Tor is on and connected."
                .into());
        } else {
            return Ok(Route::Direct);
        }
    }
}

type DnsAnswers = std::result::Result<Vec<IpAddr>, String>;

fn doh_family(agent: ureq::Agent, name: &str, kind: &str) -> DnsAnswers {
    let mut ips = Vec::new();
    let url = format!("https://cloudflare-dns.com/dns-query?name={name}&type={kind}");
    let mut response = agent
        .get(&url)
        .header("accept", "application/dns-json")
        .call()
        .map_err(|e| format!("Cloudflare Secure DNS failed. {e}"))?;
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Cloudflare Secure DNS failed. {e}"))?;
    let value: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| format!("Cloudflare Secure DNS failed. {e}"))?;
    if value.get("Status").and_then(|s| s.as_u64()) == Some(3) {
        return Ok(ips);
    }
    if let Some(answers) = value.get("Answer").and_then(|a| a.as_array()) {
        for answer in answers {
            let record = answer.get("type").and_then(|t| t.as_u64()).unwrap_or(0);
            if (record == 1 || record == 28)
                && let Ok(ip) = answer
                    .get("data")
                    .and_then(|d| d.as_str())
                    .unwrap_or("")
                    .parse::<IpAddr>()
            {
                ips.push(ip);
            }
        }
    }
    Ok(ips)
}

fn combine_answers(host: &str, a: DnsAnswers, aaaa: DnsAnswers) -> DnsAnswers {
    match (a, aaaa) {
        (Ok(mut v4), Ok(v6)) if !v4.is_empty() || !v6.is_empty() => {
            v4.extend(v6);
            Ok(v4)
        }
        (Ok(ips), _) | (_, Ok(ips)) if !ips.is_empty() => Ok(ips),
        (Err(e), _) | (_, Err(e)) => Err(e),
        _ => Err(format!("Cloudflare Secure DNS found no address for {host}.")),
    }
}

// Both queries stay on the existing bounded blocking pool. Reuse TLS
// connections within this service, including across unrelated site loads.
async fn doh_lookup(inner: &Inner, host: &str) -> DnsAnswers {
    let agent = inner.doh_agent.get_or_init(|| crate::http::agent(Duration::from_secs(6)));
    let name = url::form_urlencoded::byte_serialize(host.as_bytes()).collect::<String>();
    let request = |kind: &'static str| {
        let agent = agent.clone();
        let name = name.clone();
        async move {
            tokio::task::spawn_blocking(move || doh_family(agent, &name, kind))
                .await
                .map_err(|e| e.to_string())?
        }
    };
    let (a, aaaa) = tokio::join!(request("A"), request("AAAA"));
    combine_answers(host, a, aaaa)
}

#[test]
fn secure_dns_keeps_successful_family_without_plaintext_fallback() {
    let v4 = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let v6 = IpAddr::V6(Ipv6Addr::LOCALHOST);
    let fail = || Err("unavailable".to_owned());
    assert_eq!(combine_answers("a", Ok(vec![v4]), fail()).unwrap(), [v4]);
    assert_eq!(combine_answers("a", fail(), Ok(vec![v6])).unwrap(), [v6]);
    assert_eq!(combine_answers("a", Ok(vec![v4]), Ok(vec![v6])).unwrap(), [v4, v6]);
    assert!(combine_answers("a", fail(), Ok(vec![])).is_err());
    assert!(combine_answers("a", fail(), fail()).is_err());
}

const MAX_ADDRESSES: usize = 4;

// Preserve the resolver's first choice but give the other IP family a chance
// before truncating a long list of CDN addresses.
fn connection_order<T: Eq>(items: &mut Vec<T>, is_v4: impl Fn(&T) -> bool) {
    items.dedup();
    if let Some(first) = items.first() {
        let v4 = is_v4(first);
        if let Some(i) = items.iter().position(|item| is_v4(item) != v4) {
            items[1..=i].rotate_right(1);
        }
    }
    items.truncate(MAX_ADDRESSES);
}

/// Addresses to try in order. A site can publish an address this network cannot
/// reach, and a local server often listens on only one loopback address.
async fn resolve_direct(
    service: &Service,
    host: &str,
    port: u16,
) -> std::result::Result<Vec<SocketAddr>, String> {
    // Url::host_str keeps the brackets around an IPv6 address.
    let literal = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    if let Ok(ip) = literal.parse::<IpAddr>() {
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let key = host.to_ascii_lowercase();
    let name = key.trim_end_matches('.');
    if name == "localhost" || name.ends_with(".localhost") {
        // Browsers always treat these as loopback. Never ask a DNS server.
        return Ok(vec![
            SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
            SocketAddr::from((Ipv6Addr::LOCALHOST, port)),
        ]);
    }
    let inner = &service.inner;
    let secure = inner.doh.load(Ordering::Relaxed);
    if secure && let Some(ips) = inner.doh_cache.lock().unwrap().get(&key) {
        return Ok(ips.into_iter().map(|ip| SocketAddr::new(ip, port)).collect());
    }
    inner.lookups.resolve((key.clone(), port, secure), || {
        lookup_addresses(inner, &key, port, secure)
    }).await
}

async fn lookup_addresses(inner: &Inner, host: &str, port: u16, secure: bool) -> LookupResult {
    if secure {
        let cached = inner.doh_cache.lock().unwrap().get(host);
        let ips = match cached {
            Some(ips) => ips,
            None => {
                let mut ips = doh_lookup(inner, host).await?;
                ips.sort_by_key(|ip| !ip.is_ipv4());
                connection_order(&mut ips, IpAddr::is_ipv4);
                inner
                    .doh_cache
                    .lock()
                    .unwrap()
                    .insert(host.to_owned(), ips.clone());
                ips
            }
        };
        return Ok(ips.into_iter().map(|ip| SocketAddr::new(ip, port)).collect());
    }
    let mut addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| format!("Could not resolve {host}. {e}"))?
        .collect();
    connection_order(&mut addrs, SocketAddr::is_ipv4);
    if addrs.is_empty() {
        return Err(format!("No address found for {host}."));
    }
    Ok(addrs)
}

async fn connect_direct(
    host: &str,
    addrs: &[SocketAddr],
) -> std::result::Result<TcpStream, String> {
    let connect = staggered_connect(addrs, TcpStream::connect);
    tokio::time::timeout(Duration::from_secs(20), connect)
        .await
        .map_err(|_| format!("Connection to {host} timed out."))?
        .map_err(|e| format!("Could not connect to {host}. {e}"))
}

// Happy Eyeballs for direct TCP only. No second connection if the first
// succeeds promptly. Dropping the other futures closes their sockets.
async fn staggered_connect<T, F>(
    addrs: &[SocketAddr],
    dial: impl Fn(SocketAddr) -> F,
) -> std::io::Result<T>
where
    F: std::future::Future<Output = std::io::Result<T>>,
{
    use futures_util::{StreamExt, stream::FuturesUnordered};
    let mut candidates = addrs.iter().copied();
    let Some(first) = candidates.next() else {
        return Err(std::io::ErrorKind::AddrNotAvailable.into());
    };
    if candidates.len() == 0 {
        return dial(first).await;
    }
    let mut pending = FuturesUnordered::new();
    pending.push(dial(first));
    loop {
        tokio::select! {
            biased;
            Some(result) = pending.next() => {
                if result.is_ok() || (pending.is_empty() && candidates.len() == 0) {
                    return result;
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(150)), if candidates.len() > 0 => {}
        }
        // A refusal advances immediately, while a slow attempt stays in flight.
        if let Some(next) = candidates.next() {
            pending.push(dial(next));
        }
    }
}

async fn open_upstream(
    service: &Service,
    host: &str,
    port: u16,
) -> std::result::Result<Upstream, String> {
    if host.is_empty()
        || host.len() > 253
        || host
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '/' || c == '\\')
    {
        return Err("Invalid address.".into());
    }
    match route(service, port).await? {
        Route::Tor(client) => {
            let prefs = service.inner.stream_prefs(host);
            match client.connect_with_prefs((host, port), &prefs).await {
                Ok(stream) => Ok(Upstream::Tor(stream)),
                Err(e) => Err(format!(
                    "Tor could not open {host}. {}",
                    tor_error_text(&e)
                )),
            }
        }
        Route::Direct => {
            let mut stop = service.inner.direct_tx.subscribe();
            if service.inner.enabled.load(Ordering::SeqCst)
                || service.inner.kill_switch.load(Ordering::SeqCst)
            {
                return Err("Direct connection cancelled.".into());
            }
            let stream = tokio::select! {
                biased;
                _ = stop.changed() => return Err("Direct connection cancelled.".into()),
                result = async {
                    let addrs = resolve_direct(service, host, port).await?;
                    connect_direct(host, &addrs).await
                } => result?,
            };
            // Tor or the kill switch may have been turned on while connecting.
            if service.inner.enabled.load(Ordering::SeqCst)
                || service.inner.kill_switch.load(Ordering::SeqCst)
            {
                return Err("Web traffic is blocked until Tor is on and connected.".into());
            }
            let _ = stream.set_nodelay(true);
            Ok(Upstream::Direct(stream))
        }
    }
}

fn tor_error_text(error: &arti_client::Error) -> String {
    use arti_client::HasKind;
    format!("({})", error.kind())
}

async fn write_connect_error(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
) -> std::io::Result<()> {
    let response = format!("HTTP/1.1 {status} {reason}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    stream.write_all(response.as_bytes()).await?;
    let _ = stream.shutdown().await;
    Ok(())
}

async fn write_http_error(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    message: &str,
) -> std::io::Result<()> {
    let escaped = message
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let body = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>Naut</title><body style=\"font:15px 'Segoe UI',sans-serif;background:#14131e;color:#f4f2ff;padding:44px\"><h1 style=\"font-size:22px\">Naut</h1><p>{escaped}</p></body>"
    );
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    let _ = stream.shutdown().await;
    Ok(())
}

fn find_head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|pos| pos + 4)
}

fn split_host_port(target: &str, default_port: u16) -> Option<(String, u16)> {
    let target = target.trim();
    if target.is_empty() {
        return None;
    }
    if let Some(rest) = target.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        let port = match after.strip_prefix(':') {
            Some(p) => p.parse::<u16>().ok()?,
            None if after.is_empty() => default_port,
            None => return None,
        };
        return Some((host.to_owned(), port));
    }
    match target.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => {
            Some((host.to_owned(), port.parse::<u16>().ok()?))
        }
        Some(_) => None,
        None => Some((target.to_owned(), default_port)),
    }
}

async fn relay(mut client: TcpStream, mut upstream: Upstream, service: &Service) {
    if let Upstream::Direct(socket) = &mut upstream {
        let mut abort_rx = service.inner.direct_tx.subscribe();
        if service.inner.enabled.load(Ordering::SeqCst)
            || service.inner.kill_switch.load(Ordering::SeqCst) { return; }
        // Use TcpStream directly while retaining the normal upload
        // and download budgets for large transfers.
        tokio::select! {
            biased;
            _ = abort_rx.changed() => {}
            _ = tokio::io::copy_bidirectional_with_sizes(&mut client, socket, 8192, 12288) => {}
        }
    } else {
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
    }
    let _ = client.shutdown().await;
}

async fn handle_connection(mut stream: TcpStream, service: Service) -> std::io::Result<()> {
    let _ = stream.set_nodelay(true);
    let mut buf = Vec::with_capacity(2048);
    let head_end = loop {
        if buf.len() >= 65536 {
            let _ = write_http_error(&mut stream, 431, "Request Header Fields Too Large", "The proxy request is too large.").await;
            return Ok(());
        }
        // Only the last three bytes can begin an unfinished header terminator.
        let from = buf.len().saturating_sub(3);
        if stream.read_buf(&mut buf).await? == 0 {
            return Ok(());
        }
        if let Some(pos) = find_head_end(&buf[from..]) {
            break from + pos;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]);
    let rest = &buf[head_end..];
    let mut lines = head.split("\r\n");
    let Some(first) = lines.next() else {
        return Ok(());
    };
    let mut parts = first.split_whitespace();
    let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
        let _ = write_http_error(&mut stream, 400, "Bad Request", "Invalid proxy request.").await;
        return Ok(());
    };
    if method.eq_ignore_ascii_case("CONNECT") {
        let Some((host, port)) = split_host_port(target, 443) else {
            return write_connect_error(&mut stream, 400, "Bad Request").await;
        };
        match open_upstream(&service, &host, port).await {
            Ok(mut upstream) => {
                stream
                    .write_all(b"HTTP/1.1 200 Connection Established\r\nProxy-Agent: Naut\r\n\r\n")
                    .await?;
                if !rest.is_empty() {
                    upstream.write_all(rest).await?;
                    let _ = upstream.flush().await;
                }
                // A tunnel may live for the entire browsing session.
                drop(head);
                drop(buf);
                relay(stream, upstream, &service).await;
            }
            Err(reason) => {
                let status = if reason.contains("connecting") { 504 } else { 403 };
                let _ = write_connect_error(
                    &mut stream,
                    status,
                    if status == 504 { "Gateway Timeout" } else { "Forbidden" },
                )
                .await;
            }
        }
        return Ok(());
    }
    let Ok(url) = url::Url::parse(target) else {
        let _ = write_http_error(&mut stream, 400, "Bad Request", "Invalid proxy address.").await;
        return Ok(());
    };
    if url.scheme() != "http" || !url.has_host() {
        let _ = write_http_error(&mut stream, 400, "Bad Request", "This proxy only accepts web addresses.").await;
        return Ok(());
    }
    let host = url.host_str().unwrap_or_default().to_owned();
    let port = url.port().unwrap_or(80);
    let mut path = url.path().to_owned();
    if path.is_empty() {
        path.push('/');
    }
    if let Some(query) = url.query() {
        path.push('?');
        path.push_str(query);
    }
    let mut request = String::with_capacity(head_end + 24);
    request.push_str(method);
    request.push(' ');
    request.push_str(&path);
    request.push_str(" HTTP/1.1\r\n");
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((name, _)) = line.split_once(':')
            && ["proxy-connection", "proxy-authorization", "connection", "keep-alive"]
                .iter().any(|header| name.trim().eq_ignore_ascii_case(header))
        {
            continue;
        }
        request.push_str(line);
        request.push_str("\r\n");
    }
    request.push_str("Connection: close\r\n\r\n");
    match open_upstream(&service, &host, port).await {
        Ok(mut upstream) => {
            upstream.write_all(request.as_bytes()).await?;
            if !rest.is_empty() {
                upstream.write_all(rest).await?;
            }
            let _ = upstream.flush().await;
            drop(request);
            drop(head);
            drop(buf);
            relay(stream, upstream, &service).await;
        }
        Err(reason) => {
            let status = if reason.contains("connecting") { 504 } else { 403 };
            let _ = write_http_error(
                &mut stream,
                status,
                if status == 504 { "Gateway Timeout" } else { "Forbidden" },
                &reason,
            )
            .await;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn test_service() -> (tempfile::TempDir, Service) {
        let dir = tempfile::tempdir().unwrap();
        let service = Service::launch(dir.path(), Arc::new(|| {}), false);
        assert!(service.info().available, "test proxy should start");
        (dir, service)
    }

    fn origin_server() -> (SocketAddr, std::thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let job = std::thread::spawn(move || {
            for _ in 0..16 {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                std::thread::spawn(move || {
                    let mut buf = [0u8; 2048];
                    let Ok(n) = stream.read(&mut buf) else { return };
                    let text = String::from_utf8_lossy(&buf[..n]);
                    // Raw bytes are tunnel payload (CONNECT); HTTP requests get
                    // a fixed response. This origin is only used in tests.
                    if text.starts_with("ping") {
                        let _ = stream.write_all(b"pong");
                    } else {
                        let body = "hello-from-origin";
                        let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                        let _ = stream.write_all(response.as_bytes());
                    }
                    let _ = stream.flush();
                });
            }
        });
        (addr, job)
    }

    fn send_proxy(port: u16, request: &[u8]) -> String {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(12))).unwrap();
        stream.write_all(request).unwrap();
        let mut response = Vec::new();
        let _ = stream.read_to_end(&mut response);
        String::from_utf8_lossy(&response).into_owned()
    }

    #[test]
    fn full_dns_cache_replaces_one_entry_without_flushing_other_sites() {
        let mut cache = DohCache { entries: HashMap::new() };
        let ip = IpAddr::V4(Ipv4Addr::LOCALHOST);
        for i in 0..257 { cache.insert(i.to_string(), vec![ip]); }
        assert_eq!(cache.entries.len(), 256);
        assert_eq!(cache.get("256"), Some(vec![ip]));
    }

    #[test]
    fn host_port_parsing() {
        assert_eq!(
            split_host_port("example.org:443", 443),
            Some(("example.org".into(), 443))
        );
        assert_eq!(
            split_host_port("[::1]:8080", 443),
            Some(("::1".into(), 8080))
        );
        assert_eq!(split_host_port("::1", 443), None);
        assert_eq!(
            split_host_port("example.org", 80),
            Some(("example.org".into(), 80))
        );
        assert!(tor_port_allowed(443) && tor_port_allowed(80));
        assert!(!tor_port_allowed(22) && !tor_port_allowed(25));
    }

    #[test]
    fn proxy_preserves_split_headers_and_body_across_reads() {
        let (_dir, service) = test_service();
        let origin = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = origin.local_addr().unwrap();
        // Span several receive buffers and include a header-like sequence
        // in the binary body. The origin must receive each byte exactly once.
        let body = b"\x00\xff\r\n\r\nab".repeat(4097);
        let expected = body.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = origin.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
            let mut data = Vec::new();
            let mut chunk = [0; 1024];
            let offset = loop {
                let n = stream.read(&mut chunk).unwrap();
                assert_ne!(n, 0);
                data.extend_from_slice(&chunk[..n]);
                if let Some(pos) = find_head_end(&data) { break pos }
            };
            let header = std::str::from_utf8(&data[..offset]).unwrap();
            assert!(header.starts_with("POST /upload?part=1 HTTP/1.1\r\n"));
            assert!(header.contains("Connection: close\r\n"));
            assert!(!header.contains("Proxy-Connection"));
            let received = data.len();
            data.resize(offset + expected.len(), 0);
            stream.read_exact(&mut data[received..]).unwrap();
            assert_eq!(&data[offset..], expected);
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").unwrap();
        });
        let mut header = format!("POST http://{addr}/upload?part=1 HTTP/1.1\r\nHost: {addr}\r\nContent-Length: {}\r\nProxy-Connection: keep-alive\r\nX-Pad: ", body.len());
        // Place the last byte of CRLFCRLF just beyond the 8 KiB boundary.
        header.push_str(&"a".repeat(8192 - header.len() - 3));
        header.push_str("\r\n\r\n");
        let mut request = header.into_bytes();
        request.extend_from_slice(&body);
        assert!(send_proxy(service.local_port(), &request).ends_with("\r\n\r\nok"));
        server.join().unwrap();
    }

    #[test]
    fn proxy_bounds_unterminated_headers() {
        let (_dir, service) = test_service();
        let response = send_proxy(service.local_port(), &vec![b'x'; 65536]);
        assert!(response.starts_with("HTTP/1.1 431 "));
    }

    #[test]
    fn proxy_forwards_directly_and_kill_switch_blocks_everything() {
        let (_dir, service) = test_service();
        let (origin, _job) = origin_server();
        let proxy = service.local_port();
        let request = format!(
            "GET http://127.0.0.1:{}/hello HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: keep-alive\r\n\r\n",
            origin.port(),
            origin.port()
        );
        let reply = send_proxy(proxy, request.as_bytes());
        assert!(reply.starts_with("HTTP/1.1 200 OK"), "unexpected reply: {reply}");
        assert!(reply.contains("hello-from-origin"), "missing body: {reply}");

        let connect = format!("CONNECT 127.0.0.1:{} HTTP/1.1\r\n\r\n", origin.port());
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", proxy)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(12))).unwrap();
        stream.write_all(connect.as_bytes()).unwrap();
        let mut head = [0u8; 256];
        let n = stream.read(&mut head).unwrap();
        let head = String::from_utf8_lossy(&head[..n]).into_owned();
        assert!(head.starts_with("HTTP/1.1 200"), "CONNECT failed: {head}");
        stream.write_all(b"ping").unwrap();
        let mut pong = [0u8; 4];
        let n = stream.read(&mut pong).unwrap();
        assert_eq!(&pong[..n], b"pong", "tunnel did not relay data");

        // Kill switch blocks direct traffic while Tor is off.
        service.force_phase(false, true, Phase::Off);
        assert!(service.info().blocking);
        let blocked = send_proxy(proxy, request.as_bytes());
        assert!(blocked.starts_with("HTTP/1.1 403"), "not blocked: {blocked}");
        assert!(blocked.contains("Kill switch"), "missing reason: {blocked}");
        let blocked_connect = send_proxy(proxy, connect.as_bytes());
        assert!(blocked_connect.starts_with("HTTP/1.1 403"), "tunnel not blocked: {blocked_connect}");

        // Turning the kill switch off restores direct traffic.
        service.force_phase(false, false, Phase::Off);
        let reply = send_proxy(proxy, request.as_bytes());
        assert!(reply.contains("hello-from-origin"), "direct traffic did not resume: {reply}");
    }

    #[test]
    fn localhost_reaches_a_server_on_one_loopback_address() {
        let (_dir, service) = test_service();
        // Secure DNS must not be asked about localhost.
        service.inner.doh.store(true, Ordering::Relaxed);
        let (origin, _job) = origin_server();
        let request = format!(
            "GET http://localhost:{}/hello HTTP/1.1\r\nHost: localhost\r\n\r\n",
            origin.port()
        );
        let reply = send_proxy(service.local_port(), request.as_bytes());
        assert!(reply.contains("hello-from-origin"), "unexpected reply: {reply}");
    }

    #[test]
    fn alternate_family_survives_the_address_cap() {
        let mut ips: Vec<IpAddr> = ["::1", "::2", "::3", "::4", "127.0.0.1"]
            .map(|s| s.parse().unwrap()).to_vec();
        connection_order(&mut ips, IpAddr::is_ipv4);
        assert_eq!(ips.len(), MAX_ADDRESSES);
        assert_eq!(ips[0], IpAddr::V6(Ipv6Addr::LOCALHOST));
        assert_eq!(ips[1], IpAddr::V4(Ipv4Addr::LOCALHOST));
    }

    #[tokio::test]
    async fn concurrent_lookups_share_only_the_same_policy_and_address() {
        let active = Lookups::default();
        let calls = std::cell::Cell::new(0);
        let query = |port, secure| active.resolve(("example.org".into(), port, secure), || async {
            calls.set(calls.get()+1);
            tokio::task::yield_now().await;
            Ok(vec![])
        });
        let (a,b,c,d) = tokio::join!(query(443,false), query(443,false), query(443,true), query(80,false));
        assert!(a.is_ok() && b.is_ok() && c.is_ok() && d.is_ok());
        assert_eq!(calls.get(), 3);
        assert!(active.entries.lock().unwrap().is_empty());
        query(443,false).await.unwrap();
        assert_eq!(calls.get(), 4);
        let mut pending = Box::pin(active.resolve(("example.org".into(), 443, false), std::future::pending));
        assert!(futures_util::poll!(&mut pending).is_pending());
        drop(pending);
        assert!(active.entries.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn stalled_address_does_not_hold_up_the_page() {
        let slow = SocketAddr::from((Ipv6Addr::LOCALHOST, 80));
        let fast = SocketAddr::from((Ipv4Addr::LOCALHOST, 80));
        let started = Instant::now();
        let winner = tokio::time::timeout(Duration::from_secs(2),
            staggered_connect(&[slow, fast], |addr| async move {
                if addr == slow { std::future::pending::<()>().await; }
                Ok(addr)
            }),
        ).await.unwrap().unwrap();
        assert_eq!(winner, fast);
        assert!(started.elapsed() >= Duration::from_millis(150));
        eprintln!("Stalled first address, fallback in {:?}", started.elapsed());
        let winner = staggered_connect(&[fast, slow], |addr| {
            assert_eq!(addr, fast, "fast path must not open a second socket");
            std::future::ready(Ok(addr))
        }).await.unwrap();
        assert_eq!(winner, fast);
    }

    #[test]
    fn direct_connections_try_the_next_address() {
        let (_dir, service) = test_service();
        let (origin, _job) = origin_server();
        // Bind and release a port so that nothing is listening on it.
        let closed = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            assert!(connect_direct("test", &[closed, origin]).await.is_ok());
            assert!(connect_direct("test", &[closed]).await.is_err());
            assert!(connect_direct("test", &[]).await.is_err());
            assert_eq!(
                resolve_direct(&service, "[::1]", 80).await.unwrap(),
                vec![SocketAddr::from((Ipv6Addr::LOCALHOST, 80))]
            );
        });
    }

    #[test]
    fn tor_mode_fails_closed_when_not_connected() {
        let (_dir, service) = test_service();
        let (origin, _job) = origin_server();
        let proxy = service.local_port();
        service.force_phase(true, true, Phase::Failed);
        let info = service.info();
        assert_eq!(info.phase, "failed");
        assert!(info.blocking);
        let request = format!(
            "GET http://127.0.0.1:{}/hello HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
            origin.port()
        );
        let reply = send_proxy(proxy, request.as_bytes());
        assert!(reply.starts_with("HTTP/1.1 403"), "Tor failure leaked: {reply}");
        assert!(!reply.contains("hello-from-origin"));
    }

    #[test]
    #[ignore = "requires access to the public Tor network"]
    fn bootstraps_and_routes_through_tor() {
        let (_dir, service) = test_service();
        service.apply(true, true, false);
        let deadline = Instant::now() + Duration::from_secs(150);
        while Instant::now() < deadline {
            let info = service.info();
            if info.phase == "connected" {
                break;
            }
            assert_ne!(info.phase, "failed", "Tor bootstrap failed");
            std::thread::sleep(Duration::from_millis(500));
        }
        assert_eq!(service.info().phase, "connected", "Tor did not connect in time");
        let proxy = service.local_port();
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", proxy)).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(90))).unwrap();
        stream
            .write_all(b"CONNECT check.torproject.org:443 HTTP/1.1\r\n\r\n")
            .unwrap();
        let mut head = [0u8; 512];
        let n = stream.read(&mut head).unwrap();
        let head = String::from_utf8_lossy(&head[..n]).into_owned();
        assert!(head.starts_with("HTTP/1.1 200"), "Tor connect failed: {head}");
        service.apply(false, false, false);
    }
}
