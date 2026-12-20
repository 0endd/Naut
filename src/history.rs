//! Window-local visits never enter the persisted bookmark/import library.
use crate::{Bookmark, Tab, privacy};
use serde::Serialize;
use std::{
    collections::VecDeque,
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_VISITS: usize = 1000;
const PAGE_SIZE: usize = 40;

struct Visit {
    tab: u64,
    title: String,
    url: String,
    time: u64,
}

#[derive(Default)]
pub struct Recent {
    visits: VecDeque<Visit>,
    pub revision: u64,
}

#[derive(Serialize)]
pub struct Row<'a> {
    url: &'a str,
    title: &'a str,
    time: Option<u64>,
}

impl Recent {
    pub fn suggestions(
        &self,
        query: &str,
        marks: &[Bookmark],
    ) -> Vec<(String, String, &'static str)> {
        let q = query.trim().to_lowercase();
        let mut rows = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (title, url, kind) in self
            .visits
            .iter()
            .map(|v| (&v.title, &v.url, "history"))
            .chain(
                marks
                    .iter()
                    .filter(|_| !q.is_empty())
                    .map(|m| (&m.title, &m.url, "bookmark")),
            )
        {
            let Some(page) = privacy::web_url(url) else {
                continue;
            };
            let search = match page.host_str().unwrap_or("").trim_start_matches("www.") {
                "duckduckgo.com" | "google.com" | "bing.com" | "search.brave.com"
                | "startpage.com" | "en.wikipedia.org" => page
                    .query_pairs()
                    .find(|(key, _)| matches!(key.as_ref(), "q" | "query" | "search"))
                    .map(|(_, v)| v.into_owned()),
                _ => None,
            };
            let (name, kind) = if let Some(term) = search {
                (term, "search")
            } else if q.is_empty() {
                continue;
            } else if title.is_empty() {
                (url.clone(), kind)
            } else {
                (title.clone(), kind)
            };
            if (name.to_lowercase().contains(&q) || url.to_lowercase().contains(&q))
                && seen.insert(if kind == "search" {
                    name.to_lowercase()
                } else {
                    url.clone()
                })
            {
                rows.push((name, url.clone(), kind));
                if rows.len() == 7 {
                    break;
                }
            }
        }
        rows
    }

    pub fn visit(&mut self, tab: &Tab) {
        if tab.private || tab.url.len() > 8192 || !privacy::is_web(&tab.url) {
            return;
        }
        self.visits.retain(|item| item.url != tab.url);
        self.visits.push_front(Visit {
            tab: tab.id,
            url: tab.url.clone(),
            title: tab.title.clone(),
            time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs(),
        });
        self.visits.truncate(MAX_VISITS);
        self.revision += 1;
    }
    pub fn title_changed(&mut self, tab: &Tab) {
        if !tab.private
            && !tab.title.is_empty()
            && let Some(item) = self
                .visits
                .iter_mut()
                .find(|v| v.tab == tab.id && v.url == tab.url)
            && item.title != tab.title
        {
            item.title.clone_from(&tab.title);
            self.revision += 1;
        }
    }
    pub fn forget(&mut self, url: Option<&str>) {
        if let Some(url) = url {
            self.visits.retain(|item| item.url != url)
        } else {
            self.visits.clear()
        }
        self.revision += 1;
    }
    pub fn prune_older_than(&mut self, now_secs: u64, max_age_secs: u64) -> bool {
        let before = self.visits.len();
        self.visits
            .retain(|item| now_secs.saturating_sub(item.time) < max_age_secs);
        if self.visits.len() != before {
            self.revision += 1;
            true
        } else {
            false
        }
    }
    pub fn page<'a>(
        &'a self,
        imported: Option<&'a [Bookmark]>,
        query: &str,
        page: usize,
    ) -> (Vec<Row<'a>>, bool) {
        let query = query.trim().to_lowercase();
        let rows: Box<dyn Iterator<Item = Row<'a>> + 'a> = match imported {
            Some(links) => Box::new(links.iter().map(|link| Row {
                url: &link.url,
                title: &link.title,
                time: None,
            })),
            None => Box::new(self.visits.iter().map(|v| Row {
                url: &v.url,
                title: &v.title,
                time: Some(v.time),
            })),
        };
        let mut matches = rows
            .filter(|row| {
                query.is_empty()
                    || row.title.to_lowercase().contains(&query)
                    || row.url.to_lowercase().contains(&query)
            })
            .skip(page.saturating_mul(PAGE_SIZE));
        let rows = matches.by_ref().take(PAGE_SIZE).collect();
        (rows, matches.next().is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_terms_are_local() {
        let mut recent = Recent::default();
        let mut tab = Tab::new(1);
        tab.url = "https://duckduckgo.com/?q=red+planet".into();
        recent.visit(&tab);
        assert_eq!(recent.suggestions("", &[])[0].0, "red planet");
        assert_eq!(recent.suggestions("Plan", &[]).len(), 1);
        recent.forget(None);
        assert!(recent.suggestions("", &[]).is_empty());
    }
    #[test]
    fn visits_are_private_to_the_window() {
        let mut list = Recent::default();
        let mut tab = Tab::new(1);
        for address in [
            "",
            crate::SETTINGS_URL,
            "file:///test",
            "https://name:pass@example.invalid/",
        ] {
            tab.url = address.into();
            list.visit(&tab);
        }
        tab.url = "https://example.invalid/".into();
        tab.private = true;
        list.visit(&tab);
        assert!(list.visits.is_empty());
        tab.private = false;
        list.visit(&tab);
        tab.title = "New title".into();
        list.title_changed(&tab);
        tab.private = true;
        tab.title = "Private title".into();
        list.title_changed(&tab);
        assert_eq!(list.page(None, "NEW", 0).0[0].title, "New title");
        assert!(list.page(Some(&[]), "", 0).0.is_empty());
        list.forget(Some(&tab.url));
        tab.private = false;
        list.title_changed(&tab);
        assert!(list.visits.is_empty());
    }
    #[test]
    fn recent_links_are_bounded_unique_and_newest_first() {
        let mut list = Recent::default();
        let mut tab = Tab::new(7);
        for i in 0..=MAX_VISITS {
            tab.url = format!("https://example.invalid/{i}");
            list.visit(&tab);
        }
        assert_eq!(list.visits.len(), MAX_VISITS);
        tab.url = "https://example.invalid/22".into();
        list.visit(&tab);
        let (rows, more) = list.page(None, "Example", 0);
        assert!(more && rows.len() == PAGE_SIZE);
        assert_eq!(rows[0].url, tab.url);
        assert!(rows[0].time.is_some());
        assert_eq!(list.visits.iter().filter(|v| v.url == tab.url).count(), 1);
        assert_eq!(list.page(None, "", 1).0.len(), PAGE_SIZE);
        let marks = [Bookmark {
            folder: vec![],
            title: "Imported".into(),
            url: tab.url.clone(),
        }];
        list.forget(None);
        assert!(list.visits.is_empty());
        assert!(list.page(Some(&marks), "imported", 0).0[0].time.is_none());
    }
    #[test]
    fn prunes_visits_older_than_two_days() {
        let mut list = Recent::default();
        let now = 10_000_000u64;
        let two_days = crate::privacy::AUTO_CLEAR_SECS;
        list.visits.push_back(Visit {
            tab: 1,
            title: "Fresh".into(),
            url: "https://fresh.invalid/".into(),
            time: now - (two_days - 60),
        });
        list.visits.push_back(Visit {
            tab: 2,
            title: "Expired".into(),
            url: "https://old.invalid/".into(),
            time: now - two_days,
        });
        assert!(list.prune_older_than(now, two_days));
        assert_eq!(list.visits.len(), 1);
        assert_eq!(list.visits[0].url, "https://fresh.invalid/");
        assert!(!list.prune_older_than(now, two_days));
    }
}
