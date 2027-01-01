//! Optional comparison against the previous local source archive. This uses
//! disposable WebView2 profiles, silent synthetic media, and no external sites.
use super::*;
use sha2::{Digest, Sha256};
use std::io::Read;
use tao::platform::windows::EventLoopBuilderExtWindows;

fn run(view: &WebView, expr: &str) -> Result<serde_json::Value> {
    let (tx, rx) = std::sync::mpsc::channel();
    let params = HSTRING::from(
        json!({"expression":expr,"awaitPromise":true,"userGesture":true,"returnByValue":true})
            .to_string(),
    );
    unsafe {
        view.webview().CallDevToolsProtocolMethod(
            windows::core::w!("Runtime.evaluate"),
            &params,
            &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                move |_, s| {
                    let _ = tx.send(s);
                    Ok(())
                },
            )),
        )?;
    }
    let response: serde_json::Value = serde_json::from_str(&webview2_com::wait_with_pump(rx)?)?;
    if response.get("exceptionDetails").is_some() {
        return Err(response.to_string().into());
    }
    Ok(response["result"]["value"].clone())
}

type Archive = zip::ZipArchive<std::io::Cursor<Vec<u8>>>;

fn baseline() -> Result<(Archive, &'static str)> {
    let path = std::env::var_os("NAUT_BASELINE_ZIP")
        .ok_or("Set NAUT_BASELINE_ZIP to the original local or GitHub v0.2.6 source ZIP")?;
    let bytes = fs::read(path)?;
    let digest = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<String>();
    // Only run archived JavaScript from a verified source. The GitHub
    // tag archive wraps the project in a versioned top-level directory.
    let prefix = match digest.as_str() {
        "C8997FDC493A56CCFDCE88DB2776995D5BEF0B9B3C5C1884BDDC1A55AE297D65" => "",
        "63D76604663AFF3AD85D1B5F0E5E86824C0525DFE0E66F3CB08B8BA9A4E84E3C" => "Naut-0.2.6/",
        _ => return Err("Unexpected baseline archive".into()),
    };
    Ok((zip::ZipArchive::new(std::io::Cursor::new(bytes))?, prefix))
}

const SETUP: &str = r#"(()=>{
 const audio=document.createElement('audio')
 Object.defineProperties(audio,{
   readyState:{value:4},currentSrc:{value:'data:audio/wav,'},duration:{value:240},
   paused:{value:false},currentTime:{value:67,writable:true}
 })
 document.body.append(audio)
 document.title='Track 6'
 navigator.mediaSession.metadata=new MediaMetadata({title:'Track 6',artist:'Test artist'})
 const bar=document.createElement('ytmusic-player-bar')
 const queue=document.createElement('ytmusic-player-queue')
 document.body.append(bar,queue)
 for(const cls of ['next-button','previous-button','repeat','shuffle']){
   const b=document.createElement('button')
   b.className=cls
   bar.append(b)
 }
 for(let i=0;i<250;i++){
   const row=document.createElement('ytmusic-player-queue-item')
   const label=document.createElement('span')
   label.className='song-title'
   label.textContent='Track '+i
   row.append(label)
   queue.append(row)
 }
 window.stats={queries:0,scans:0}
 for(const proto of [Document.prototype,Element.prototype])for(const name of ['querySelector','querySelectorAll']){
   const original=proto[name]
   proto[name]=function(selector){
     stats.queries++
     if(name==='querySelectorAll'&&selector.includes('ytmusic-player-queue-item'))stats.scans++
     return original.call(this,selector)
   }
 }
 return true
})()"#;

const LAYOUT: &str = r#"(async()=>{
 document.body.classList.add('open')
 await document.fonts.ready
 await new Promise(resolve=>setTimeout(resolve,250))
 const nodes=document.querySelectorAll('main,.top,.copy,.art,.side,.tools,.queue,.timeline,.volume,.controls,.copy>*,button:not(.song),.song:first-child,.song[aria-current=true],input,time')
 return Array.from(nodes,n=>{
   const r=n.getBoundingClientRect(),s=getComputedStyle(n)
   return [n.className,n.title,n.getAttribute('aria-label'),n.getAttribute('aria-pressed'),r.x,r.y,r.width,r.height,s.color,s.backgroundColor,s.font,s.display,n.childElementCount]
 })
})()"#;

#[test]
#[ignore = "compare the current music player against the previous source archive"]
fn compare_player_workload_and_layout() -> Result<()> {
    let (mut archive, prefix) = baseline()?;
    let mut read = |name: &str| -> Result<String> {
        let mut text = String::new();
        archive
            .by_name(&format!("{prefix}{name}"))?
            .read_to_string(&mut text)?;
        Ok(text)
    };
    // Use the same explicit colours in both players. Archived builds only
    // understand custom colour pairs and use purple for the active song.
    let prefs = Settings {
        theme: "Custom".into(),
        base_colour: "#000000".into(),
        accent_colour: "#9257ff".into(),
        motion: false,
        ..Default::default()
    };
    let old = player_script(
        &prefs,
        false,
        &read("src/player.js")?,
        &read("src/music.js")?,
        &read("src/player.css")?,
        &read("src/palette.js")?,
    );
    let events = EventLoopBuilder::<Msg>::with_user_event()
        .with_any_thread(true)
        .build();
    let temp = tempfile::tempdir()?;
    let parent = WindowBuilder::new().with_visible(false).build(&events)?;
    let mut ctx = WebContext::new(Some(temp.path().join("Test")));
    let ui = WebViewBuilder::new_with_web_context(&mut ctx).build_as_child(&parent)?;
    let mut reference = None;
    let mut query_counts = vec![];
    for (kind, code) in [("previous", old), ("current", expression(&prefs, false))] {
        let page = WebViewBuilder::new()
            .with_environment(ui.environment())
            .with_profile_name("Sites")
            .build_as_child(&parent)?;
        let gate = Gate::default();
        let popups = crate::popups::Popups::default();
        popups.observe(&page, 7, events.create_proxy(), gate.clone())?;
        let float = WindowBuilder::new()
            .with_visible(false)
            .with_inner_size(LogicalSize::new(560., 184.))
            .build(&events)?;
        let popup = surface(&float, &page, |_| {})?;
        let scale = float.scale_factor();
        let bounds =
            |w: f64, h: f64| rect(0, 0, (w * scale).round() as u32, (h * scale).round() as u32);
        popup.set_bounds(bounds(560., 184.))?;
        assert_eq!(run(&page, SETUP)?, true);
        gate.0.replace(Some((7, popup.webview())));
        assert_eq!(run(&page, &code)?, "music");
        let full = run(&popup, LAYOUT)?;
        assert_eq!(
            run(&popup, "document.querySelectorAll('.song').length")?,
            250
        );
        let counts = run(
            &page,
            "(async()=>{stats.queries=stats.scans=0;const start=performance.now();await new Promise(r=>setTimeout(r,6200));return {...stats,ms:Math.round(performance.now()-start)}})()",
        )?;
        eprintln!("{kind} 250 rows {counts}");
        query_counts.push(counts["queries"].as_u64().ok_or("no counts")?);
        run(&popup, "document.querySelector('.shrink').click()")?;
        popup.set_bounds(bounds(368., 92.))?;
        let compact = run(&popup, LAYOUT)?;
        eprintln!(
            "{kind} measured {} full controls and {} compact controls",
            full.as_array().unwrap().len(),
            compact.as_array().unwrap().len()
        );
        if let Some((a, b)) = reference {
            assert_eq!(a, full);
            assert_eq!(b, compact);
            reference = None;
        } else {
            reference = Some((full, compact))
        }
        run(&page, "window[Symbol.for('naut.endPlayer')]?.()")?;
    }
    assert!(query_counts[1] < query_counts[0]);
    Ok(())
}
