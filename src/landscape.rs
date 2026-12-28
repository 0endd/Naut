//! Deterministic new-tab geometry. The same Canvas 2D painter handles both
//! transports so DPI, CSS filters and antialiasing remain browser-controlled.
use super::*;

pub struct Request {
    pub id: u32,
    width: u32,
    height: u32,
}
impl Request {
    pub fn parse(message: &str) -> Option<Self> {
        let [id, width, height] = serde_json::from_str::<[u32; 3]>(message).ok()?;
        if width == 0
            || height == 0
            || width > 16384
            || height > 16384
            || width * height > 64 * 1024 * 1024
        {
            return None;
        }
        Some(Self { id, width, height })
    }
    pub fn compute(&self) -> Vec<f32> {
        let mut seed = 2514_u32;
        let mut rand = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed as f64 / 4294967296.
        };
        let (w, h) = (self.width as f64, self.height as f64);
        let horizon = h * 0.792;
        let mx = w * 0.786;
        let radius = w.min(h) * 0.057;
        let stars = (self.width * self.height).div_ceil(2400);
        let mut data = Vec::with_capacity(6000 + stars as usize * 5 + self.width as usize * 100);
        data.push(stars as f32);
        for _ in 0..stars {
            let (x, y, a) = (rand() * w, rand() * h * 0.64, rand());
            data.extend([
                x as f32,
                y as f32,
                (a * 0.98 + 0.22) as f32,
                ((0.2 + 0.66 * a) * (1. - y / h)) as f32,
                if a > 0.975 { 1. } else { 0. },
            ]);
        }
        // Three ridges, one height every two logical pixels.
        let n = self.width / 2 + 2;
        data.push(n as f32);
        for (height, amp, curve, jag) in [
            (0.64, 0.04, 0.13, 2.5),
            (0.7, 0.038, 0.14, 2.),
            (0.755, 0.02, 0.18, 2.),
        ] {
            let (a, b, mut t) = (rand() * 12., rand() * 15., 0.);
            for i in 0..n {
                let u = (i * 2) as f64 / w;
                t = t * 0.93 + (rand() - 0.5) * jag;
                let y = h * height
                    + h * amp
                        * ((18. * u + a).sin()
                            + 0.46 * (44. * u + b).sin()
                            + 0.23 * (91. * u + a).cos())
                    + t
                    - h * curve * ((u - 0.55).abs() * 2.).powi(2);
                data.push(y as f32);
            }
        }
        for _ in 0..1100 {
            let (t, x) = (rand(), rand() * w);
            let tint = if (x - mx).abs() < rand() * radius * (1. + 2. * t) {
                0.
            } else if rand() < 0.5 {
                1.
            } else {
                2.
            };
            data.extend([
                tint,
                x as f32,
                (horizon + t * (h - horizon)) as f32,
                (rand() * (6. + 35. * t)) as f32,
                (rand() * 1.5) as f32,
            ]);
        }
        for (right, span, base, slant, size) in [
            (false, 0.51, 0.825, 0.17, 0.073),
            (true, 0.32, 0.815, 0.14, 0.069),
            (true, 0.24, 0.925, 0.23, 0.16),
            (false, 0.41, 0.918, 0.215, 0.15),
            (false, 0.44, 1.025, 0.24, 0.255),
            (true, 0.39, 1.035, 0.19, 0.26),
        ] {
            let count = (w * span / 1.75).ceil() as u32;
            data.push(count as f32);
            for i in 0..count {
                let offset = i as f64 * 1.75;
                let t = offset / (w * span);
                let x = if right { w - offset } else { offset };
                let y = h * (base - slant * (1. - t).powf(1.4)) + (14. * t).sin() * 5.;
                let height = h * size * (0.22 + rand() * 0.78) * (1. - t).powf(0.58);
                let bottom = h * base
                    + h * (0.22 * (1. - t).powf(0.66)
                        + 0.013 * (17. * t).sin()
                        + 0.004 * (52. * t).sin())
                    + 14.;
                data.extend([
                    x as f32,
                    y as f32,
                    (bottom - y).max(2.) as f32,
                    (y - height) as f32,
                ]);
                for dir in [1., -1.] {
                    if dir < 0. {
                        data.extend([x as f32, (y + 2.) as f32])
                    }
                    for j in 1..=8 {
                        let f = if dir > 0. { j } else { 9 - j } as f64 / 8.;
                        let step = height * f;
                        data.extend([
                            (x + dir * step * 0.16) as f32,
                            (y - height + step) as f32,
                            (x + dir * step * 0.075) as f32,
                            (y - height + step * 0.89) as f32,
                        ]);
                    }
                }
            }
        }
        data
    }
}

pub fn present(ui: &WebView, id: u32, data: &[f32]) -> Result<()> {
    // A read-only mapping avoids serializing thousands of coordinates as
    // JavaScript. No buffer stays resident after the canvas is painted.
    let shared = || -> windows::core::Result<()> {
        let size = std::mem::size_of_val(data);
        unsafe {
            let env = ui.environment().cast::<ICoreWebView2Environment12>()?;
            let core = ui.webview().cast::<ICoreWebView2_17>()?;
            let buffer = env.CreateSharedBuffer(size as u64)?;
            let mut dst = std::ptr::null_mut();
            buffer.Buffer(&mut dst)?;
            if dst.is_null() {
                return Err(windows::core::Error::from_hresult(
                    windows::Win32::Foundation::E_POINTER,
                ));
            }
            // WebView2 allocated exactly size bytes. No writes after posting.
            std::ptr::copy_nonoverlapping(data.as_ptr().cast::<u8>(), dst, size);
            let result = core.PostSharedBufferToScript(
                &buffer,
                COREWEBVIEW2_SHARED_BUFFER_ACCESS_READ_ONLY,
                &HSTRING::from(json!({"landscape":id}).to_string()),
            );
            let _ = buffer.Close();
            result
        }
    };
    if shared().is_err() {
        // Older runtimes can still display the same drawing.
        ui.evaluate_script(&format!(
            "window.drawNautScene?.({id},{})",
            serde_json::to_string(data)?
        ))?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn webview_scene_matches_original_canvas() -> Result<()> {
        use tao::platform::windows::EventLoopBuilderExtWindows;
        let dir = tempfile::tempdir()?;
        let mut events = EventLoopBuilder::<Msg>::with_user_event()
            .with_any_thread(true)
            .build();
        let window = WindowBuilder::new().with_visible(false).build(&events)?;
        let mut ctx = WebContext::new(Some(dir.path().join("Canvas")));
        let proxy = events.create_proxy();
        let ui = WebViewBuilder::new_with_web_context(&mut ctx)
            .with_incognito(true)
            .with_ipc_handler(move |req| {
                if let Ok((op, arg)) = serde_json::from_str::<(String, String)>(req.body()) {
                    send(&proxy, &op, &arg);
                }
            })
            .with_html(ui_html())
            .build_as_child(&window)?;
        let mut results = Vec::new();
        let mut error = None;
        let until = Instant::now() + Duration::from_secs(15);
        events.run_return(|event, _, flow| {
            *flow = ControlFlow::WaitUntil(until);
            if Instant::now() >= until {
                *flow = ControlFlow::Exit;
                return;
            }
            if let Event::UserEvent(Msg::Command(op, arg)) = event {
                match op.as_str() {
                    "ready" => ui
                        .evaluate_script(include_str!("test_landscape.js"))
                        .unwrap(),
                    "landscape" => {
                        let req = Request::parse(&arg).unwrap();
                        let start = Instant::now();
                        let coords = req.compute();
                        eprintln!(
                            "{} x {}, {:?} to calculate {} coordinate bytes",
                            req.width,
                            req.height,
                            start.elapsed(),
                            coords.len() * 4
                        );
                        present(&ui, req.id, &coords).unwrap();
                    }
                    "difference" => results.push(arg),
                    "complete" => {
                        if !arg.is_empty() {
                            error = Some(arg)
                        }
                        *flow = ControlFlow::Exit
                    }
                    _ => {}
                }
            }
        });
        assert!(error.is_none(), "{error:?}");
        assert_eq!(results.len(), 3);
        for line in results {
            eprintln!("{line}");
            let r: serde_json::Value = serde_json::from_str(&line)?;
            assert!(r["fraction"].as_f64().unwrap() < 0.0001, "{line}");
        }
        Ok(())
    }
    #[test]
    fn bounded_repeatable_geometry() {
        assert!(Request::parse("[1,0,500]").is_none());
        assert!(Request::parse("[1,65535,400]").is_none());
        let r = Request::parse("[2,1408,768]").unwrap();
        let a = r.compute();
        assert_eq!(a, r.compute());
        assert!(a.iter().all(|x| x.is_finite()));
        assert!(a.len() * 4 < 640 * 1024);
    }
}
