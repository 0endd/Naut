//! Data processing for one audio pop-out. No access to files, browser commands
//! or network requests. The page retains its DOM handles and playback element.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Default)]
pub struct Music {
    queue: Vec<(String, u32, bool)>,
    playing: String,
}
#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Request {
    Queue {
        title: String,
        rows: Vec<(String, u32, bool)>,
        #[serde(default)]
        reset: bool,
    },
    Track {
        title: String,
    },
    Artwork {
        sizes: Vec<u32>,
    },
    Lyrics {
        duration: Option<f64>,
        primary: Option<Lyrics>,
        results: Vec<Lyrics>,
    },
}
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Lyrics {
    duration: Option<f64>,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
}
#[derive(Debug, Serialize, PartialEq)]
struct Line<'a> {
    at: f64,
    line: &'a str,
}

fn timestamp(token: &str) -> Option<f64> {
    let (minutes, seconds) = token.split_once(':')?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    let valid = seconds
        .split_once('.')
        .map_or_else(|| digits(seconds), |(a, b)| digits(a) && digits(b));
    if !digits(minutes) || !valid {
        return None;
    }
    let at = minutes.parse::<f64>().ok()? * 60. + seconds.parse::<f64>().ok()?;
    at.is_finite().then_some(at)
}

// Parse repeated timestamps and preserve the original order of equal times.
// Cap expanded data as a single line can have many timestamps.
fn timed(source: &str) -> Value {
    let mut lines = Vec::<(f64, usize)>::new();
    let mut words = Vec::new();
    let mut remaining = 1_048_576usize;
    for row in source.lines() {
        let mut text = String::new();
        let mut stamps = Vec::new();
        let mut tail = row;
        while let Some((before, after)) = tail.split_once('[') {
            text.push_str(before);
            let stamp = &after[..after.floor_char_boundary(40.min(after.len()))];
            if let Some((token, _)) = stamp.split_once(']')
                && let Some(at) = timestamp(token)
            {
                stamps.push(at);
                tail = &after[token.len() + 1..];
            } else {
                text.push('[');
                tail = after;
            }
        }
        if stamps.is_empty() {
            continue;
        }
        text.push_str(tail);
        let line = text.trim();
        if line.is_empty() {
            continue;
        }
        let n = stamps
            .len()
            .min(8192 - lines.len())
            .min(remaining / line.len());
        if n == 0 {
            break;
        }
        remaining -= line.len() * n;
        lines.extend(stamps.into_iter().take(n).map(|at| (at, words.len())));
        words.push(line.to_owned());
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    json!(
        lines
            .into_iter()
            .map(|(at, i)| Line {
                at,
                line: &words[i]
            })
            .collect::<Vec<_>>()
    )
}

fn select_lyrics(duration: Option<f64>, primary: Option<Lyrics>, results: Vec<Lyrics>) -> Value {
    let fits = |song: &Lyrics| match (duration, song.duration) {
        (Some(want), Some(got)) if want > 0. && got > 0. => (got - want).abs() <= 10.,
        _ => true,
    };
    let synced = |song: &Lyrics| song.synced_lyrics.as_deref().is_some_and(|s| !s.is_empty());
    let exact = primary.as_ref().filter(|s| fits(s));
    let best = exact
        .filter(|s| synced(s))
        .or_else(|| results.iter().find(|s| fits(s) && synced(s)))
        .or(exact)
        .or_else(|| {
            results
                .iter()
                .find(|s| fits(s) && s.plain_lyrics.as_deref().is_some_and(|p| !p.is_empty()))
        });
    let Some(best) = best else { return Value::Null };
    json!({"timed":timed(best.synced_lyrics.as_deref().unwrap_or_default()),
         "plain":best.plain_lyrics.as_deref().unwrap_or_default()})
}

impl Music {
    fn run(&mut self, req: Request) -> Value {
        match req {
            Request::Track { title } => {
                // A different song in an unchanged queue needs only a title.
                // Rows selected by the site remain selected independently.
                let mut edits = Vec::new();
                for (i, (name, _, selected)) in self.queue.iter().enumerate() {
                    if !selected && (name == &title) != (name == &self.playing) {
                        edits.push((i, false, name == &title));
                    }
                }
                self.playing = title;
                json!(edits)
            }
            Request::Queue { title, rows, reset } => {
                if rows.len() > 20000 {
                    return Value::Null;
                }
                if reset {
                    self.queue.clear()
                }
                // A queue entry only retains an opaque cover ID. Image URLs
                // and DOM nodes never have to cross the process boundary.
                let mut edits = Vec::new();
                for (index, (name, image, selected)) in rows.iter().enumerate() {
                    let active = *selected || name == &title;
                    match self.queue.get(index) {
                        Some((old, cover, was)) if name == old && image == cover => {
                            if active != (*was || old == &self.playing) {
                                edits.push((index, false, active))
                            }
                        }
                        _ => edits.push((index, true, active)),
                    }
                }
                self.queue = rows;
                self.playing = title;
                json!(edits)
            }
            Request::Artwork { sizes } => {
                if sizes.len() > 1024 {
                    return Value::Null;
                }
                // Smallest sufficiently sharp artwork, then descending sizes.
                let mut ids: Vec<_> = (0..sizes.len()).collect();
                ids.sort_by_key(|&i| {
                    if sizes[i] >= 400 {
                        (false, sizes[i])
                    } else {
                        (true, 400 - sizes[i])
                    }
                });
                json!(ids)
            }
            Request::Lyrics {
                duration,
                primary,
                results,
            } => select_lyrics(duration, primary, results),
        }
    }

    pub fn receive(&mut self, msg: &str) -> Option<String> {
        let data = msg.strip_prefix("music-data:")?;
        if data.len() > 4 * 1024 * 1024 {
            return None;
        }
        let (id, body) = data.split_once(':')?;
        let id = id.parse::<u32>().ok()?;
        let value = serde_json::from_str::<Request>(body)
            .map(|req| self.run(req))
            .unwrap_or(Value::Null);
        Some(json!({"nautMusic":id,"value":value}).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_and_fractional_timestamps_are_stable() {
        assert_eq!(
            timed(
                "[ar:author]\n[1:03.7][00:03] lyric [echo]\r\n[00:03]two\n[01:05.20]  \n[invalid]"
            ),
            json!([{"at":3.0,"line":"lyric [echo]"},{"at":3.0,"line":"two"},{"at":63.7,"line":"lyric [echo]"}])
        );
        assert!(timestamp("1:3.5.7").is_none());
    }
    #[test]
    fn duration_filters_results_and_prefers_synced() {
        let song = |duration, s: &str| Lyrics {
            duration: Some(duration),
            synced_lyrics: Some(format!("[00:00]{s}")),
            ..Default::default()
        };
        let r = select_lyrics(
            Some(100.),
            Some(song(120., "miss")),
            vec![song(150., "wrong"), song(105., "right")],
        );
        assert_eq!(r["timed"][0]["line"], "right");
        assert!(
            timed(&format!("{}long", "[0:0]".repeat(10000)))
                .as_array()
                .unwrap()
                .len()
                <= 8192
        );
    }
    #[test]
    fn queue_updates_keep_unchanged_rows_and_targets() {
        let mut player = Music::default();
        let q = |name: &str, id| Request::Queue {
            reset: false,
            title: name.into(),
            rows: vec![("a".into(), 1, false), ("b".into(), id, false)],
        };
        assert_eq!(
            player.run(q("a", 2)),
            json!([[0, true, true], [1, true, false]])
        );
        assert_eq!(player.run(q("a", 2)), json!([]));
        assert_eq!(
            player.run(q("b", 2)),
            json!([[0, false, false], [1, false, true]])
        );
        assert_eq!(player.run(q("b", 3)), json!([[1, true, true]]));
        assert_eq!(
            player.run(Request::Track { title: "a".into() }),
            json!([[0, false, true], [1, false, false]])
        );
        assert_eq!(player.run(q("a", 3)), json!([]));
        assert_eq!(player.run(Request::Track { title: "a".into() }), json!([]));
        assert_eq!(
            player.run(Request::Artwork {
                sizes: vec![24, 800, 256, 400, 512, 0]
            }),
            json!([3, 4, 1, 2, 0, 5])
        );
        assert!(player.receive("close").is_none());
    }
}
