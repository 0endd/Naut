//! Derived indices only. The library remains the single owner of names and URLs.
//! Rebuild after the sorted folder paths change, never for a tab title update.
use super::{Bookmark, Folder, Library};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

pub struct Index {
    by_url: Vec<usize>,
    origins: OnceCell<std::sync::Arc<HashSet<String>>>,
    by_folder: Vec<Vec<usize>>,
    children: Vec<Vec<usize>>,
    roots: Vec<usize>,
    library_roots: Vec<usize>,
    root_marks: Vec<usize>,
    toolbar_links: Vec<usize>,
    default_folder: Option<usize>,
}

fn toolbar(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "toolbar" | "bookmarks toolbar" | "bookmarks bar" | "favorites bar"
    )
}

fn system(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "menu"
            | "unfiled"
            | "mobile"
            | "tags"
            | "bookmarks menu"
            | "other bookmarks"
            | "mobile bookmarks"
    )
}

impl Index {
    pub fn new(lib: &Library) -> Self {
        let paths = &lib.folders;
        let lookup: HashMap<_, _> = paths
            .iter()
            .enumerate()
            .map(|(i, p)| (p.as_slice(), i))
            .collect();
        let default_folder = paths.iter().position(|p| p.len() == 1 && toolbar(&p[0]));
        let mut roots = vec![];
        let mut library_roots = vec![];
        let mut children = vec![vec![]; paths.len()];
        for (id, path) in paths.iter().enumerate() {
            let Some((name, parent)) = path.split_last() else {
                continue;
            };
            if parent.is_empty() {
                library_roots.push(id);
            }
            if let Some(&i) = lookup.get(parent) {
                children[i].push(id);
                if parent.len() == 1 && toolbar(&parent[0]) {
                    roots.push(id)
                }
            } else if !toolbar(name) && (default_folder.is_none() || !system(name)) {
                roots.push(id);
            }
        }
        let mut by_folder = vec![vec![]; paths.len()];
        let mut toolbar_links = vec![];
        let mut root_marks = vec![];
        for (id, mark) in lib.marks.iter().enumerate() {
            if mark.folder.is_empty() {
                root_marks.push(id);
            }
            if let Some(&i) = lookup.get(mark.folder.as_slice()) {
                by_folder[i].push(id);
            }
            if mark.folder.is_empty() || (mark.folder.len() == 1 && toolbar(&mark.folder[0])) {
                toolbar_links.push(id)
            }
        }
        let mut by_url: Vec<_> = (0..lib.marks.len()).collect();
        by_url.sort_unstable_by(|&a, &b| lib.marks[a].url.cmp(&lib.marks[b].url).then(a.cmp(&b)));
        Self {
            by_url,
            origins: OnceCell::new(),
            by_folder,
            children,
            roots,
            library_roots,
            root_marks,
            toolbar_links,
            default_folder,
        }
    }

    // Build once, on the first icon change. A music site can update its icon on each track.
    pub fn origins(&self, lib: &Library) -> &std::sync::Arc<HashSet<String>> {
        self.origins.get_or_init(|| {
            lib.marks
                .iter()
                .filter_map(|m| crate::icons::origin(&m.url))
                .collect::<HashSet<_>>().into()
        })
    }

    pub fn find<'a>(&self, lib: &'a Library, url: &str) -> Option<(usize, &'a Bookmark)> {
        let i = self
            .by_url
            .partition_point(|&id| lib.marks[id].url.as_str() < url);
        let &id = self.by_url.get(i)?;
        let mark = &lib.marks[id];
        (mark.url == url).then_some((id, mark))
    }

    // Row numbers can shift during an edit in another window. Only follow
    // an unchanged, unambiguous entry, even for URLs saved in several folders.
    pub fn unchanged(&self, lib: &Library, original: &Bookmark) -> Option<usize> {
        let start = self.by_url.partition_point(|&i| lib.marks[i].url < original.url);
        let mut matches = self.by_url[start..].iter().copied()
            .take_while(|&i| lib.marks[i].url == original.url)
            .filter(|&i| {
                let current = &lib.marks[i];
                current.folder == original.folder && current.title == original.title
            });
        let index = matches.next()?;
        matches.next().is_none().then_some(index)
    }

    pub fn menu<'a>(
        &'a self,
        lib: &'a Library,
        folder: &Folder,
    ) -> (Vec<&'a Bookmark>, &'a [usize]) {
        let Ok(id) = lib.folders.binary_search(folder) else {
            return (vec![], &[]);
        };
        (
            self.by_folder[id].iter().map(|&i| &lib.marks[i]).collect(),
            &self.children[id],
        )
    }

    // Build the order once when the profile loads or the user edits the library.
    // Opening a submenu never reads the order file or sorts the folder tree.
    pub fn ordered(lib: &Library, order: &[Folder]) -> Self {
        let mut idx = Self::new(lib);
        if !order.is_empty() {
            idx.apply_order(lib, order)
        }
        idx
    }
    pub fn apply_order(&mut self, lib: &Library, order: &[Folder]) {
        let mut rank = vec![usize::MAX; lib.folders.len()];
        for (i, p) in order.iter().enumerate().rev() {
            if let Ok(id) = lib.folders.binary_search(p) {
                rank[id] = i;
            }
        }
        for children in self
            .children
            .iter_mut()
            .chain([&mut self.roots, &mut self.library_roots])
        {
            children.sort_unstable_by_key(|&id| (rank[id], id));
        }
    }
    pub fn directory<'a>(&'a self, lib: &Library, folder: &Folder) -> (&'a [usize], &'a [usize]) {
        if folder.is_empty() {
            return (&self.root_marks, &self.library_roots);
        }
        match lib.folders.binary_search(folder) {
            Ok(i) => (&self.by_folder[i], &self.children[i]),
            Err(_) => (&[], &[]),
        }
    }
    pub fn page<'a>(
        &'a self,
        lib: &'a Library,
        folder: &Folder,
        page: usize,
    ) -> (Vec<(usize, &'a Bookmark)>, bool, &'a [usize]) {
        let (ids, children) = self.directory(lib, folder);
        let remaining = ids.get(page.saturating_mul(50)..).unwrap_or_default();
        let rows = remaining
            .iter()
            .take(50)
            .map(|&i| (i, &lib.marks[i]))
            .collect();
        (rows, remaining.len() > 50, children)
    }
    pub fn catalog<'a>(
        &'a self,
        lib: &'a Library,
    ) -> (&'a [Folder], Vec<&'a Bookmark>, &'a [usize], Option<usize>) {
        let links = self.toolbar_links.iter().map(|&i| &lib.marks[i]).collect();
        (&lib.folders, links, &self.roots, self.default_folder)
    }

    // Imported browser bars can show folders with different physical parents.
    // Dragging along the bar changes their display order without reparenting.
    pub fn bar_order(&self, lib: &Library) -> Vec<Folder> {
        self.roots.iter().map(|&i| lib.folders[i].clone()).collect()
    }

    pub fn anchor_bar_link(&self, lib: &Library, plan: &mut crate::bookmark_drop::Plan) {
        if let Some(last) = self
            .toolbar_links
            .iter()
            .rev()
            .map(|&i| &lib.marks[i])
            .find(|m| m.url != plan.url || m.folder != plan.from)
        {
            plan.target_url = Some(last.url.clone());
            plan.target_folder = Some(last.folder.clone());
            plan.after = true;
        }
    }

    pub fn reorder_bar(
        &self,
        lib: &Library,
        from: &Folder,
        target: &Folder,
        after: bool,
        order: &mut Vec<Folder>,
    ) -> bool {
        let visible = self.bar_order(lib);
        if from == target || !visible.contains(from) || !visible.contains(target) {
            return false;
        }
        insert_on_bar(visible, from, from.clone(), Some(target), after, order);
        true
    }
}
pub fn insert_on_bar(
    mut visible: Vec<Folder>,
    from: &Folder,
    moved: Folder,
    target: Option<&Folder>,
    after: bool,
    order: &mut Vec<Folder>,
) {
    visible.retain(|p| p != from && p != &moved);
    let at = target
        .and_then(|t| visible.iter().position(|p| p == t))
        .map_or(visible.len(), |i| i + usize::from(after));
    visible.insert(at, moved);
    let on_bar: HashSet<_> = visible.iter().collect();
    order.retain(|p| !on_bar.contains(p));
    order.extend(visible);
}
pub fn read_order(path: &std::path::Path) -> Vec<Folder> {
    std::fs::read(path.with_file_name("toolbar-order.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nested_drop_preserves_imported_bar_order_on_disk() -> crate::Result<()> {
        let p = |s: &str| s.split('/').map(String::from).collect::<Folder>();
        let mut lib = Library::default();
        lib.folders = vec![p("toolbar/A/Kid/Leaf"), p("toolbar/B"), p("Loose")];
        lib.rebuild_paths();
        let mut order = vec![p("toolbar/B"), p("Loose"), p("toolbar/A")];
        let mut index = Index::new(&lib);
        index.apply_order(&lib, &order);
        let before = index.bar_order(&lib);
        let source = p("toolbar/A/Kid");
        lib.drop_folder(source.clone(), p("toolbar"), None, false, &mut order)?;
        insert_on_bar(before, &source, p("toolbar/Kid"), None, false, &mut order);
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("library.json");
        std::fs::write(&file, serde_json::to_vec(&lib)?)?;
        std::fs::write(
            tmp.path().join("toolbar-order.json"),
            serde_json::to_vec(&order)?,
        )?;
        let (loaded, warning) = crate::load_library(tmp.path())?;
        assert!(warning.is_empty());
        let idx = Index::ordered(&loaded, &read_order(&file));
        assert_eq!(
            idx.bar_order(&loaded),
            [p("toolbar/B"), p("Loose"), p("toolbar/A"), p("toolbar/Kid")]
        );
        assert!(loaded.folders.contains(&p("toolbar/Kid/Leaf")));
        Ok(())
    }
    #[test]
    fn bookmark_editor_follows_only_a_unique_unchanged_entry() {
        let mut lib = Library::default();
        let mark = Bookmark { title: "One".into(), url: "https://one.test/".into(), folder: vec!["A".into()] };
        lib.marks = vec![Bookmark { folder: vec!["B".into()], ..mark.clone() }, mark.clone()];
        assert_eq!(Index::new(&lib).unchanged(&lib, &mark), Some(1));
        lib.marks.remove(0);
        assert_eq!(Index::new(&lib).unchanged(&lib, &mark), Some(0));
        lib.marks.push(mark.clone());
        assert_eq!(Index::new(&lib).unchanged(&lib, &mark), None);
        lib.marks.pop();
        lib.marks[0].title = "Updated".into();
        assert_eq!(Index::new(&lib).unchanged(&lib, &mark), None);
        lib.marks.clear();
        assert_eq!(Index::new(&lib).unchanged(&lib, &mark), None);
    }
    #[test]
    fn directory_pages_keep_ids_and_the_saved_folder_order() {
        let mut lib = Library::default();
        let path = |s: &str| s.split('/').map(String::from).collect::<Folder>();
        lib.folders = vec![path("toolbar/A"), path("toolbar/B"), path("Other")];
        for i in 0..103 {
            lib.marks.push(Bookmark {
                title: i.to_string(),
                url: format!("https://site.test/{i}"),
                folder: if i % 2 == 0 {
                    vec![]
                } else {
                    path("toolbar/B")
                },
            });
        }
        lib.rebuild_paths();
        let mut index = Index::new(&lib);
        let mut order = vec![path("toolbar/B"), path("toolbar/A")];
        index.apply_order(&lib, &order);
        let (rows, more, roots) = index.page(&lib, &vec![], 0);
        assert!(more);
        assert_eq!(rows[49].0, 98);
        assert_eq!(roots.len(), 2);
        let (rows, more, _) = index.page(&lib, &path("toolbar/B"), 1);
        assert!(!more);
        assert_eq!(rows[0].0, 101);
        assert!(index.page(&lib, &vec![], usize::MAX).0.is_empty());
        let (_, _, sub) = index.page(&lib, &path("toolbar"), 0);
        assert_eq!(lib.folders[sub[0]], path("toolbar/B"));
        assert!(index.reorder_bar(&lib, &path("Other"), &path("toolbar/A"), false, &mut order));
        index.apply_order(&lib, &order);
        let (_, _, bar, _) = index.catalog(&lib);
        assert_eq!(lib.folders[bar[1]], path("Other"));
    }
    #[test]
    fn native_catalog_preserves_order_children_and_duplicate_urls() {
        let path = |s: &str| s.split('/').map(String::from).collect::<Folder>();
        let mut lib = Library::default();
        for folder in ["Toolbar/B", "Toolbar/A/Docs", "menu", "Toolbar", "Other"] {
            lib.marks.push(Bookmark {
                folder: path(folder),
                title: folder.into(),
                url: "https://example.com/".into(),
            });
        }
        lib.rebuild_paths();
        let mut index = Index::new(&lib);
        index.apply_order(&lib, &[path("Toolbar/B"), path("Toolbar/A")]);
        let (paths, links, ids, default) = index.catalog(&lib);
        assert_eq!(paths[default.unwrap()], ["Toolbar"]);
        assert_eq!(
            ids.iter()
                .map(|&id| paths[id].last().unwrap().as_str())
                .collect::<Vec<_>>(),
            ["B", "A", "Other"]
        );
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].title, "Toolbar");
        let (rows, children) = index.menu(&lib, &path("Toolbar/A"));
        assert!(rows.is_empty());
        assert_eq!(paths[children[0]], ["Toolbar", "A", "Docs"]);
        assert_eq!(index.menu(&lib, &path("Toolbar/B")).0[0].title, "Toolbar/B");
        assert_eq!(index.find(&lib, "https://example.com/").unwrap().0, 0);
        assert!(index.find(&lib, "https://example.org/").is_none());
        lib.marks.clear();
        let empty = Index::new(&lib);
        assert!(empty.find(&lib, "https://example.com/").is_none());
    }
}
