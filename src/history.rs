//! Window-local visits never enter the persisted bookmark/import library.
use crate::{Bookmark, Tab, privacy};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_VISITS: usize = 1000;
const PAGE_SIZE: usize = 40;

const POPULAR_SITES: &[(&str, &str)] = &[
    ("YouTube", "https://www.youtube.com/"),
    ("YouTube Music", "https://music.youtube.com/"),
    ("GitHub", "https://github.com/"),
    ("Reddit", "https://www.reddit.com/"),
    ("Discord", "https://discord.com/app"),
    ("Twitch", "https://www.twitch.tv/"),
    ("Google", "https://www.google.com/"),
    ("Gmail", "https://mail.google.com/"),
    ("Google Drive", "https://drive.google.com/"),
    ("Google Docs", "https://docs.google.com/"),
    ("Google Maps", "https://maps.google.com/"),
    ("Google Translate", "https://translate.google.com/"),
    ("DuckDuckGo", "https://duckduckgo.com/"),
    ("Wikipedia", "https://en.wikipedia.org/"),
    ("X (Twitter)", "https://x.com/"),
    ("Instagram", "https://www.instagram.com/"),
    ("TikTok", "https://www.tiktok.com/"),
    ("Facebook", "https://www.facebook.com/"),
    ("Netflix", "https://www.netflix.com/"),
    ("Spotify", "https://open.spotify.com/"),
    ("SoundCloud", "https://soundcloud.com/"),
    ("Amazon", "https://www.amazon.com/"),
    ("eBay", "https://www.ebay.com/"),
    ("Steam", "https://store.steampowered.com/"),
    ("Steam Community", "https://steamcommunity.com/"),
    ("Epic Games", "https://store.epicgames.com/"),
    ("GOG", "https://www.gog.com/"),
    ("itch.io", "https://itch.io/"),
    ("Roblox", "https://www.roblox.com/"),
    ("Minecraft", "https://www.minecraft.net/"),
    ("Nexus Mods", "https://www.nexusmods.com/"),
    ("Modrinth", "https://modrinth.com/"),
    ("CurseForge", "https://www.curseforge.com/"),
    ("ChatGPT", "https://chatgpt.com/"),
    ("Claude", "https://claude.ai/"),
    ("Gemini", "https://gemini.google.com/"),
    ("Perplexity", "https://www.perplexity.ai/"),
    ("Stack Overflow", "https://stackoverflow.com/"),
    ("MDN Web Docs", "https://developer.mozilla.org/"),
    ("crates.io", "https://crates.io/"),
    ("npm", "https://www.npmjs.com/"),
    ("PyPI", "https://pypi.org/"),
    ("Hugging Face", "https://huggingface.co/"),
    ("Kaggle", "https://www.kaggle.com/"),
    ("Hacker News", "https://news.ycombinator.com/"),
    ("FMHY", "https://fmhy.net/"),
    ("Proton Mail", "https://mail.proton.me/"),
    ("Outlook", "https://outlook.live.com/"),
    ("iCloud", "https://www.icloud.com/"),
    ("LinkedIn", "https://www.linkedin.com/"),
    ("Pinterest", "https://www.pinterest.com/"),
    ("Tumblr", "https://www.tumblr.com/"),
    ("Bluesky", "https://bsky.app/"),
    ("WhatsApp Web", "https://web.whatsapp.com/"),
    ("Telegram Web", "https://web.telegram.org/"),
    ("Messenger", "https://www.messenger.com/"),
    ("Kick", "https://kick.com/"),
    ("Vimeo", "https://vimeo.com/"),
    ("Crunchyroll", "https://www.crunchyroll.com/"),
    ("AniList", "https://anilist.co/"),
    ("MyAnimeList", "https://myanimelist.net/"),
    ("IMDb", "https://www.imdb.com/"),
    ("Letterboxd", "https://letterboxd.com/"),
    ("Rotten Tomatoes", "https://www.rottentomatoes.com/"),
    ("Goodreads", "https://www.goodreads.com/"),
    ("Bandcamp", "https://bandcamp.com/"),
    ("Patreon", "https://www.patreon.com/"),
    ("Dropbox", "https://www.dropbox.com/"),
    ("MEGA", "https://mega.nz/"),
    ("MediaFire", "https://www.mediafire.com/"),
    ("Internet Archive", "https://archive.org/"),
    ("Canva", "https://www.canva.com/"),
    ("Figma", "https://www.figma.com/"),
    ("Notion", "https://www.notion.so/"),
    ("Trello", "https://trello.com/"),
    ("Vercel", "https://vercel.com/"),
    ("Cloudflare", "https://www.cloudflare.com/"),
    ("PayPal", "https://www.paypal.com/"),
    ("Stripe", "https://stripe.com/"),
    ("TradingView", "https://www.tradingview.com/"),
    ("Speedtest", "https://www.speedtest.net/"),
    ("VirusTotal", "https://www.virustotal.com/"),
    ("Zoom", "https://zoom.us/"),
    ("Google Meet", "https://meet.google.com/"),
    ("BBC News", "https://www.bbc.com/"),
    ("Reuters", "https://www.reuters.com/"),
    ("The Verge", "https://www.theverge.com/"),
    ("Medium", "https://medium.com/"),
    ("Substack", "https://substack.com/"),
    ("Quora", "https://www.quora.com/"),
    ("Bing", "https://www.bing.com/"),
    ("Brave Search", "https://search.brave.com/"),
    ("Startpage", "https://www.startpage.com/"),
    ("Weather.com", "https://weather.com/"),
    ("Walmart", "https://www.walmart.com/"),
    ("Best Buy", "https://www.bestbuy.com/"),
    ("Target", "https://www.target.com/"),
    ("AliExpress", "https://www.aliexpress.com/"),
    ("Etsy", "https://www.etsy.com/"),
    ("Apple", "https://www.apple.com/"),
    ("Microsoft", "https://www.microsoft.com/"),
    ("NVIDIA", "https://www.nvidia.com/"),
    ("AMD", "https://www.amd.com/"),
];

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

fn clean_host(host: &str) -> &str {
    host.strip_prefix("www.").unwrap_or(host)
}

fn primary_label(host: &str) -> &str {
    let h = clean_host(host);
    h.split('.').next().unwrap_or(h)
}

/// Bounded Damerau-Levenshtein distance (handles insertions, deletions, substitutions, and adjacent transpositions).
fn edit_distance_bounded(a: &str, b: &str, max_dist: usize) -> Option<usize> {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (m, n) = (a.len(), b.len());
    if m.abs_diff(n) > max_dist {
        return None;
    }
    let mut prev2 = vec![0usize; n + 1];
    let mut prev = (0..=n).collect::<Vec<_>>();
    let mut curr = vec![0usize; n + 1];
    for i in 1..=m {
        curr[0] = i;
        let mut row_min = i;
        for j in 1..=n {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut val = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                val = val.min(prev2[j - 2] + 1);
            }
            curr[j] = val;
            if val < row_min {
                row_min = val;
            }
        }
        if row_min > max_dist {
            return None;
        }
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut curr);
    }
    (prev[n] <= max_dist).then_some(prev[n])
}

/// Ordered subsequence match on short labels (e.g. "ytb" -> "youtube", "ghub" -> "github").
fn is_compact_subseq(needle: &str, haystack: &str) -> bool {
    if needle.len() < 3 || haystack.len() < needle.len() || haystack.len() > needle.len() * 3 + 2 {
        return false;
    }
    let mut chars = needle.chars();
    let Some(mut cur) = chars.next() else {
        return false;
    };
    let mut started = false;
    for (idx, ch) in haystack.chars().enumerate() {
        if !started && idx > 2 {
            return false;
        }
        if ch == cur {
            started = true;
            if let Some(next) = chars.next() {
                cur = next;
            } else {
                return true;
            }
        }
    }
    false
}

fn fuzzy_match_score(q: &str, host_clean: &str, label: &str, title_lower: &str) -> Option<i32> {
    if q.len() < 3 {
        return None;
    }
    let max_dist = if q.len() >= 6 { 2 } else { 1 };
    // Compare against the primary domain label AND against a same-length prefix of the domain label
    // so "yutub" matches "youtub" (prefix of "youtube") and "gihub" matches "github".
    if let Some(d) = edit_distance_bounded(q, label, max_dist) {
        return Some(440 - (d as i32) * 55);
    }
    let q_chars = q.chars().count();
    let label_chars = label.chars().count();
    if label_chars > q_chars {
        let prefix: String = label.chars().take(q_chars).collect();
        if let Some(d) = edit_distance_bounded(q, &prefix, 1) {
            return Some(415 - (d as i32) * 55);
        }
    }
    if host_clean.contains('.')
        && q.contains('.')
        && let Some(d) = edit_distance_bounded(q, host_clean, max_dist)
    {
        return Some(430 - (d as i32) * 50);
    }
    for word in title_lower.split(|c: char| !c.is_alphanumeric()) {
        if word.len() >= 3
            && let Some(d) = edit_distance_bounded(q, word, 1)
        {
            return Some(380 - (d as i32) * 45);
        }
    }
    if is_compact_subseq(q, label) {
        return Some(350);
    }
    None
}

fn score_candidate(q_raw: &str, terms: &[&str], title: &str, url: &str, is_root: bool) -> Option<i32> {
    let q_host = q_raw
        .strip_prefix("https://")
        .or_else(|| q_raw.strip_prefix("http://"))
        .unwrap_or(q_raw);
    let q_host = q_host.strip_prefix("www.").unwrap_or(q_host);

    let parsed = privacy::web_url(url)?;
    let host_full = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    let host = clean_host(&host_full);
    let label = primary_label(host);
    let title_lower = title.to_lowercase();
    let url_lower = url.to_lowercase();

    if terms.len() == 1 {
        let q = q_host;
        let mut base = if host == q || label == q {
            1020
        } else if host.starts_with(q) {
            880
        } else if title_lower.starts_with(q) {
            760
        } else if title_lower
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| w.starts_with(q))
        {
            710
        } else if host.contains(q) {
            610
        } else if title_lower.contains(q) {
            520
        } else if url_lower.contains(q) {
            460
        } else {
            fuzzy_match_score(q, host, label, &title_lower)?
        };
        if is_root {
            base += 110;
        }
        // Shorter, cleaner URLs rank slightly higher than deeply nested URLs at the same tier.
        base -= (url.len().min(120) as i32) / 6;
        Some(base)
    } else {
        let mut total = 0i32;
        for &term in terms {
            if host.starts_with(term) || label == term {
                total += 240;
            } else if host.contains(term) || title_lower.contains(term) {
                total += 160;
            } else if url_lower.contains(term) {
                total += 110;
            } else if let Some(f) = fuzzy_match_score(term, host, label, &title_lower) {
                total += f / 3;
            } else {
                return None;
            }
        }
        if is_root {
            total += 40;
        }
        Some(total)
    }
}

impl Recent {
    #[cfg(test)]
    pub fn suggestions(
        &self,
        query: &str,
        marks: &[Bookmark],
    ) -> Vec<(String, String, &'static str)> {
        self.suggestions_full(query, marks, &[], &[], &[], &[])
    }

    pub fn suggestions_full(
        &self,
        query: &str,
        marks: &[Bookmark],
        imported_history: &[Bookmark],
        saved_tabs: &[Bookmark],
        open_tabs: &[(&str, &str)],
        quick_links: &[(&str, &str)],
    ) -> Vec<(String, String, &'static str)> {
        let q = query.trim().to_lowercase();
        let mut rows: Vec<(String, String, &'static str)> = Vec::new();
        let mut seen = HashSet::new();

        // Empty query: show recent search terms (exact prior behavior for clicking an empty box).
        if q.is_empty() {
            for v in &self.visits {
                let Some(page) = privacy::web_url(&v.url) else {
                    continue;
                };
                let search = match clean_host(page.host_str().unwrap_or("")) {
                    "duckduckgo.com" | "google.com" | "bing.com" | "search.brave.com"
                    | "startpage.com" | "en.wikipedia.org" => page
                        .query_pairs()
                        .find(|(key, _)| matches!(key.as_ref(), "q" | "query" | "search"))
                        .map(|(_, val)| val.into_owned()),
                    _ => None,
                };
                if let Some(term) = search
                    && seen.insert(term.to_lowercase())
                {
                    rows.push((term, v.url.clone(), "search"));
                    if rows.len() == 7 {
                        break;
                    }
                }
            }
            return rows;
        }

        let terms: Vec<&str> = q.split_whitespace().collect();
        if terms.is_empty() {
            return rows;
        }

        // Track domain frequency across recent visits, bookmarks, and imported history so we can
        // synthesize high-priority homepage suggestions (e.g. typing "git" -> https://github.com/).
        let mut host_hits: HashMap<String, (usize, String)> = HashMap::new();
        let mut note_host = |url: &str, weight: usize| {
            if let Some(parsed) = privacy::web_url(url)
                && let Some(h) = parsed.host_str()
            {
                let key = clean_host(&h.to_ascii_lowercase()).to_owned();
                let root_url = format!("{}://{}/", parsed.scheme(), h);
                let entry = host_hits.entry(key).or_insert((0, root_url));
                entry.0 = entry.0.saturating_add(weight);
            }
        };
        for v in &self.visits {
            note_host(&v.url, 3);
        }
        for m in marks {
            note_host(&m.url, 3);
        }
        for h in imported_history.iter().take(4000) {
            note_host(&h.url, 1);
        }

        let mut scored: Vec<(i32, String, String, &'static str)> = Vec::new();
        let push_if = |out: &mut Vec<(i32, String, String, &'static str)>,
                       title: &str,
                       url: &str,
                       kind: &'static str,
                       bonus: i32,
                       is_root: bool| {
            if let Some(s) = score_candidate(&q, &terms, title, url, is_root) {
                let display = if title.trim().is_empty() {
                    url.to_owned()
                } else {
                    title.trim().to_owned()
                };
                out.push((s + bonus, display, url.to_owned(), kind));
            }
        };

        // 1. Recent search queries & visited pages in this window
        for (idx, v) in self.visits.iter().enumerate() {
            let recency = (60 - (idx as i32).min(60)) / 2;
            let Some(page) = privacy::web_url(&v.url) else {
                continue;
            };
            let search = match clean_host(page.host_str().unwrap_or("")) {
                "duckduckgo.com" | "google.com" | "bing.com" | "search.brave.com"
                | "startpage.com" | "en.wikipedia.org" => page
                    .query_pairs()
                    .find(|(key, _)| matches!(key.as_ref(), "q" | "query" | "search"))
                    .map(|(_, val)| val.into_owned()),
                _ => None,
            };
            if let Some(term) = search {
                if term.to_lowercase().contains(&q) {
                    scored.push((780 + recency, term, v.url.clone(), "search"));
                }
            } else {
                let root = page.path() == "/" && page.query().is_none();
                push_if(&mut scored, &v.title, &v.url, "history", 125 + recency, root);
            }
        }

        // 2. Currently open tabs
        for &(title, url) in open_tabs {
            let root = privacy::web_url(url).is_some_and(|u| u.path() == "/" && u.query().is_none());
            push_if(&mut scored, title, url, "tab", 145, root);
        }

        // 3. Bookmarks
        for m in marks {
            let root = privacy::web_url(&m.url)
                .is_some_and(|u| u.path() == "/" && u.query().is_none());
            push_if(&mut scored, &m.title, &m.url, "bookmark", 135, root);
        }

        // 4. Home quick links
        for &(name, url) in quick_links {
            push_if(&mut scored, name, url, "bookmark", 110, true);
        }

        // 5. Synthesized root domains from user's own visited/imported/bookmarked sites
        for (host_clean, (hits, root_url)) in &host_hits {
            let freq_bonus = ((*hits as i32) * 8).min(90);
            push_if(&mut scored, host_clean, root_url, "history", 95 + freq_bonus, true);
        }

        // 6. Imported / saved history (scan up to 5000 most recent entries for instant latency)
        for (idx, h) in imported_history.iter().take(5000).enumerate() {
            let recency = (30 - (idx as i32 / 100).min(30)).max(0);
            let root = privacy::web_url(&h.url)
                .is_some_and(|u| u.path() == "/" && u.query().is_none());
            push_if(&mut scored, &h.title, &h.url, "history", 60 + recency, root);
        }

        // 7. Saved tabs
        for t in saved_tabs.iter().take(500) {
            let root = privacy::web_url(&t.url)
                .is_some_and(|u| u.path() == "/" && u.query().is_none());
            push_if(&mut scored, &t.title, &t.url, "tab", 45, root);
        }

        // 8. Built-in popular sites catalog (ensures great suggestions even on a fresh install)
        for &(name, url) in POPULAR_SITES {
            push_if(&mut scored, name, url, "site", 20, true);
        }

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.2.len().cmp(&b.2.len())));

        for (_, name, url, kind) in scored {
            let dedup_key = if kind == "search" {
                format!("s:{}", name.to_lowercase())
            } else {
                // Treat https://example.com and https://www.example.com/ as the same root site.
                if let Some(parsed) = privacy::web_url(&url) {
                    let h = clean_host(parsed.host_str().unwrap_or("")).to_ascii_lowercase();
                    let p = parsed.path().trim_end_matches('/');
                    let qstr = parsed.query().unwrap_or("");
                    format!("u:{h}{p}?{qstr}")
                } else {
                    url.clone()
                }
            };
            if seen.insert(dedup_key) {
                rows.push((name, url, kind));
                if rows.len() == 8 {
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
        assert!(recent.suggestions("Plan", &[]).iter().any(|r| r.0 == "red planet"));
        recent.forget(None);
        assert!(recent.suggestions("", &[]).is_empty());
    }
    #[test]
    fn smart_popular_imported_and_fuzzy_suggestions() {
        let recent = Recent::default();
        let imported = vec![Bookmark {
            title: "Naut Browser Repo".into(),
            url: "https://github.com/0endd/Naut".into(),
            folder: vec![],
        }];
        // Prefix match suggests clean popular/visited domain
        let you = recent.suggestions_full("you", &[], &imported, &[], &[], &[]);
        assert_eq!(you[0].1, "https://www.youtube.com/");
        // Typo / fuzzy close match ("yutube" -> YouTube, "gihub" -> GitHub, "dicord" -> Discord)
        let typo = recent.suggestions_full("yutube", &[], &imported, &[], &[], &[]);
        assert!(typo.iter().any(|r| r.1.contains("youtube.com")));
        let typo_dc = recent.suggestions_full("dicord", &[], &imported, &[], &[], &[]);
        assert!(typo_dc.iter().any(|r| r.1.contains("discord.com")));
        // Imported history multi-word match
        let multi = recent.suggestions_full("git naut", &[], &imported, &[], &[], &[]);
        assert_eq!(multi[0].1, "https://github.com/0endd/Naut");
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
