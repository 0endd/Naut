//! Pass popup requests to WebView2 intact. A POST, a download or a redirect
//! cannot be reproduced reliably by loading the requested URL as a new GET.
use super::*;
use std::{cell::RefCell, collections::VecDeque, rc::Rc};
use webview2_com::{NewWindowRequestedEventHandler, take_pwstr};
use windows::core::PWSTR;

struct Request {
    source: u64,
    url: String,
    args: ICoreWebView2NewWindowRequestedEventArgs,
    deferral: ICoreWebView2Deferral,
}
impl Drop for Request {
    fn drop(&mut self) {
        unsafe {
            let _ = self.deferral.Complete();
        }
    }
}

struct Pending {
    tab: Tab,
    deadline: Instant,
}
#[derive(Default)]
pub struct Popups {
    requests: Rc<RefCell<VecDeque<Request>>>,
    pages: Vec<Pending>,
}
impl Popups {
    pub fn observe(
        &self,
        page: &WebView,
        source: u64,
        proxy: Proxy,
        gate: player::Gate,
    ) -> Result<()> {
        let requests = Rc::downgrade(&self.requests);
        unsafe {
            let mut token = 0;
            page.webview().add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |sender, args| {
                    let Some(args) = args else { return Ok(()) };
                    args.SetHandled(true)?;
                    let mut uri = PWSTR::null();
                    args.Uri(&mut uri)?;
                    let url = take_pwstr(uri);
                    if protocol::ignore_reopen(sender.as_ref(), &url, |v| args.IsUserInitiated(v)) {
                        return Ok(());
                    }
                    if let Some(NewWindowResponse::Create { webview }) = gate.take(source, &url) {
                        return args.SetNewWindow(&webview);
                    }
                    let Some(queue) = requests.upgrade() else {
                        return Ok(());
                    };
                    if queue.borrow().len() >= 8 {
                        return Ok(());
                    }
                    let deferral = args.GetDeferral()?;
                    queue.borrow_mut().push_back(Request {
                        source,
                        url,
                        args,
                        deferral,
                    });
                    let _ = proxy.send_event(Msg::NewWindow(source));
                    Ok(())
                })),
                &mut token,
            )?;
        }
        Ok(())
    }
    pub fn take_download(&mut self, id: u64) -> Option<WebView> {
        let index = self.pages.iter().position(|p| p.tab.id == id)?;
        self.pages.remove(index).tab.page
    }
    pub fn pages(&self) -> impl Iterator<Item = &Tab> {
        self.pages.iter().map(|p| &p.tab)
    }
    pub fn clear_private(&mut self) {
        self.pages.retain(|p| !p.tab.private)
    }
    pub fn expire(&mut self, now: Instant) {
        self.pages.retain(|p| p.deadline > now)
    }
    pub fn deadline(&self) -> Option<Instant> {
        self.pages.iter().map(|p| p.deadline).min()
    }
    #[cfg(test)]
    pub(crate) fn take_request_for_test(&self) -> Option<TestRequest> {
        self.requests.borrow_mut().pop_front().map(TestRequest)
    }
}
#[cfg(test)]
pub(crate) struct TestRequest(Request);
#[cfg(test)]
impl TestRequest {
    pub(crate) fn attach(&self, view: &WebView) -> Result<()> {
        unsafe { self.0.args.SetNewWindow(&view.webview())? };
        Ok(())
    }
}
impl Browser {
    pub fn accept_popup(&mut self) -> Result<()> {
        let Some(request) = self.popups.requests.borrow_mut().pop_front() else {
            return Ok(());
        };
        let Some(source) = self.tabs.iter().find(|t| t.id == request.source) else {
            return Ok(());
        };
        let url = &request.url;
        if crate::protocol::extract_scheme(url).is_some() {
            let _ = self
                .proxy
                .send_event(Msg::ExternalProtocol(request.source, url.clone()));
            return Ok(());
        }
        if self.popups.pages.len() >= 8
            || !(url == "about:blank"
                || self.policy.allows(url)
                || url
                    .strip_prefix("blob:")
                    .is_some_and(|u| self.policy.allows(u)))
        {
            return Ok(());
        }
        let private = source.private;
        self.counter += 1;
        let mut tab = Tab::new(self.counter);
        tab.private = private;
        tab.zoom = self.prefs.zoom;
        tab.opener = Some(request.source);
        let page = self.create_page(tab.id, private)?;
        unsafe {
            request.args.SetNewWindow(&page.webview())?;
        }
        tab.page = Some(page);
        self.popups.pages.push(Pending {
            tab,
            deadline: Instant::now() + Duration::from_secs(60),
        });
        Ok(())
    }
    pub fn commit_popup(&mut self, id: u64) -> Result<()> {
        let Some(index) = self.popups.pages.iter().position(|p| p.tab.id == id) else {
            return Ok(());
        };
        let page = self.popups.pages[index].tab.page.as_ref().unwrap();
        let url = page.url()?;
        if url == "about:blank" || url.is_empty() {
            return Ok(());
        }
        let mut tab = self.popups.pages.remove(index).tab;
        let Some(source) = self.tabs.iter().find(|t| Some(t.id) == tab.opener) else {
            if let Some(view) = tab.page.take()
                && let Some(list) = self.downloads_for(tab.private)
            {
                list.hold_popup(id, view);
            }
            return Ok(());
        };
        // Some download endpoints redirect a popup back to the opener.
        if url == source.url {
            if let Some(view) = tab.page.take()
                && let Some(list) = self.downloads_for(tab.private)
            {
                list.hold_popup(id, view);
            }
            return Ok(());
        }
        let foreground = self.prefs.new_foreground && source.id == self.tabs[self.active].id;
        // A title event can arrive before the document is visible in the strip.
        let mut title = PWSTR::null();
        if unsafe {
            tab.page
                .as_ref()
                .unwrap()
                .webview()
                .DocumentTitle(&mut title)
        }
        .is_ok()
        {
            tab.title = take_pwstr(title)
                .chars()
                .filter(|c| !c.is_control())
                .take(160)
                .collect();
        }
        tab.volume = self.site_volume.get(&url, tab.private);
        tab.url = url;
        tab.loading = true;
        let now = Instant::now();
        tab.last_active = now;
        if !foreground && self.prefs.saver {
            tab.sleep_at = Some(now + MEMORY_DELAY)
        }
        self.tabs.push(tab);
        if foreground {
            self.select(self.tabs.len() - 1)
        }
        Ok(())
    }
}

#[cfg(test)]
pub fn verify_post(
    web: &WebView,
    ui: &WebView,
    parent: &Window,
    proxy: Proxy,
    root: &std::path::Path,
) -> Result<()> {
    use std::{
        io::{Read, Write},
        net::TcpListener,
        thread,
    };
    let server = TcpListener::bind("127.0.0.1:0")?;
    server.set_nonblocking(true)?;
    let address = server.local_addr()?;
    let endpoint = thread::spawn(move || {
        for _ in 0..250 {
            if let Ok((mut stream, _)) = server.accept() {
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut buf = [0; 8192];
                let mut n = 0;
                while n < buf.len() {
                    let Ok(count) = stream.read(&mut buf[n..]) else {
                        break;
                    };
                    if count == 0 {
                        break;
                    }
                    n += count;
                    if buf[..n].ends_with(b"test=naut") {
                        break;
                    }
                }
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Disposition: attachment; filename=post.txt\r\nContent-Type: text/plain\r\nContent-Length: 6\r\nConnection: close\r\n\r\nsam").unwrap();
                stream.flush().unwrap();
                thread::sleep(Duration::from_millis(500));
                stream.write_all(b"ple").unwrap();
                return String::from_utf8_lossy(&buf[..n]).into_owned();
            }
            thread::sleep(Duration::from_millis(20))
        }
        String::new()
    });
    let mut popups = Popups::default();
    popups.observe(web, 1, proxy.clone(), Default::default())?;
    let pump = || -> Result<()> {
        let (tx, rx) = std::sync::mpsc::channel();
        ui.evaluate_script_with_callback("1", move |_| {
            let _ = tx.send(());
        })?;
        webview2_com::wait_with_pump(rx)?;
        thread::sleep(Duration::from_millis(20));
        Ok(())
    };
    web.evaluate_script(&format!(r#"document.body.innerHTML='<form action="http://{address}/save" method="post" target="_blank"><input name="test" value="naut"></form>';document.forms[0].submit()"#))?;
    for _ in 0..120 {
        pump()?;
        if !popups.requests.borrow().is_empty() {
            break;
        }
    }
    let request = popups
        .requests
        .borrow_mut()
        .pop_front()
        .ok_or("Missing popup request")?;
    let target = root.join("post.txt");
    let child = WebViewBuilder::new()
        .with_environment(web.environment())
        .with_incognito(true)
        .with_visible(false)
        .build_as_child(parent)?;
    downloads::test_destination(&child, &target)?;
    let list = downloads::Downloads::default();
    list.observe(&child, proxy, 2, false, None, None, crate::downloads::Protection::new(true))?;
    unsafe {
        request.args.SetNewWindow(&child.webview())?;
    }
    drop(request);
    let mut tab = Tab::new(2);
    tab.page = Some(child);
    popups.pages.push(Pending { tab, deadline: Instant::now() + Duration::from_secs(60) });
    let mut held = false;
    for _ in 0..250 {
        pump()?;
        if !held && list.transferring(2) {
            list.hold_popup(2, popups.take_download(2).unwrap());
            held = true;
        }
        if target.exists() && !list.transferring(2) {
            break;
        }
    }
    assert!(held && popups.pages.is_empty(), "popup transfer was never tracked");
    assert!(!list.transferring(2), "finished transfer still active");
    list.release_finished();
    let req = endpoint.join().unwrap();
    assert!(
        req.starts_with("POST /save ") && req.ends_with("test=naut"),
        "POST data was lost"
    );
    assert_eq!(std::fs::read_to_string(target)?, "sample");
    Ok(())
}
