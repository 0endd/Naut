//! Remember playback positions for long-form videos across restarts. Never persist private tabs.
use crate::{Result, privacy};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use url::Url;

const FILE: &str = "video-progress.json";
const MAX_ENTRIES: usize = 300;
const MAX_AGE_SECS: u64 = 30 * 24 * 60 * 60;
const MIN_DURATION: f64 = 60.0;
const MIN_SAVE_TIME: f64 = 8.0;
const END_MARGIN: f64 = 15.0;
const END_RATIO: f64 = 0.96;
const REWIND_SECS: f64 = 2.0;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub time: f64,
    pub duration: f64,
    pub updated: u64,
}

#[derive(Deserialize)]
struct SnapshotPayload {
    t: f64,
    d: f64,
    #[serde(default)]
    ended: bool,
    url: String,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

const MUSIC_HOSTS: [&str; 4] = [
    "music.youtube.com",
    "open.spotify.com",
    "soundcloud.com",
    "www.soundcloud.com",
];

fn is_music_host(host: &str) -> bool {
    MUSIC_HOSTS.contains(&host)
}

// Cache at most four immutable scripts, shared by all tabs. Privacy follows
// the lifetime of a WebView. The host and the video URL can change inside it.
pub fn site_script(private: bool, previews: bool) -> &'static str {
    use std::sync::OnceLock;
    static SCRIPTS: [OnceLock<String>; 4] = [const { OnceLock::new() }; 4];
    let index = usize::from(private) * 2 + usize::from(previews);
    SCRIPTS[index].get_or_init(|| {
        let hosts = serde_json::to_string(&MUSIC_HOSTS).expect("serializable music hosts");
        let progress = if private {
            "null"
        } else {
            include_str!("video_progress.js")
        };
        let preview = if previews {
            include_str!("previews.js")
        } else {
            ""
        };
        [
            include_str!("idle_tab.js"),
            "\n",
            include_str!("video_activity.js"),
            "(\n",
            progress,
            "\n,",
            &hosts,
            ");\n",
            "if(window===window.top){(()=>{",
            crate::player::AUTO_VIDEO_FINDER,
            r#"
             const read=window[Symbol.for('naut.vpRead')]
             Object.defineProperty(window,Symbol.for('naut.switchMedia'),{value:save=>{
               let pip=false,snapshot=null
               try{pip=!!findAutoVideo()}catch{}
               if(save)try{snapshot=read?.()??null}catch{}
               return snapshot?[pip,snapshot]:pip
             }})
            })()}
            "#,
            include_str!("store_page.js"),
            "\n",
            preview,
        ]
        .concat()
    })
}

fn youtube_feed_or_short(host: &str, path: &str) -> bool {
    matches!(host, "youtube.com" | "www.youtube.com" | "m.youtube.com")
        && (path == "/" || matches!(path.split('/').nth(1), Some("feed" | "results" | "shorts")))
}

// Don't wake a renderer for a snapshot the progress store will discard.
pub fn supports_url(raw: &str) -> bool {
    privacy::web_url(raw).is_some_and(|url| {
        let host = url.host_str().unwrap_or_default();
        !is_music_host(host) && !youtube_feed_or_short(host, url.path())
    })
}

fn is_timestamp_param(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "t" | "time_continue" | "start" | "seek" | "timestamp"
    )
}

pub fn has_explicit_timestamp(raw: &str) -> bool {
    let Some(url) = privacy::web_url(raw) else {
        return false;
    };
    if url.query_pairs().any(|(k, v)| {
        is_timestamp_param(&k)
            && !v.is_empty()
            && v != "0"
            && v != "0s"
    }) {
        return true;
    }
    url.fragment().is_some_and(|f| {
        let lower = f.to_ascii_lowercase();
        (lower.starts_with("t=") && lower.len() > 2 && &lower[2..] != "0" && &lower[2..] != "0s")
            || lower.contains("&t=")
    })
}

pub fn normalize_key(raw: &str) -> Option<String> {
    let cleaned = privacy::strip_tracking(raw);
    let mut url = privacy::web_url(&cleaned)?;
    let host = url.host_str()?.to_ascii_lowercase();
    if is_music_host(&host) {
        return None;
    }

    // Canonicalize YouTube watch & youtu.be URLs to a single stable video key.
    if host == "youtu.be" {
        let id = url.path().trim_start_matches('/').split('/').next()?;
        if id.is_empty() {
            return None;
        }
        return Some(format!("https://www.youtube.com/watch?v={id}"));
    }
    if matches!(host.as_str(), "youtube.com" | "www.youtube.com" | "m.youtube.com") {
        let path = url.path();
        if youtube_feed_or_short(&host, path) {
            return None;
        }
        if path == "/watch" {
            let id = url
                .query_pairs()
                .find(|(k, _)| k == "v")
                .map(|(_, v)| v.into_owned())
                .filter(|v| !v.is_empty())?;
            return Some(format!("https://www.youtube.com/watch?v={id}"));
        }
    }

    // Keep hash-based SPA routes (e.g. #/watch/123) while stripping plain anchors & #t=... timestamps.
    let keep_fragment = url
        .fragment()
        .map(str::to_owned)
        .filter(|f| {
            let lower = f.to_ascii_lowercase();
            !f.is_empty()
                && !lower.starts_with("t=")
                && (f.contains('/') || (f.contains('=') && !lower.contains("t=")))
        });
    url.set_fragment(keep_fragment.as_deref());

    let mut params: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| !is_timestamp_param(k))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    params.sort();
    if params.is_empty() {
        url.set_query(None);
    } else {
        let mut pairs = url.query_pairs_mut();
        pairs.clear();
        for (k, v) in params {
            pairs.append_pair(&k, &v);
        }
    }

    let path = url.path().to_owned();
    if path.len() > 1 && path.ends_with('/') {
        let trimmed = path.trim_end_matches('/').to_owned();
        url.set_path(&trimmed);
    }

    let key: String = url.into();
    (key.len() <= 2048).then_some(key)
}

type Progress = (String, f64, f64, bool);
pub fn switch_result(raw: &str, save: bool) -> (bool, Option<Progress>) {
    if raw == "true" { return (true,None); }
    if !save || !raw.starts_with('[') { return (false,None); }
    let Ok((pip, snapshot)) = serde_json::from_str::<(bool,SnapshotPayload)>(raw) else {
        return (false,None);
    };
    (pip, checked_snapshot(snapshot))
}
pub fn parse_snapshot(raw: &str) -> Option<Progress> {
    checked_snapshot(serde_json::from_str(raw).ok()?)
}
fn checked_snapshot(payload: SnapshotPayload) -> Option<Progress> {
    if !payload.t.is_finite() || !payload.d.is_finite() || !privacy::is_web(&payload.url) {
        return None;
    }
    Some((payload.url, payload.t, payload.d, payload.ended))
}

#[derive(Default)]
pub struct Store {
    path: Option<PathBuf>,
    entries: BTreeMap<String, Entry>,
    pub deadline: Option<Instant>,
}

impl Store {
    pub fn load(data: &Path, isolated: bool) -> Self {
        if isolated {
            return Self::default();
        }
        let path = data.join(FILE);
        let cutoff = now_secs().saturating_sub(MAX_AGE_SECS);
        let mut entries: BTreeMap<String, Entry> = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        entries.retain(|k, e| {
            k.len() <= 2048
                && Url::parse(k).is_ok()
                && e.time.is_finite()
                && e.duration.is_finite()
                && e.duration >= MIN_DURATION
                && e.time >= MIN_SAVE_TIME
                && e.time < e.duration
                && e.updated >= cutoff
        });
        Self {
            path: Some(path),
            entries,
            deadline: None,
        }
    }

    pub fn lookup(&self, url: &str) -> Option<f64> {
        if self.entries.is_empty() || has_explicit_timestamp(url) {
            return None;
        }
        let key = normalize_key(url)?;
        let entry = self.entries.get(&key)?;
        if entry.time < MIN_SAVE_TIME
            || entry.duration < MIN_DURATION
            || entry.time >= entry.duration - END_MARGIN
            || entry.time / entry.duration >= END_RATIO
        {
            return None;
        }
        Some((entry.time - REWIND_SECS).max(0.0))
    }

    pub fn record(&mut self, url: &str, time: f64, duration: f64, ended: bool) {
        if self.path.is_none() {
            return;
        }
        if !time.is_finite() || !duration.is_finite() || duration < MIN_DURATION || time < 0.0 {
            return;
        }
        let Some(key) = normalize_key(url) else {
            return;
        };
        let clamped = time.min(duration);
        let finished =
            ended || clamped >= duration - END_MARGIN || (clamped / duration) >= END_RATIO;
        if finished {
            if self.entries.remove(&key).is_some() {
                self.schedule();
            }
            return;
        }
        // Ignore the first few seconds so reopening a video before seeking never clobbers saved progress.
        if clamped < MIN_SAVE_TIME {
            return;
        }
        let rounded_t = clamped.round();
        let rounded_d = duration.round();
        let changed = match self.entries.get(&key) {
            Some(existing) => {
                (existing.time - rounded_t).abs() >= 2.0
                    || (existing.duration - rounded_d).abs() >= 2.0
            }
            None => true,
        };
        if !changed {
            return;
        }
        self.entries.insert(
            key,
            Entry {
                time: rounded_t,
                duration: rounded_d,
                updated: now_secs(),
            },
        );
        self.evict_excess();
        self.schedule();
    }

    fn schedule(&mut self) {
        if self.path.is_some() && self.deadline.is_none() {
            self.deadline = Some(Instant::now() + Duration::from_secs(2));
        }
    }

    fn evict_excess(&mut self) {
        while self.entries.len() > MAX_ENTRIES {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.updated)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            self.entries.remove(&oldest);
        }
    }

    pub fn flush(&mut self) -> Result<()> {
        if self.deadline.take().is_none() {
            return Ok(());
        }
        let Some(path) = &self.path else {
            return Ok(());
        };
        crate::save_json(path, &self.entries, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_video_urls_and_skips_music_and_shorts() {
        for url in [
            "https://music.youtube.com/watch?v=abc",
            "https://open.spotify.com/track/123",
            "https://www.soundcloud.com/song",
            "https://www.youtube.com/shorts/abc",
            "https://www.youtube.com/?feature=home",
            "https://youtube.com/feed/subscriptions",
            "https://m.youtube.com/results?search_query=music",
            "about:blank",
        ] {
            assert!(!supports_url(url));
            assert!(normalize_key(url).is_none());
        }
        assert!(supports_url("https://www.youtube.com/watch?v=abc"));
        assert!(supports_url("https://www.youtube.com/live/example"));
        assert!(supports_url("https://example.org/feed"));
        assert_eq!(
            normalize_key("https://www.youtube.com/watch?v=abc123XYZ&list=PL1&index=2&t=120s&si=track").as_deref(),
            Some("https://www.youtube.com/watch?v=abc123XYZ")
        );
        assert_eq!(
            normalize_key("https://youtu.be/abc123XYZ?t=45&si=zzz").as_deref(),
            Some("https://www.youtube.com/watch?v=abc123XYZ")
        );
        assert_eq!(
            normalize_key("https://m.youtube.com/watch?v=abc123XYZ&pp=ygU").as_deref(),
            Some("https://www.youtube.com/watch?v=abc123XYZ")
        );
        assert!(normalize_key("https://www.youtube.com/shorts/abc123").is_none());
        assert!(normalize_key("https://music.youtube.com/watch?v=abc123").is_none());
        assert!(normalize_key("https://open.spotify.com/track/123").is_none());
        assert_eq!(
            normalize_key("https://www.movieboxpro.app/movie/12345/?utm_source=x&ep=2&a=1#player").as_deref(),
            Some("https://www.movieboxpro.app/movie/12345?a=1&ep=2")
        );
        assert_eq!(
            normalize_key("https://stream.example.org/#/watch/movie-99").as_deref(),
            Some("https://stream.example.org/#/watch/movie-99")
        );
    }

    #[test]
    fn detects_explicit_timestamps() {
        assert!(has_explicit_timestamp("https://www.youtube.com/watch?v=abc&t=90s"));
        assert!(has_explicit_timestamp("https://example.org/video#t=120"));
        assert!(!has_explicit_timestamp("https://www.youtube.com/watch?v=abc"));
        assert!(!has_explicit_timestamp("https://www.youtube.com/watch?v=abc&t=0"));
        assert!(!has_explicit_timestamp("https://example.org/video#comments"));
    }

    #[test]
    fn saves_resumes_clears_finished_and_never_clobbers_on_reload() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut store = Store::load(dir.path(), false);
        let url = "https://www.movieboxpro.app/movie/42?ep=3";

        // Short clip (<60s) is ignored
        store.record(url, 20.0, 45.0, false);
        assert!(store.lookup(url).is_none());

        // Valid long-form video saved and rewound by 2s on lookup
        store.record(url, 600.0, 3600.0, false);
        assert_eq!(store.lookup(url), Some(598.0));

        // Explicit timestamp URL bypasses auto-resume
        assert!(store.lookup("https://www.movieboxpro.app/movie/42?ep=3&t=120").is_none());

        // Reloading at t=0..7s does NOT clobber existing saved progress
        store.record(url, 2.0, 3600.0, false);
        assert_eq!(store.lookup(url), Some(598.0));

        // Flush and reload from disk
        store.flush()?;
        let mut reloaded = Store::load(dir.path(), false);
        assert_eq!(reloaded.lookup(url), Some(598.0));

        // Reaching near end removes the entry so rewatching starts from 0:00
        reloaded.record(url, 3590.0, 3600.0, false);
        assert!(reloaded.lookup(url).is_none());
        reloaded.flush()?;

        let after_finish = Store::load(dir.path(), false);
        assert!(after_finish.lookup(url).is_none());
        Ok(())
    }

    #[test]
    fn isolated_store_never_writes_to_disk() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut store = Store::load(dir.path(), true);
        store.record("https://www.youtube.com/watch?v=abc", 120.0, 600.0, false);
        assert!(store.deadline.is_none());
        store.flush()?;
        assert_eq!(dir.path().read_dir()?.count(), 0);
        Ok(())
    }

    #[test]
    fn parses_snapshot_json() {
        let raw = r#"{"t":142.5,"d":1800,"ended":false,"url":"https://www.youtube.com/watch?v=abc"}"#;
        let parsed = parse_snapshot(raw).unwrap();
        assert_eq!(parsed.0, "https://www.youtube.com/watch?v=abc");
        assert_eq!(parsed.1, 142.5);
        assert_eq!(parsed.2, 1800.0);
        assert!(!parsed.3);
        assert!(parse_snapshot("null").is_none());
    }
}
