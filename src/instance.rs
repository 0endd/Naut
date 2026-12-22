//! Single-instance CLI URL parsing and profile-scoped WM_COPYDATA handoff.
use crate::{Msg, Proxy, Result};
use std::{
    cell::RefCell,
    ffi::OsString,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM},
        System::DataExchange::COPYDATASTRUCT,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{BOOL, HSTRING},
};

const ID: usize = 715;
const MAGIC: usize = 0x4E41_5554; // "NAUT"
const MAX_URL_BYTES: u32 = 16384;

thread_local! {
    static PROXY: RefCell<Option<Proxy>> = const { RefCell::new(None) };
}

fn key(dir: &Path) -> HSTRING {
    let mut hash = DefaultHasher::new();
    dir.hash(&mut hash);
    HSTRING::from(format!("Naut.Instance.{:016x}", hash.finish()))
}

pub fn parse_launch_url<I: IntoIterator<Item = OsString>>(args: I) -> Option<String> {
    for raw in args {
        let Ok(arg) = raw.into_string() else {
            continue;
        };
        let s = arg.trim();
        if s.is_empty()
            || matches!(
                s,
                "--incognito"
                    | "--new-window"
                    | "--register-browser"
                    | "--single-argument"
                    | "--url"
                    | "-url"
                    | "--"
            )
            || s.starts_with("--resume-naut=")
            || s.starts_with("--data-dir=")
        {
            continue;
        }
        let candidate = s
            .strip_prefix("--url=")
            .or_else(|| s.strip_prefix("-url="))
            .unwrap_or(s)
            .trim();
        if crate::privacy::is_web(candidate) {
            return Some(candidate.to_owned());
        }
    }
    None
}

pub fn handoff(dir: &Path, url: Option<&str>) -> bool {
    struct Search<'a> {
        key: HSTRING,
        bytes: &'a [u8],
        found: bool,
    }
    unsafe extern "system" fn find(hwnd: HWND, data: LPARAM) -> BOOL {
        unsafe {
            let search = &mut *(data.0 as *mut Search<'_>);
            if GetPropW(hwnd, &search.key).0 as usize != ID {
                return true.into();
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != 0 {
                let _ = AllowSetForegroundWindow(pid);
            }
            let cds = COPYDATASTRUCT {
                dwData: MAGIC,
                cbData: search.bytes.len() as u32,
                lpData: if search.bytes.is_empty() {
                    std::ptr::null_mut()
                } else {
                    search.bytes.as_ptr() as *mut _
                },
            };
            let mut result = 0usize;
            let sent = SendMessageTimeoutW(
                hwnd,
                WM_COPYDATA,
                WPARAM(0),
                LPARAM((&cds as *const COPYDATASTRUCT) as isize),
                SMTO_ABORTIFHUNG | SMTO_BLOCK,
                5000,
                Some(&mut result),
            );
            if sent.0 != 0 && result == 1 {
                search.found = true;
                return false.into();
            }
        }
        true.into()
    }
    let bytes = url.unwrap_or("").as_bytes();
    if bytes.len() > MAX_URL_BYTES as usize {
        return false;
    }
    let mut search = Search {
        key: key(dir),
        bytes,
        found: false,
    };
    unsafe {
        let _ = EnumWindows(Some(find), LPARAM((&mut search as *mut Search<'_>) as isize));
    }
    search.found
}

pub fn is_only_receiver(current: HWND, dir: &Path) -> bool {
    struct Search {
        key: HSTRING,
        current: HWND,
        another: bool,
    }
    unsafe extern "system" fn find(hwnd: HWND, data: LPARAM) -> BOOL {
        let search = unsafe { &mut *(data.0 as *mut Search) };
        if hwnd != search.current && unsafe { GetPropW(hwnd, &search.key) }.0 as usize == ID {
            search.another = true;
        }
        (!search.another).into()
    }
    let mut search = Search { key: key(dir), current, another: false };
    unsafe {
        if GetPropW(current, &search.key).0 as usize != ID {
            return false;
        }
        EnumWindows(Some(find), LPARAM((&mut search as *mut Search) as isize)).is_ok()
            && !search.another
    }
}

pub struct Receiver {
    hwnd: HWND,
    property: HSTRING,
}

impl Receiver {
    pub fn new(hwnd: HWND, dir: &Path, proxy: Proxy) -> Result<Self> {
        let property = key(dir);
        unsafe {
            SetWindowSubclass(hwnd, Some(callback), ID, 0).ok()?;
            if let Err(e) = SetPropW(hwnd, &property, Some(HANDLE(ID as _))) {
                let _ = RemoveWindowSubclass(hwnd, Some(callback), ID);
                return Err(e.into());
            }
        }
        PROXY.with(|slot| slot.replace(Some(proxy)));
        Ok(Self { hwnd, property })
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        unsafe {
            let _ = RemoveWindowSubclass(self.hwnd, Some(callback), ID);
            let _ = RemovePropW(self.hwnd, &self.property);
        }
        PROXY.with(|slot| {
            slot.take();
        });
    }
}

unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_COPYDATA && lparam.0 != 0 {
        let cds = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
        if cds.dwData == MAGIC && cds.cbData <= MAX_URL_BYTES {
            let payload = if cds.cbData == 0 {
                Some(None)
            } else if !cds.lpData.is_null() {
                let slice = unsafe {
                    std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize)
                };
                std::str::from_utf8(slice)
                    .ok()
                    .map(str::trim)
                    .filter(|s| crate::privacy::is_web(s))
                    .map(|s| Some(s.to_owned()))
            } else {
                None
            };
            if let Some(url) = payload {
                PROXY.with(|slot| {
                    if let Some(proxy) = slot.borrow().as_ref() {
                        let _ = proxy.send_event(Msg::ExternalUrl(url));
                    }
                });
                return LRESULT(1);
            }
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use tao::{
        event::Event,
        event_loop::{ControlFlow, EventLoopBuilder},
        platform::{
            run_return::EventLoopExtRunReturn,
            windows::{EventLoopBuilderExtWindows, WindowExtWindows},
        },
        window::WindowBuilder,
    };

    fn os_args(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    #[test]
    fn parses_bare_and_flag_prefixed_launch_urls() {
        assert_eq!(
            parse_launch_url(os_args(&["https://auth.openai.com/oauth/authorize?x=1"])),
            Some("https://auth.openai.com/oauth/authorize?x=1".into())
        );
        assert_eq!(
            parse_launch_url(os_args(&[
                "--single-argument",
                "https://auth.openai.com/start"
            ])),
            Some("https://auth.openai.com/start".into())
        );
        assert_eq!(
            parse_launch_url(os_args(&["--url=https://example.org/login"])),
            Some("https://example.org/login".into())
        );
        assert_eq!(
            parse_launch_url(os_args(&["-url", "http://localhost:1455/auth/callback"])),
            Some("http://localhost:1455/auth/callback".into())
        );
        assert_eq!(
            parse_launch_url(os_args(&[
                "--incognito",
                "--new-window",
                "--resume-naut=window-abc.bin",
                "--register-browser",
                "--",
            ])),
            None
        );
        assert_eq!(
            parse_launch_url(os_args(&["javascript:alert(1)"])),
            None
        );
        assert_eq!(parse_launch_url(os_args(&["file:///C:/test.html"])), None);
        assert_eq!(parse_launch_url(os_args(&["--url=file:///C:/x"])), None);
    }

    #[test]
    fn handoff_delivers_url_only_to_matching_profile() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let mut events = EventLoopBuilder::<Msg>::with_user_event()
            .with_any_thread(true)
            .build();
        let window = WindowBuilder::new().with_visible(false).build(&events)?;
        let hwnd = HWND(window.hwnd() as _);
        let receiver = Receiver::new(hwnd, profile.path(), events.create_proxy())?;
        assert!(is_only_receiver(hwnd, profile.path()));
        {
            let other = WindowBuilder::new().with_visible(false).build(&events)?;
            let other_hwnd = HWND(other.hwnd() as _);
            let property = key(profile.path());
            unsafe { SetPropW(other_hwnd, &property, Some(HANDLE(ID as _)))?; }
            assert!(!is_only_receiver(hwnd, profile.path()));
            unsafe { let _ = RemovePropW(other_hwnd, &property); }
        }
        assert!(is_only_receiver(hwnd, profile.path()));

        assert!(!handoff(&profile.path().join("other"), Some("https://example.org/")));
        assert!(handoff(profile.path(), Some("https://example.org/login")));
        assert!(handoff(profile.path(), None));

        let mut received = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(2);
        events.run_return(|event, _, flow| {
            *flow = ControlFlow::WaitUntil(deadline);
            if let Event::UserEvent(Msg::ExternalUrl(url)) = event {
                received.push(url);
                if received.len() == 2 {
                    *flow = ControlFlow::Exit;
                }
            } else if Instant::now() >= deadline {
                *flow = ControlFlow::Exit;
            }
        });
        assert_eq!(
            received,
            vec![Some("https://example.org/login".into()), None]
        );
        drop(receiver);
        assert!(!handoff(profile.path(), Some("https://example.org/")));
        Ok(())
    }
}
