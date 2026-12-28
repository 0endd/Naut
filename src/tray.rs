//! The notification icon only exists while the main window is hidden.
use crate::{Msg, Proxy, Result};
use std::{
    cell::RefCell,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{BOOL, HSTRING, w},
};
const CALLBACK: u32 = WM_APP + 0x427;
const SHOW: u32 = CALLBACK + 1;
const ID: usize = 714;
struct Handler {
    proxy: Proxy,
    icon: NOTIFYICONDATAW,
    restart: u32,
    armed_at: Option<Instant>,
    reopen_sent: bool,
}
thread_local! {static HANDLER:RefCell<Option<Handler>>=const{RefCell::new(None)};}
fn key(dir: &Path) -> HSTRING {
    let mut hash = DefaultHasher::new();
    dir.hash(&mut hash);
    HSTRING::from(format!("Naut.Background.{:016x}", hash.finish()))
}
pub struct Tray {
    hwnd: HWND,
    property: HSTRING,
}
impl Tray {
    pub fn new(hwnd: HWND, dir: &Path, proxy: Proxy) -> Result<Self> {
        let property = key(dir);
        unsafe {
            let handle = SendMessageW(hwnd, WM_GETICON, Some(WPARAM(ICON_SMALL as usize)), None);
            let mut icon = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: ID as u32,
                uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
                uCallbackMessage: CALLBACK,
                hIcon: if handle.0 != 0 {
                    HICON(handle.0 as _)
                } else {
                    LoadIconW(None, IDI_APPLICATION)?
                },
                ..Default::default()
            };
            for (slot, ch) in icon
                .szTip
                .iter_mut()
                .zip("Naut · Click to reopen, right-click to quit".encode_utf16())
            {
                *slot = ch;
            }
            SetWindowSubclass(hwnd, Some(callback), ID, 0).ok()?;
            let tray = Self { hwnd, property };
            HANDLER.with(|h| {
                h.replace(Some(Handler {
                    proxy,
                    icon,
                    restart: RegisterWindowMessageW(w!("TaskbarCreated")),
                    armed_at: None,
                    reopen_sent: false,
                }))
            });
            SetPropW(hwnd, &tray.property, Some(HANDLE(ID as _)))?;
            let added =
                HANDLER.with(|h| Shell_NotifyIconW(NIM_ADD, &h.borrow().as_ref().unwrap().icon));
            added.ok()?;
            Ok(tray)
        }
    }
    pub fn arm(&self) {
        HANDLER.with(|h| {
            if let Some(handler) = h.borrow_mut().as_mut() {
                handler.armed_at = Some(Instant::now());
                handler.reopen_sent = false;
            }
        });
    }
    pub fn is_settled(&self) -> bool {
        HANDLER.with(|h| {
            h.borrow()
                .as_ref()
                .and_then(|handler| handler.armed_at)
                .is_some_and(|at| at.elapsed() >= Duration::from_millis(600))
        })
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            let _ = RemoveWindowSubclass(self.hwnd, Some(callback), ID);
            let _ = RemovePropW(self.hwnd, &self.property);
            if let Some(handler) = HANDLER.with(|h| h.take()) {
                let _ = Shell_NotifyIconW(NIM_DELETE, &handler.icon);
            }
        }
    }
}
pub fn reopen(dir: &Path) -> bool {
    struct Search {
        key: HSTRING,
        found: bool,
    }
    unsafe extern "system" fn find(hwnd: HWND, data: LPARAM) -> BOOL {
        unsafe {
            let search = &mut *(data.0 as *mut Search);
            if GetPropW(hwnd, &search.key).0 as usize == ID
                && PostMessageW(Some(hwnd), SHOW, WPARAM(0), LPARAM(0)).is_ok()
            {
                search.found = true;
                return false.into();
            }
        }
        true.into()
    }
    let mut search = Search {
        key: key(dir),
        found: false,
    };
    unsafe {
        let _ = EnumWindows(Some(find), LPARAM((&mut search as *mut Search) as isize));
    }
    search.found
}
fn menu(hwnd: HWND) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return 0;
        };
        let _ = AppendMenuW(menu, MF_STRING, 1, w!("Reopen Naut"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, 2, w!("Quit Naut"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        choice.0 as u32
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
    let choice = if msg == SHOW {
        1
    } else if msg == CALLBACK && wparam.0 == ID {
        match lparam.0 as u32 {
            WM_LBUTTONUP | WM_LBUTTONDBLCLK => 1,
            WM_RBUTTONUP => menu(hwnd),
            _ => 0,
        }
    } else {
        let mut external_restore = false;
        HANDLER.with(|h| {
            if let Some(handler) = h.borrow_mut().as_mut() {
                if msg != 0
                    && msg == handler.restart
                    && !unsafe { Shell_NotifyIconW(NIM_ADD, &handler.icon) }.as_bool()
                {
                    let _ = handler.proxy.send_event(Msg::TrayOpen);
                } else if let Some(armed_at) = handler.armed_at
                    && !handler.reopen_sent
                {
                    let settled = armed_at.elapsed() >= Duration::from_millis(600);
                    let visible = unsafe { IsWindowVisible(hwnd) }.as_bool();
                    let triggered = (msg == WM_SHOWWINDOW && wparam.0 != 0 && settled)
                        || (msg == WM_WINDOWPOSCHANGED && visible && settled)
                        || (msg == WM_ACTIVATE
                            && (wparam.0 & 0xFFFF) != WA_INACTIVE as usize
                            && visible
                            && armed_at.elapsed() >= Duration::from_millis(250))
                        || (msg == WM_SYSCOMMAND
                            && matches!((wparam.0 & 0xFFF0) as u32, SC_RESTORE | SC_MAXIMIZE))
                        || (visible
                            && matches!(
                                msg,
                                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_NCLBUTTONDOWN | WM_KEYDOWN
                            ));
                    if triggered {
                        handler.reopen_sent = true;
                        external_restore = true;
                        let _ = handler.proxy.send_event(Msg::TrayOpen);
                    }
                }
            }
        });
        if external_restore {
            unsafe {
                let _ = SendMessageW(hwnd, WM_SETREDRAW, Some(WPARAM(1)), None);
            }
        }
        return unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) };
    };
    HANDLER.with(|h| {
        if let Some(handler) = h.borrow().as_ref() {
            let event = match choice {
                1 => Msg::TrayOpen,
                2 => Msg::TrayQuit,
                _ => return,
            };
            let _ = handler.proxy.send_event(event);
        }
    });
    LRESULT(0)
}
