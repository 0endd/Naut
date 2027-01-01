//! A drag crosses the WebView bridge only when the pointer enters a different
//! target or edge. Resolve the same input on release, even for a quick flick
//! that ends before the last preview is delivered.
use super::{Folder, Result};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
enum Target {
    Folder { path: Folder },
    Link { folder: Folder, url: String },
    Container { path: Folder },
}

#[derive(Deserialize)]
struct Drag {
    source: Target,
    target: Target,
    edge: i8,
    bar: bool,
    #[serde(default)]
    returning: bool,
}

#[derive(Default, Deserialize, Debug)]
#[serde(default, rename_all = "camelCase")]
pub struct Plan {
    pub source: Option<Folder>,
    pub url: String,
    pub from: Folder,
    pub dest: Folder,
    pub target_folder: Option<Folder>,
    pub target_url: Option<String>,
    pub bar: bool,
    pub after: bool,
    pub group: bool,
    out: bool,
    edge: bool,
    returning: bool,
}

impl Drag {
    fn resolve(self) -> Option<Plan> {
        let mut p = Plan::default();
        match self.source {
            Target::Link { url, folder } => {
                p.url = url;
                p.from = folder;
            }
            Target::Folder { path } if !path.is_empty() => p.source = Some(path),
            _ => return None,
        }
        match self.target {
            Target::Folder { mut path } => {
                if path.is_empty() || p.source.as_ref().is_some_and(|s| path.starts_with(s)) {
                    return None;
                }
                let parent = p
                    .source
                    .as_ref()
                    .map(|s| &s[..s.len() - 1])
                    .unwrap_or(&p.from);
                p.edge = self.edge != 0 && p.source.is_some();
                // Returning to a spring-closed source is navigation only.
                // Keep the existing one-level-out gesture for a direct drag.
                p.returning = !p.edge && parent == path && self.returning;
                p.out = !p.edge && parent == path && !p.returning;
                if p.out || p.edge {
                    p.bar = self.bar;
                    if p.source.is_some() {
                        p.after = p.out || self.edge > 0;
                        p.target_folder = Some(path.clone());
                    }
                    path.pop();
                }
                p.dest = path;
            }
            Target::Link { url, folder } => {
                if p.source.is_none() {
                    if p.url == url && p.from == folder {
                        return None;
                    }
                    p.group = self.edge == 0;
                    p.edge = !p.group;
                    p.after = self.edge > 0;
                    p.target_url = Some(url);
                    p.target_folder = Some(folder.clone());
                } else {
                    // Folders always precede links, including on an imported bar.
                    p.bar = self.bar;
                }
                p.dest = folder;
            }
            Target::Container { path } => {
                p.returning = self.returning && p.source.as_ref()
                    .map(|s| &s[..s.len()-1]).unwrap_or(&p.from) == path;
                p.dest = path;
                p.bar = self.bar;
            }
        }
        if p.source.as_ref().is_some_and(|s| p.dest.starts_with(s)) {
            return None;
        }
        Some(p)
    }
}

pub fn resolve(input: &str) -> Result<Option<Plan>> {
    Ok(serde_json::from_str::<Drag>(input)?.resolve().filter(|p| !p.returning))
}

// Return only geometry hints. Never round-trip a plan supplied by the UI.
#[derive(Serialize)]
struct Preview {
    dest: Folder,
    anchor: Option<Folder>,
    after: bool,
    out: bool,
    edge: bool,
    group: bool,
    bar: bool,
    returning: bool,
}
pub fn reply(input: &str) -> Result<String> {
    let (ticket, drag): (u64, Drag) = serde_json::from_str(input)?;
    let hint = drag.resolve().map(|p| Preview {
        dest: p.dest,
        anchor: p.target_folder,
        after: p.after,
        out: p.out,
        edge: p.edge,
        group: p.group,
        bar: p.bar,
        returning: p.returning,
    });
    Ok(format!(
        "bmPreview({ticket},{})",
        serde_json::to_string(&hint)?
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn folder(path: &[&str]) -> serde_json::Value {
        json!({"kind":"folder","path":path})
    }
    fn plan(source: serde_json::Value, target: serde_json::Value, edge: i8) -> Option<Plan> {
        resolve(&json!({"source":source,"target":target,"edge":edge,"bar":true}).to_string())
            .unwrap()
    }
    #[test]
    fn edge_centre_and_parent_are_distinct() {
        let child = folder(&["toolbar", "A", "Kid"]);
        let other = folder(&["toolbar", "B"]);
        let p = plan(child.clone(), other.clone(), 0).unwrap();
        assert_eq!(p.dest, ["toolbar", "B"]);
        assert!(!p.bar && !p.edge);
        let p = plan(child.clone(), other, -1).unwrap();
        assert_eq!(p.dest, ["toolbar"]);
        assert!(p.bar && p.edge && !p.after);
        let p = plan(child.clone(), folder(&["toolbar", "A"]), 0).unwrap();
        assert!(p.bar && p.out && p.after);
        assert_eq!(p.dest, ["toolbar"]);
        assert_eq!(p.target_folder.unwrap(), ["toolbar", "A"]);
        assert!(plan(child.clone(), child.clone(), 1).is_none());
        assert!(plan(child, folder(&["toolbar", "A", "Kid", "Leaf"]), 0).is_none());
    }
    #[test]
    fn returning_to_source_previews_without_moving_or_reordering() {
        let link = json!({"kind":"link","url":"https://example.org","folder":["Work","A"]});
        for source in [link, folder(&["Work", "A", "Kid"])] {
            for target in [folder(&["Work","A"]), json!({"kind":"container","path":["Work","A"]})] {
                let drag = json!({"source":source,"target":target,"returning":true,"edge":0,"bar":false});
                let plan = serde_json::from_value::<Drag>(drag.clone()).unwrap().resolve().unwrap();
                assert!(plan.returning && !plan.out);
                assert_eq!(plan.dest, ["Work", "A"]);
                assert!(resolve(&drag.to_string()).unwrap().is_none());
            }
            let drag = json!({"source":source,"target":folder(&["Work","B"]),"returning":true,"edge":0,"bar":false});
            assert_eq!(resolve(&drag.to_string()).unwrap().unwrap().dest, ["Work", "B"]);
        }
    }
    #[test]
    fn links_group_only_in_the_middle() {
        let link = json!({"kind":"link","url":"https://first.example/","folder":["Work"]});
        let target = json!({"kind":"link","url":"https://second.example/","folder":["Other"]});
        assert!(plan(link.clone(), link.clone(), 0).is_none());
        assert!(plan(link.clone(), target.clone(), 0).unwrap().group);
        let p = plan(link.clone(), target, 1).unwrap();
        assert!(!p.group && p.after && p.edge);
        let p = plan(link, folder(&["Work"]), 0).unwrap();
        assert!(p.out && p.dest.is_empty() && p.target_folder.is_none());
    }
}
