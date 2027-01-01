//! Search the static labels of the controls view. Only row numbers go back
//! to WebView2, where the original UI elements handle navigation and focus.
use crate::Result;

const ALIASES: &[(&str, &str)] = &[
    ("memory", "ram performance"),
    ("pop out", "pip picture in picture floating video"),
    ("minimised", "minimized minimize minimise"),
    ("idm", "internet download manager"),
    ("extraction", "unzip unpack rar zip"),
    ("site shortcuts", "new tab links tiles"),
    ("startup", "launch start"),
    ("session recovery", "restore crash reopen tabs"),
    ("incognito", "private"),
    ("stream", "capture obs discord clipping"),
    ("background", "wallpaper"),
    ("extension", "addon plugin"),
    ("search engine", "duckduckgo google bing brave"),
    ("ublock", "adblock ads"),
    ("volume", "audio sound"),
    ("toolbar", "custom buttons json"),
    ("tor network", "onion arti anonymous circuit"),
    ("kill switch", "lockdown block leak"),
];

fn normalize(s: &str) -> String {
    s.to_lowercase()
        .replace("colour", "color")
        .replace(['-', '‑'], " ")
}

struct Row {
    name: String,
    keywords: String,
    detail: String,
}

#[derive(Default)]
pub struct Index {
    rows: Vec<Row>,
}

impl Index {
    pub fn load(&mut self, raw: &str) -> Result<()> {
        let rows: Vec<[String; 3]> = serde_json::from_str(raw)?;
        self.rows = rows
            .into_iter()
            .map(|[category, title, detail]| {
                let name = normalize(&title);
                let keywords = ALIASES
                    .iter()
                    .filter_map(|(needle, aliases)| name.contains(needle).then_some(*aliases))
                    .collect::<Vec<_>>()
                    .join(" ");
                Row {
                    name,
                    keywords,
                    detail: normalize(&format!("{category} {detail}")),
                }
            })
            .collect();
        Ok(())
    }

    fn matches(&self, raw: &str) -> Vec<usize> {
        let query = normalize(raw.trim());
        if query.is_empty() {
            return Vec::new();
        }
        let terms: Vec<_> = query.split_whitespace().collect();
        // Stable order within each rank, without a comparison sort.
        let mut ranks: [Vec<usize>; 5] = Default::default();
        'row: for (i, row) in self.rows.iter().enumerate() {
            let mut detail = false;
            for &term in &terms {
                if row.name.contains(term) || row.keywords.contains(term) {
                    continue;
                }
                if !row.detail.contains(term) {
                    continue 'row;
                }
                detail = true;
            }
            let rank = if row.name == query {
                0
            } else if row.name.starts_with(&query) {
                1
            } else if row.name.contains(&query) {
                2
            } else if !detail {
                3
            } else {
                4
            };
            ranks[rank].push(i);
        }
        ranks.into_iter().flatten().collect()
    }

    pub fn reply(&self, raw: &str) -> Result<String> {
        let (id, query): (u64, String) = serde_json::from_str(raw)?;
        let indices = serde_json::to_string(&self.matches(&query))?;
        Ok(format!("window.settingMatches?.({id},{indices})"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_settings_across_spelling_and_spacing() -> Result<()> {
        let mut index = Index::default();
        index.load(r#"[["Playback","Pop-out player",""],["Downloads","IDM Integration Module",""],["Appearance","Custom colours",""]]"#)?;
        assert_eq!(index.matches("pop out"), [0]);
        assert_eq!(index.matches("picture-in-picture"), [0]);
        assert_eq!(index.matches("Internet Download Manager"), [1]);
        assert_eq!(index.matches("custom colors"), [2]);
        Ok(())
    }
    #[test]
    fn preserves_aliases_ranking_and_order() -> Result<()> {
        let mut index = Index::default();
        index.load(
            r#"[["Speed","Other","Memory"],["Speed","More memory",""],
            ["Speed","Memory saver",""],["Speed","Memory",""],
            ["Speed","Memory limit",""],["Appearance","Custom colours",""]]"#,
        )?;
        assert_eq!(index.matches("memory"), [3, 2, 4, 1, 0]);
        assert_eq!(index.matches("  RAM   saver "), [2]);
        assert_eq!(index.matches("COLOR"), [5]);
        assert_eq!(index.matches("speed memory"), [0, 1, 2, 3, 4]);
        assert_eq!(
            index.reply(r#"[9,"ram limit"]"#)?,
            "window.settingMatches?.(9,[4])"
        );
        index.load("[]")?;
        assert!(index.matches("memory").is_empty());
        Ok(())
    }
}
