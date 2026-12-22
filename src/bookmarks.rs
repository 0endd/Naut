//! Derived indices only. The library remains the single owner of names and URLs.
//! Rebuild after the sorted folder paths change, never for a tab title update.
use super::{Bookmark, Folder, Library};
use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

pub struct Index {
    by_url: Vec<usize>,
    origins: OnceCell<HashSet<String>>,
    by_folder: Vec<Vec<usize>>,
    children: Vec<Vec<usize>>,
    roots: Vec<usize>,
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
        let mut children = vec![vec![]; paths.len()];
        for (id, path) in paths.iter().enumerate() {
            let Some((name, parent)) = path.split_last() else {
                continue;
            };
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
        for (id, mark) in lib.marks.iter().enumerate() {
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
            toolbar_links,
            default_folder,
        }
    }

    // Build once, on the first icon change. A music site can update its icon on each track.
    pub fn origins(&self, lib: &Library) -> &HashSet<String> {
        self.origins.get_or_init(|| {
            lib.marks
                .iter()
                .filter_map(|m| crate::icons::origin(&m.url))
                .collect()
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

    pub fn menu_ordered<'a>(
        &'a self,
        lib: &'a Library,
        folder: &Folder,
        order: &[Folder],
    ) -> (Vec<&'a Bookmark>, Vec<usize>) {
        let (links, raw_children) = self.menu(lib, folder);
        let mut children = raw_children.to_vec();
        if !order.is_empty() && children.len() > 1 {
            let priority: HashMap<_, _> = order
                .iter()
                .enumerate()
                .rev()
                .map(|(i, path)| (path, i))
                .collect();
            children.sort_by_key(|&id| {
                priority
                    .get(&lib.folders[id])
                    .copied()
                    .unwrap_or(usize::MAX)
            });
        }
        (links, children)
    }

    pub fn catalog<'a>(
        &self,
        lib: &'a Library,
        order: &[Folder],
    ) -> (&'a [Folder], Vec<&'a Bookmark>, Vec<usize>, Option<usize>) {
        let mut visible = self.roots.clone();
        if !order.is_empty() {
            let priority: HashMap<_, _> = order
                .iter()
                .enumerate()
                .rev()
                .map(|(i, path)| (path, i))
                .collect();
            visible.sort_by_key(|&id| {
                priority
                    .get(&lib.folders[id])
                    .copied()
                    .unwrap_or(usize::MAX)
            });
        }
        let links = self.toolbar_links.iter().map(|&i| &lib.marks[i]).collect();
        (&lib.folders, links, visible, self.default_folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let index = Index::new(&lib);
        let (paths, links, ids, default) =
            index.catalog(&lib, &[path("Toolbar/B"), path("Toolbar/A")]);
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
