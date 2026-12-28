use super::*;
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

#[derive(Clone,Copy,PartialEq,Eq,serde::Deserialize)]
#[serde(rename_all="lowercase")]
pub enum Decision { Block, Once, Always }

pub struct Request {
    args: ICoreWebView2PermissionRequestedEventArgs,
    deferred: ICoreWebView2Deferral,
    pub kind: COREWEBVIEW2_PERMISSION_KIND,
    pub origin: String,
    pub top_origin: String,
}
impl Request {
    pub fn new(
        args: ICoreWebView2PermissionRequestedEventArgs,
        kind: COREWEBVIEW2_PERMISSION_KIND,
        origin: String,
        top_origin: String,
    ) -> windows::core::Result<Self> {
        let deferred = unsafe { args.GetDeferral()? };
        Ok(Self {
            args,
            deferred,
            kind,
            origin,
            top_origin,
        })
    }
    pub fn allow(&self, remember:bool)->windows::core::Result<()> {
        unsafe {
            self.args.cast::<ICoreWebView2PermissionRequestedEventArgs3>()?.SetSavesInProfile(remember)?;
            self.args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)
        }
    }
}
impl Drop for Request {
    fn drop(&mut self) {
        // Pending requests start denied. Dismissal or shutdown always resolves them.
        unsafe {
            let _ = self.deferred.Complete();
        }
    }
}

#[derive(Default)]
struct Pending {
    serial: u64,
    items: VecDeque<(u64, u64, Request)>,
}
#[derive(Default, Clone)]
pub struct Queue(Rc<RefCell<Pending>>);
impl Queue {
    pub fn first_tab(&self) -> Option<u64> {
        self.0.borrow().items.front().map(|(_,id,_)| *id)
    }
    pub fn push(&self, id: u64, request: Request, proxy: &Proxy) {
        let mut q = self.0.borrow_mut();
        if q.items.len() >= 8 {
            return;
        }
        q.serial += 1;
        let serial = q.serial;
        q.items.push_back((serial, id, request));
        if q.items.len() == 1 {
            let _ = proxy.send_event(Msg::DevicePrompt);
        }
    }
}

impl Browser {
    fn can_remember_device(&self,r:&Request)->bool {
        !self.incognito && !self.tabs[self.active].private &&
        r.origin==r.top_origin && r.origin.starts_with("https://")
    }
    fn valid_device_request(&self, id: u64, r: &Request) -> bool {
        self.tray.is_none()
            && !self.window.is_minimized()
            && self.tabs[self.active].id == id
            && self.policy.prompts(r.kind)
            && self
                .page()
                .and_then(|p| p.url().ok())
                .and_then(|u| icons::origin(&u))
                .as_deref()
                == Some(r.top_origin.as_str())
    }
    pub fn display_device_prompt(&self) -> Result<()> {
        let (token, script) = {
            let q = self.devices.0.borrow();
            let Some((token, id, r)) = q.items.front() else {
                return Ok(());
            };
            let device = if r.kind == COREWEBVIEW2_PERMISSION_KIND_CAMERA {
                "Camera"
            } else {
                "Microphone"
            };
            (
                *token,
                self.valid_device_request(*id, r).then(|| {
                    format!(
                        "devicePrompt({})",
                        json!({"token":token,"id":id,"site":r.origin,"device":device,"remember":self.can_remember_device(r),"temporary":!self.saved_profile})
                    )
                }),
            )
        };
        if let Some(script) = script
            && self.ui.evaluate_script(&script).is_ok()
        {
            return Ok(());
        }
        self.answer_device(token, Decision::Block);
        Ok(())
    }
    pub fn answer_device(&self, token: u64, decision: Decision) {
        let item = {
            let mut q = self.devices.0.borrow_mut();
            if q.items.front().map(|x| x.0) != Some(token) {
                return;
            }
            q.items.pop_front()
        };
        if let Some((_, id, r)) = item {
            if decision!=Decision::Block && self.valid_device_request(id, &r)
                && (decision!=Decision::Always || self.can_remember_device(&r)) {
                let _=r.allow(decision==Decision::Always);
            }
            // Completion can synchronously trigger the next device request.
            let more = !self.devices.0.borrow().items.is_empty();
            drop(r);
            if more {
                let _ = self.proxy.send_event(Msg::DevicePrompt);
            }
        }
    }
}
