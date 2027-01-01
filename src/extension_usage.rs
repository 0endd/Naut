//! One sample per request, counting each renderer only once. Never send
//! browsing URLs to the controls or assign anonymous workers to extensions.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use windows::Win32::{
    Foundation::{CloseHandle, FILETIME},
    System::{
        Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
    },
};

type Names = BTreeMap<String, String>;
#[derive(Default)]
struct Owners {
    ids: BTreeSet<String>,
    other: bool,
}
impl Owners {
    fn record(&mut self, src: &str, known: &Names) {
        if let Ok(url) = url::Url::parse(src)
            && url.scheme() == "chrome-extension"
            && let Some(id) = url.host_str().filter(|id| known.contains_key(*id))
        {
            self.ids.insert(id.to_owned());
        } else {
            self.other = true;
        }
    }
}

type Processes = BTreeMap<u32, Owners>;
fn collect(
    list: &ICoreWebView2ProcessExtendedInfoCollection,
    names: &Names,
) -> windows::core::Result<Processes> {
    let mut found = Processes::new();
    unsafe {
        let mut count = 0;
        list.Count(&mut count)?;
        for i in 0..count {
            let entry = list.GetValueAtIndex(i)?;
            let info = entry.ProcessInfo()?;
            let mut kind = COREWEBVIEW2_PROCESS_KIND::default();
            info.Kind(&mut kind)?;
            if kind != COREWEBVIEW2_PROCESS_KIND_RENDERER {
                continue;
            }
            let mut pid = 0;
            info.ProcessId(&mut pid)?;
            if pid <= 0 {
                continue;
            }
            let group = found.entry(pid as u32).or_default();
            let iter = entry.AssociatedFrameInfos()?.GetIterator()?;
            let mut more = windows::core::BOOL::default();
            iter.HasCurrent(&mut more)?;
            while more.as_bool() {
                let mut raw = windows::core::PWSTR::null();
                if iter.GetCurrent()?.Source(&mut raw).is_ok() && !raw.is_null() {
                    group.record(&webview2_com::take_pwstr(raw), names);
                } else {
                    group.other = true;
                }
                iter.MoveNext(&mut more)?;
            }
        }
    }
    found.retain(|_, group| !group.ids.is_empty());
    Ok(found)
}

struct Reading {
    created: u64,
    cpu: u64,
    ram: u64,
    private: Option<u64>,
}
fn reading(pid: u32) -> Option<Reading> {
    fn ticks(t: FILETIME) -> u64 {
        (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
        let ok = GetProcessTimes(h, &mut start, &mut end, &mut kernel, &mut user);
        let (ram, private) = listening::resident_bytes(h);
        let _ = CloseHandle(h);
        ok.ok()?;
        (ticks(end) == 0 && ram > 0).then_some(Reading {
            created: ticks(start),
            cpu: ticks(kernel) + ticks(user),
            ram,
            private,
        })
    }
}

fn sample(groups: Processes, names: Names) -> String {
    let start = Instant::now();
    let first: Vec<_> = groups
        .into_iter()
        .filter_map(|(pid, owners)| Some((pid, owners, reading(pid)?)))
        .collect();
    if !first.is_empty() {
        std::thread::sleep(Duration::from_millis(1000));
    }
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    let mut rows = Vec::new();
    let mut missing: BTreeSet<_> = names.keys().collect();
    for (pid, group, before) in first {
        let Some(after) = reading(pid).filter(|r| r.created == before.created) else {
            continue;
        };
        let cpu = after.cpu.saturating_sub(before.cpu) as f64
            / (100_000. * cores * start.elapsed().as_secs_f64());
        let mb = after.ram as f64 / 1_048_576.;
        let mut label = group
            .ids
            .iter()
            .map(|id| names[id].as_str())
            .collect::<Vec<_>>()
            .join(" + ");
        for id in &group.ids {
            missing.remove(id);
        }
        if group.other {
            label.push_str(" + other frames");
        }
        if group.other || group.ids.len() > 1 {
            label.push_str(" (shared)");
        }
        let memory = match after.private {
            Some(bytes) => format!(
                "{:.1} MiB private · {mb:.1} MiB total",
                bytes as f64 / 1_048_576.
            ),
            None => format!("{mb:.1} MiB total"),
        };
        rows.push((after.ram, label, format!("{memory} · {cpu:.1}% CPU")));
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    let mut values: Vec<_> = rows
        .into_iter()
        .map(|(_, label, value)| (label, value))
        .collect();
    for id in missing {
        values.push((names[id].clone(), "No separate reading".into()));
    }
    json!(values).to_string()
}

pub fn request(app: &Browser, ticket: u64) -> Result<()> {
    let mut names = Names::new();
    for item in app.extensions.list().iter().filter(|i| i.enabled) {
        if let Some(id) = &item.runtime_id {
            names.insert(id.clone(), item.name.clone());
        }
    }
    if app.blocker.enabled()
        && let Some(id) = app.blocker.runtime_id()
    {
        names.insert(id, "uBlock Origin".into());
    }
    if let Some(id) = app.extensions.idm.runtime_id() {
        names.insert(id, "Internet Download Manager".into());
    }
    let replies = app.replies();
    let env = app.ui.environment().cast::<ICoreWebView2Environment13>()?;
    let done = webview2_com::GetProcessExtendedInfosCompletedHandler::create(Box::new(
        move |status, list| {
            let groups = status
                .ok()
                .and_then(|_| list)
                .and_then(|l| collect(&l, &names).ok());
            let replies = replies.clone();
            let names = names.clone();
            std::thread::spawn(move || {
                let data = groups.map_or_else(|| "null".into(), |g| sample(g, names));
                let _ = replies.send_event(Msg::ExtensionUsage(ticket, data));
            });
            Ok(())
        },
    ));
    unsafe {
        env.GetProcessExtendedInfos(&done)?;
    }
    Ok(())
}

#[test]
fn shared_resources_never_count_a_site_as_an_extension() {
    let names = Names::from([("a".into(), "One".into()), ("b".into(), "Two".into())]);
    let mut g = Owners::default();
    for src in [
        "chrome-extension://a/popup.html",
        "chrome-extension://a/options.html",
        "chrome-extension://b/",
        "https://a/",
        "about:blank",
    ] {
        g.record(src, &names);
    }
    assert!(g.other && g.ids.len() == 2);
    let report = sample(Processes::new(), names);
    assert!(report.contains("No separate reading") && !report.contains("0 MiB"));
}

#[test]
#[ignore = "benchmark bundled filter cache with disposable offline profiles"]
fn profile_blocker_cache() -> Result<()> {
    use tao::platform::windows::EventLoopBuilderExtWindows;
    let events = EventLoopBuilder::<Msg>::with_user_event()
        .with_any_thread(true)
        .build();
    let window = WindowBuilder::new().with_visible(false).build(&events)?;
    let root = tempfile::tempdir()?;
    let mut filters = None;
    for small in [false, true] {
        let session = profile::Profile::open(root.path(), false)?;
        {
            let dir = session.path().join("extension");
            ublock::unpack(&dir, true)?;
            let cache = dir.join("uBlock0.chromium/js/cachestorage.js");
            let code = fs::read_to_string(&cache)?;
            assert!(code.contains("data.length >= 1048576"));
            if small {
                fs::write(
                    &cache,
                    code.replace("data.length >= 1048576", "data.length >= 65536"),
                )?;
            }
            let mut ctx = WebContext::new(Some(session.path().join("Runtime")));
            let args = browser_arguments(&Settings::default())
                + " --proxy-server=http://127.0.0.1:1 --disable-quic";
            let page = WebViewBuilder::new_with_web_context(&mut ctx)
                .with_additional_browser_args(&args)
                .with_browser_extensions_enabled(true)
                .with_profile_name("Sites")
                .with_visible(false)
                .build_as_child(&window)?;
            let env = page.environment().cast::<ICoreWebView2Environment13>()?;
            let mut blocker = ublock::Blocker::new(page, session.path());
            blocker.start(true, false)?;
            let id = blocker.runtime_id().ok_or("missing extension")?;
            let names = Names::from([(id.clone(), "uBlock".into())]);
            let mut samples = Vec::new();
            let start = Instant::now();
            let mut peak = 0;
            while start.elapsed() < Duration::from_secs(24) {
                let (tx, rx) = std::sync::mpsc::channel();
                let known = names.clone();
                let done = webview2_com::GetProcessExtendedInfosCompletedHandler::create(Box::new(
                    move |status, list| {
                        let groups = status
                            .ok()
                            .and_then(|_| list)
                            .and_then(|l| collect(&l, &known).ok());
                        let _ = tx.send(groups);
                        Ok(())
                    },
                ));
                unsafe {
                    env.GetProcessExtendedInfos(&done)?;
                }
                let procs = webview2_com::wait_with_pump(rx)?.unwrap_or_default();
                for pid in procs.into_keys() {
                    if let Some(r) = reading(pid) {
                        peak = peak.max(r.private.unwrap_or(0));
                        if start.elapsed() >= Duration::from_secs(20) {
                            samples.push((r.ram, r.private.unwrap_or_default()));
                        }
                    }
                }
                std::thread::sleep(Duration::from_millis(90));
            }
            assert!(samples.len() > 5);
            samples.sort();
            let (total, private) = samples[samples.len() / 2];
            let panel = extensions::panel(
                &window,
                blocker.anchor(),
                &format!("chrome-extension://{id}/popup-fenix.html"),
            )?;
            let mut result = String::new();
            for _ in 0..40 {
                let (tx, rx) = std::sync::mpsc::channel();
                panel.evaluate_script_with_callback(
                    "(()=>{if(!globalThis.chrome?.storage)return null;chrome.storage.local.get('availableFilterLists',r=>{window.testCounts=Object.values(r.availableFilterLists||{}).filter(x=>!x.off).reduce((a,x)=>[a[0]+1,a[1]+(x.entryCount||0)],[0,0])});return window.testCounts})()",
                    move |v| {let _=tx.send(v);})?;
                result = webview2_com::wait_with_pump(rx)?;
                if result.starts_with('[') && result != "[0,0]" {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            eprintln!(
                "64k={small} total={}KiB private={}KiB peak={}KiB lists/filters={result}",
                total / 1024,
                private / 1024,
                peak / 1024
            );
            let counts: [u64; 2] = serde_json::from_str(&result)?;
            assert!(counts[0] > 2 && counts[1] > 10000);
            assert_eq!(*filters.get_or_insert(counts), counts);
        }
        session.close()?;
    }
    Ok(())
}
