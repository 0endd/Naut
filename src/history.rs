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
    index: std::cell::OnceCell<Option<VisitFields>>,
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
    // Most title words are nowhere near the query length. Reject them
    // before allocating, and keep the three short edit rows on the stack.
    let (m, n) = (a.chars().count(), b.chars().count());
    if m.abs_diff(n) > max_dist {
        return None;
    }
    let width = n + 1;
    let mut local = [0usize; 3 * 33];
    let mut long;
    let rows = if width <= 33 {
        &mut local[..3 * width]
    } else {
        long = vec![0usize; 3 * width];
        &mut long[..]
    };
    let (mut prev2, rest) = rows.split_at_mut(width);
    let (mut prev, mut curr) = rest.split_at_mut(width);
    for (j, cell) in prev.iter_mut().enumerate() {
        *cell = j;
    }
    let mut last_a = None;
    for (index, ca) in a.chars().enumerate() {
        let i = index + 1;
        curr[0] = i;
        let mut row_min = i;
        let mut last_b = None;
        for (index, cb) in b.chars().enumerate() {
            let j = index + 1;
            let cost = usize::from(ca != cb);
            let mut val = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
            if last_b == Some(ca) && last_a == Some(cb) {
                val = val.min(prev2[j - 2] + 1);
            }
            curr[j] = val;
            row_min = row_min.min(val);
            last_b = Some(cb);
        }
        if row_min > max_dist {
            return None;
        }
        last_a = Some(ca);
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
    if let Some((end, _)) = label.char_indices().nth(q_chars)
        && let Some(d) = edit_distance_bounded(q, &label[..end], 1)
    {
        return Some(415 - (d as i32) * 55);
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

fn score_candidate(
    q_raw: &str,
    terms: &[&str],
    title_lower: &str,
    url_lower: &str,
    url_len: usize,
    host: &str,
    is_root: bool,
) -> Option<i32> {
    let q_host = q_raw
        .strip_prefix("https://")
        .or_else(|| q_raw.strip_prefix("http://"))
        .unwrap_or(q_raw);
    let q_host = q_host.strip_prefix("www.").unwrap_or(q_host);

    let label = primary_label(host);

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
            fuzzy_match_score(q, host, label, title_lower)?
        };
        if is_root {
            base += 110;
        }
        // Shorter, cleaner URLs rank slightly higher than deeply nested URLs at the same tier.
        base -= (url_len.min(120) as i32) / 6;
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
            } else if let Some(f) = fuzzy_match_score(term, host, label, title_lower) {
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

fn contains_ascii_icase(haystack: &str, needle_lower: &str) -> bool {
    let nb = needle_lower.as_bytes();
    if nb.is_empty() {
        return true;
    }
    let hb = haystack.as_bytes();
    if nb.len() > hb.len() {
        return false;
    }
    let first = nb[0];
    for i in 0..=hb.len() - nb.len() {
        if hb[i].to_ascii_lowercase() == first
            && hb[i + 1..i + nb.len()]
                .iter()
                .zip(&nb[1..])
                .all(|(a, b)| a.to_ascii_lowercase() == *b)
        {
            return true;
        }
    }
    false
}

#[derive(Default, serde::Deserialize, Serialize)]
pub struct SearchIndex {
    marks: Vec<(usize, Fields)>,
    imported: Vec<(usize, Fields)>,
    tabs: Vec<(usize, Fields)>,
    roots: HashMap<String, (usize, String)>,
}

#[derive(serde::Deserialize, Serialize)]
struct Fields {
    title: String,
    url: Option<String>,
    host: String,
    root: bool,
}

impl Fields {
    fn new(title: &str, url: &str, parsed: &url::Url) -> Self {
        let lower = url.to_lowercase();
        Self {
            title: title.to_lowercase(),
            url: (lower != url).then_some(lower),
            host: clean_host(parsed.host_str().unwrap_or_default()).to_owned(),
            root: parsed.path() == "/" && parsed.query().is_none(),
        }
    }
    fn score(&self, q: &str, terms: &[&str], url: &str, force_root: bool) -> Option<i32> {
        score_candidate(
            q,
            terms,
            &self.title,
            self.url.as_deref().unwrap_or(url),
            url.len(),
            &self.host,
            force_root || self.root,
        )
    }
}

impl SearchIndex {
    fn add(&mut self, rows: &[Bookmark], kind: &str, weight: usize) {
        let entries = match kind {
            "bookmark" => &mut self.marks,
            "history" => &mut self.imported,
            _ => &mut self.tabs,
        };
        for (i, row) in rows.iter().enumerate() {
            let Some(page) = privacy::web_url(&row.url) else {
                continue;
            };
            let fields = Fields::new(&row.title, &row.url, &page);
            if weight > 0 {
                if let Some((count, _)) = self.roots.get_mut(&fields.host) {
                    *count += weight;
                } else {
                    self.roots
                        .insert(fields.host.clone(), (weight, root_url(&page)));
                }
            }
            entries.push((i, fields));
        }
    }

    pub fn build(lib: &crate::Library) -> Self {
        Self::load(lib, None)
    }

    // Persist only bookmark-derived fields for large libraries. Imported history,
    // open tabs and session visits never enter this cache. There is always an
    // in-memory fallback, including when the profile is private or read-only.
    pub fn load(lib: &crate::Library, cache: Option<&std::path::Path>) -> Self {
        use sha2::{Digest, Sha256};
        let mut index = Self::default();
        let mut loaded = false;
        if let Some(path) = cache.filter(|_| lib.marks.len() >= 128) {
            let mut hash = Sha256::new();
            hash.update(b"naut-bookmark-index-v1");
            for mark in &lib.marks {
                for field in [&mark.title, &mark.url] {
                    hash.update(field.len().to_le_bytes());
                    hash.update(field);
                }
            }
            let key = hash.finalize();
            if path.metadata().is_ok_and(|m| m.len() < 16 * 1024 * 1024)
                && let Ok(bytes) = std::fs::read(path)
                && let Ok(clear) = crate::protected_data::protect(&bytes, false)
                && let Some(body) = clear.strip_prefix(&key[..])
                && let Ok(data) = serde_json::from_slice::<Self>(body)
                && data.tabs.is_empty()
                && data.imported.is_empty()
                && data.marks.iter().all(|(i, _)| *i < lib.marks.len())
            {
                index = data;
            } else {
                index.add(&lib.marks, "bookmark", 3);
                let mut clear = zeroize::Zeroizing::new(key.to_vec());
                if serde_json::to_writer(&mut *clear, &index).is_ok()
                    && clear.len() < 15 * 1024 * 1024
                    && let Ok(blob) = crate::protected_data::protect(&clear, true)
                    && let Some(dir) = path.parent()
                    && let Ok(mut tmp) = tempfile::NamedTempFile::new_in(dir)
                    && std::io::Write::write_all(&mut tmp, &blob).is_ok()
                {
                    let _ = tmp.persist(path);
                } else {
                    let _ = std::fs::remove_file(path);
                }
            }
            loaded = true;
        } else if let Some(path) = cache {
            let _ = std::fs::remove_file(path);
        }
        if !loaded {
            index.add(&lib.marks, "bookmark", 3);
        }
        index.add(&lib.history[..lib.history.len().min(2000)], "history", 1);
        index.add(&lib.tabs[..lib.tabs.len().min(500)], "tab", 0);
        index
    }
}

fn root_url(page: &url::Url) -> String {
    format!(
        "{}://{}/",
        page.scheme(),
        page.host_str().unwrap_or_default()
    )
}

struct VisitFields {
    page: Fields,
    search: Option<String>,
    root: String,
}

impl Visit {
    fn fields(&self) -> Option<&VisitFields> {
        self.index
            .get_or_init(|| {
                let page = privacy::web_url(&self.url)?;
                let fields = Fields::new(&self.title, &self.url, &page);
                let search = match fields.host.as_str() {
                    "duckduckgo.com" | "google.com" | "bing.com" | "search.brave.com"
                    | "startpage.com" | "en.wikipedia.org" => page
                        .query_pairs()
                        .find(|(key, _)| matches!(key.as_ref(), "q" | "query" | "search"))
                        .map(|(_, val)| val.into_owned()),
                    _ => None,
                };
                Some(VisitFields {
                    page: fields,
                    search,
                    root: root_url(&page),
                })
            })
            .as_ref()
    }
}

// Title, target, kind, hint, and length of the ASCII host prefix for inline completion.
type Suggestion = (String, String, &'static str, String, usize);

impl Recent {
    #[cfg(test)]
    fn suggestions(&self, query: &str, marks: &[Bookmark]) -> Vec<Suggestion> {
        self.suggestions_full(query, marks, &[], &[], &[], &[])
    }

    #[cfg(test)]
    fn suggestions_full(
        &self,
        query: &str,
        marks: &[Bookmark],
        imported: &[Bookmark],
        tabs: &[Bookmark],
        open: &[(&str, &str)],
        quick: &[(&str, &str)],
    ) -> Vec<Suggestion> {
        let lib = crate::Library {
            marks: marks.to_vec(),
            history: imported.to_vec().into(),
            tabs: tabs.to_vec().into(),
            ..Default::default()
        };
        self.suggestions_indexed(query, &lib, &SearchIndex::build(&lib), open, quick)
    }

    pub fn suggestions_indexed<'a>(
        &'a self,
        query: &str,
        lib: &'a crate::Library,
        index: &'a SearchIndex,
        open_tabs: &[(&'a str, &'a str)],
        quick_links: &[(&'a str, &'a str)],
    ) -> Vec<Suggestion> {
        use std::cmp::Reverse;
        let q = query.trim().to_lowercase();
        let mut rows = Vec::new();
        let mut seen = HashSet::new();
        if q.is_empty() {
            for v in &self.visits {
                if let Some(term) = v.fields().and_then(|f| f.search.as_ref())
                    && seen.insert(term.to_lowercase())
                {
                    rows.push((term.clone(), v.url.clone(), "search", "Recent search".into(), 0));
                    if rows.len() == 7 {
                        break;
                    }
                }
            }
            return rows;
        }
        let terms: Vec<_> = q.split_whitespace().collect();
        let mut hits: HashMap<&str, (usize, &str)> = HashMap::new();
        // Heapify once and only materialize as many winners as needed.
        // The input position preserves stable tie-breaking across sources.
        let mut matches = Vec::new();
        let mut push =
            |score: Option<i32>, bonus: i32, title: &'a str, url: &'a str, kind: &'static str| {
                if let Some(value) = score {
                    let name = if title.trim().is_empty() {
                        url
                    } else {
                        title.trim()
                    };
                    matches.push((
                        value + bonus,
                        Reverse(url.len()),
                        Reverse(matches.len()),
                        name,
                        url,
                        kind,
                    ));
                }
            };
        for (i, v) in self.visits.iter().enumerate() {
            let Some(f) = v.fields() else { continue };
            hits.entry(&f.page.host).or_insert((0, &f.root)).0 += 3;
            let recent = (60 - (i as i32).min(60)) / 2;
            if let Some(term) = &f.search {
                if term.to_lowercase().contains(&q) {
                    push(Some(780), recent, term, &v.url, "search");
                }
            } else {
                push(
                    f.page.score(&q, &terms, &v.url, false),
                    125 + recent,
                    &v.title,
                    &v.url,
                    "history",
                );
            }
        }
        for &(title, url) in open_tabs {
            if let Some(page) = privacy::web_url(url) {
                push(
                    Fields::new(title, url, &page).score(&q, &terms, url, false),
                    145,
                    title,
                    url,
                    "tab",
                );
            }
        }
        for (i, f) in &index.marks {
            let m = &lib.marks[*i];
            push(
                f.score(&q, &terms, &m.url, false),
                135,
                &m.title,
                &m.url,
                "bookmark",
            );
        }
        for &(title, url) in quick_links {
            if let Some(page) = privacy::web_url(url) {
                push(
                    Fields::new(title, url, &page).score(&q, &terms, url, true),
                    110,
                    title,
                    url,
                    "bookmark",
                );
            }
        }
        let mut root = |host: &'a str, count: usize, url: &'a str| {
            push(
                score_candidate(&q, &terms, host, url, url.len(), host, true),
                95 + (count.min(12) as i32 * 8).min(90),
                host,
                url,
                "history",
            );
        };
        for (host, (count, url)) in &index.roots {
            if let Some((extra, visited)) = hits.remove(host.as_str()) {
                root(host, count + extra, visited);
            } else {
                root(host, *count, url);
            }
        }
        for (host, (count, url)) in hits {
            root(host, count, url);
        }
        let ascii_terms = terms.iter().all(|t| t.is_ascii());
        for (i, f) in &index.imported {
            let h = &lib.history[*i];
            if ascii_terms
                && terms.iter().all(|t| {
                    t.len() >= 3
                        && !contains_ascii_icase(&h.url, t)
                        && !contains_ascii_icase(&h.title, t)
                })
            {
                continue;
            }
            push(
                f.score(&q, &terms, &h.url, false),
                90 - (*i as i32 / 100),
                &h.title,
                &h.url,
                "history",
            );
        }
        for (i, f) in &index.tabs {
            let t = &lib.tabs[*i];
            push(
                f.score(&q, &terms, &t.url, false),
                45,
                &t.title,
                &t.url,
                "tab",
            );
        }
        static POPULAR: std::sync::OnceLock<Vec<Fields>> = std::sync::OnceLock::new();
        let popular = POPULAR.get_or_init(|| {
            POPULAR_SITES
                .iter()
                .map(|&(name, url)| {
                    Fields::new(name, url, &privacy::web_url(url).expect("catalog URL"))
                })
                .collect()
        });
        for (&(name, url), f) in POPULAR_SITES.iter().zip(popular) {
            push(f.score(&q, &terms, url, true), 20, name, url, "site");
        }

        let mut ranked = std::collections::BinaryHeap::from(matches);
        while let Some((_, _, _, name, url, kind)) = ranked.pop() {
            let (hint, host_len) = if kind == "search" {
                if !seen.insert(format!("s:{}", name.to_lowercase())) {
                    continue;
                }
                ("Recent search".into(), 0)
            } else if let Some(parsed) = privacy::web_url(url) {
                let host = clean_host(parsed.host_str().unwrap_or_default());
                let path = parsed.path().trim_end_matches('/');
                if !seen.insert(format!("u:{host}{path}?{}", parsed.query().unwrap_or_default())) {
                    continue;
                }
                // Reuse the URL parsed for deduplication. The controls never need to parse it.
                let mut hint = String::with_capacity(host.len() + 44);
                hint.push_str(host);
                if parsed.path() != "/" {
                    hint.extend(parsed.path().chars().take(32));
                }
                hint.push_str(match kind {
                    "bookmark" => " · Bookmark",
                    "tab" => " · Open tab",
                    _ => "",
                });
                (hint, host.len())
            } else {
                continue;
            };
            rows.push((name.to_owned(), url.to_owned(), kind, hint, host_len));
            if rows.len() == 8 {
                break;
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
            index: Default::default(),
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
            item.index.take();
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
    #[ignore = "manual suggestion benchmark"]
    fn profile_suggestions() {
        let recent = Recent::default();
        let marks: Vec<_> = (0..2500)
            .map(|i| Bookmark {
                title: format!("Sample bookmark {i} in the library"),
                url: format!("https://site{i}.invalid/article/{i}"),
                folder: vec![],
            })
            .collect();
        let lib = crate::Library {
            marks,
            ..Default::default()
        };
        let start = std::time::Instant::now();
        let index = SearchIndex::build(&lib);
        eprintln!("Building the index {:?}", start.elapsed());
        let mut samples = Vec::new();
        for _ in 0..6 {
            let start = std::time::Instant::now();
            for query in [
                "e",
                "ex",
                "exa",
                "exam",
                "example",
                "github",
                "book",
                "site",
                "site1000",
                "site1000.invalid",
            ] {
                std::hint::black_box(recent.suggestions_indexed(query, &lib, &index, &[], &[]));
            }
            samples.push(start.elapsed());
        }
        samples.sort();
        eprintln!(
            "10 suggestion queries with 2,500 bookmarks {:?}",
            samples[3]
        );
    }
    #[test]
    fn persisted_index_invalidates_on_content_and_ignores_session_data() -> crate::Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = dir.path().join("index");
        let mut lib = crate::Library::default();
        lib.marks = (0..140)
            .map(|i| Bookmark {
                title: format!("test bookmark {i}"),
                url: format!("https://site{i}.invalid/"),
                folder: vec![],
            })
            .collect();
        std::sync::Arc::make_mut(&mut lib.history).push(Bookmark {
            title: "Imported".into(),
            url: "https://private.invalid/".into(),
            folder: vec![],
        });
        SearchIndex::load(&lib, Some(&cache));
        let bytes = std::fs::read(&cache)?;
        let clear = crate::protected_data::protect(&bytes, false)?;
        assert!(!String::from_utf8_lossy(&clear).contains("private.invalid"));
        let warm = SearchIndex::load(&lib, Some(&cache));
        assert_eq!(warm.marks.len(), 140);
        assert_eq!(bytes, std::fs::read(&cache)?);
        lib.marks[0].title = "Changed".into();
        let new = SearchIndex::load(&lib, Some(&cache));
        assert_eq!(new.marks[0].1.title, "changed");
        std::fs::write(&cache, b"bad data")?;
        assert_eq!(SearchIndex::load(&lib, Some(&cache)).marks.len(), 140);
        lib.marks.clear();
        SearchIndex::load(&lib, Some(&cache));
        assert!(!cache.exists());
        Ok(())
    }
    #[test]
    fn suggestions_keep_unicode_transpositions_and_long_labels() {
        assert_eq!(edit_distance_bounded("naut", "nuat", 1), Some(1));
        assert_eq!(edit_distance_bounded("café", "cafe", 1), Some(1));
        assert_eq!(edit_distance_bounded("文書", "書文", 1), Some(1));
        assert_eq!(
            edit_distance_bounded(&"a".repeat(48), &"a".repeat(49), 1),
            Some(1)
        );
        assert_eq!(edit_distance_bounded("abc", "aed", 1), None);
        assert_eq!(edit_distance_bounded("abc", "aed", 2), Some(2));
    }
    #[test]
    fn search_terms_are_local() {
        let mut recent = Recent::default();
        let mut tab = Tab::new(1);
        tab.url = "https://duckduckgo.com/?q=red+planet".into();
        recent.visit(&tab);
        assert_eq!(recent.suggestions("", &[])[0].0, "red planet");
        assert!(
            recent
                .suggestions("Plan", &[])
                .iter()
                .any(|r| r.0 == "red planet")
        );
        recent.forget(None);
        assert!(recent.suggestions("", &[]).is_empty());
    }
    #[test]
    fn suggestions_keep_queries_out_of_hints() {
        let recent = Recent::default();
        let marks = [Bookmark {
            title: "Test".into(),
            url: "https://www.widget.invalid/path/?x=private#section".into(),
            folder: vec![],
        }];
        let rows = recent.suggestions("widget", &marks);
        assert!(rows.iter().any(|row| row.3 == "widget.invalid"));
        let row = rows.iter().find(|row| row.2 == "bookmark").unwrap();
        assert_eq!(row.3, "widget.invalid/path/ · Bookmark");
        assert_eq!(&row.3[..row.4], "widget.invalid");
        assert_eq!(row.1, marks[0].url);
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
            index: Default::default(),
            tab: 1,
            title: "Fresh".into(),
            url: "https://fresh.invalid/".into(),
            time: now - (two_days - 60),
        });
        list.visits.push_back(Visit {
            index: Default::default(),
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
