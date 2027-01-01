use super::{Bookmark, Library, Result, privacy};
use std::collections::BTreeSet;
pub type Folder = Vec<String>;
/// Follow a renamed or moved folder in a saved order. Returns whether it changed.
pub fn rename_in_order(order: &mut [Folder], old: &Folder, new: &Folder) -> bool {
    let mut changed = false;
    for path in order {
        if old != new && path.starts_with(old) {
            path.splice(..old.len(), new.iter().cloned());
            changed = true;
        }
    }
    changed
}
impl Library {
    pub fn rebuild_paths(&mut self) {
        let mut paths = BTreeSet::new();
        for folder in self
            .folders
            .iter()
            .chain(self.marks.iter().map(|m| &m.folder))
        {
            for i in (1..=folder.len()).rev() {
                if !paths.insert(folder[..i].to_vec()) {
                    break;
                }
            }
        }
        self.folders = paths.into_iter().collect();
    }
    fn valid_parent(&self, folder: &Folder) -> bool {
        folder.is_empty() || self.folders.contains(folder)
    }
    pub fn folder_change(
        &mut self,
        old: Option<Folder>,
        mut dest: Folder,
        name: &str,
    ) -> Result<()> {
        if !self.valid_parent(&dest) {
            return Err("Select an existing parent folder.".into());
        }
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 120 || dest.len() >= 40 {
            return Err("Use a folder name of 1 to 120 characters and at most 40 levels.".into());
        }
        if let Some(path) = &old
            && (path.is_empty() || !self.folders.contains(path) || dest.starts_with(path))
        {
            return Err("Choose a parent outside this folder.".into());
        }
        dest.push(name.into());
        if old.as_ref() == Some(&dest) {
            return Ok(());
        }
        if self.folders.contains(&dest) {
            return Err("That folder name is already in use here.".into());
        }
        if let Some(old) = old {
            if dest.len() > old.len()
                && self
                    .folders
                    .iter()
                    .any(|p| p.starts_with(&old) && p.len() - old.len() + dest.len() > 40)
            {
                return Err("This move would put subfolders more than 40 levels deep.".into());
            }
            for path in self
                .folders
                .iter_mut()
                .chain(self.marks.iter_mut().map(|m| &mut m.folder))
            {
                if path.starts_with(&old) {
                    path.splice(..old.len(), dest.iter().cloned());
                }
            }
        } else {
            self.folders.push(dest)
        }
        Ok(())
    }
    pub fn remove_folder(&mut self, path: &Folder) -> Result<()> {
        if path.is_empty() || !self.folders.contains(path) {
            return Err("Select an existing folder.".into());
        }
        self.marks.retain(|m| !m.folder.starts_with(path));
        self.folders.retain(|f| !f.starts_with(path));
        Ok(())
    }
    pub fn edit_mark(&mut self, index: Option<usize>, mut mark: Bookmark) -> Result<()> {
        if !self.valid_parent(&mark.folder) || !privacy::is_web(&mark.url) {
            return Err("Use a valid HTTP or HTTPS address and an existing folder.".into());
        }
        mark.url = url::Url::parse(&mark.url)?.into();
        mark.title = mark.title.trim().chars().take(240).collect();
        if self
            .marks
            .iter()
            .enumerate()
            .any(|(i, m)| Some(i) != index && m.url == mark.url && m.folder == mark.folder)
        {
            return Err("That address is already in this folder.".into());
        }
        if let Some(i) = index {
            *self.marks.get_mut(i).ok_or("Bookmark no longer exists.")? = mark;
        } else {
            self.marks.push(mark);
        }
        Ok(())
    }
    pub fn drop_bookmark(&mut self, req: crate::bookmark_drop::Plan) -> Result<()> {
        let target = req.target_url.as_deref().zip(req.target_folder.as_ref());
        if !req.group {
            return self.move_mark(&req.url, &req.from, req.dest, target, req.after);
        }
        let (url, parent) = target
            .filter(|(_, path)| **path == req.dest)
            .ok_or("Select a bookmark to group with.")?;
        if req.url == url {
            return Err("Choose two different bookmark addresses.".into());
        }
        let find = |link: &str, path: &Folder| {
            self.marks
                .iter()
                .position(|m| m.url == link && &m.folder == path)
        };
        let source = find(&req.url, &req.from).ok_or("Dragged bookmark no longer exists.")?;
        let dest = find(url, parent).ok_or("Target bookmark no longer exists.")?;

        // Keep both links under the target's parent. Never merge with a folder
        // that happens to have the default name, including imported folders.
        let siblings: BTreeSet<&str> = self
            .folders
            .iter()
            .filter(|p| p.len() == parent.len() + 1 && p.starts_with(parent))
            .map(|p| p[parent.len()].as_str())
            .collect();
        let mut name = "New folder".to_string();
        let mut n = 2;
        while siblings.contains(name.as_str()) {
            name = format!("New folder ({n})");
            n += 1;
        }
        self.folder_change(None, parent.clone(), &name)?;
        let mut path = req.dest;
        path.push(name);
        // Target first, dragged bookmark second, without reordering other links.
        let mut moved = self.marks.remove(source);
        let dest = dest - usize::from(source < dest);
        self.marks[dest].folder = path.clone();
        moved.folder = path;
        self.marks.insert(dest + 1, moved);
        Ok(())
    }
    pub fn move_mark(
        &mut self,
        url: &str,
        from_folder: &Folder,
        dest_folder: Folder,
        target: Option<(&str, &Folder)>,
        after: bool,
    ) -> Result<()> {
        if !self.valid_parent(&dest_folder) {
            return Err("Select an existing destination folder.".into());
        }
        let src_idx = self
            .marks
            .iter()
            .position(|m| m.url == url && &m.folder == from_folder)
            .ok_or("Bookmark no longer exists.")?;
        if let Some((t_url, t_folder)) = target
            && t_url == url
            && t_folder == from_folder
            && from_folder == &dest_folder
        {
            return Ok(());
        }
        if from_folder != &dest_folder
            && self
                .marks
                .iter()
                .enumerate()
                .any(|(i, m)| i != src_idx && m.url == url && m.folder == dest_folder)
        {
            return Err("That address is already in this folder.".into());
        }
        let mut mark = self.marks.remove(src_idx);
        mark.folder = dest_folder.clone();
        let insert_at = if let Some((t_url, t_folder)) = target
            && let Some(t_idx) = self
                .marks
                .iter()
                .position(|m| m.url == t_url && &m.folder == t_folder)
        {
            t_idx + usize::from(after)
        } else if let Some(last) = self.marks.iter().rposition(|m| m.folder == dest_folder) {
            last + 1
        } else {
            self.marks.len()
        };
        self.marks.insert(insert_at.min(self.marks.len()), mark);
        Ok(())
    }
    pub fn move_folder(&mut self, source: Folder, dest_parent: Folder) -> Result<Folder> {
        if !self.folders.contains(&source) || !self.valid_parent(&dest_parent) {
            return Err("The folder or destination no longer exists.".into());
        }
        let name = source
            .last()
            .cloned()
            .ok_or("Cannot move the root folder.")?;
        let current_parent = &source[..source.len() - 1];
        if current_parent == dest_parent.as_slice() {
            return Ok(source);
        }
        self.folder_change(Some(source), dest_parent.clone(), &name)?;
        let mut next = dest_parent;
        next.push(name);
        Ok(next)
    }

    pub fn drop_folder(
        &mut self,
        source: Folder,
        parent: Folder,
        target: Option<&Folder>,
        after: bool,
        order: &mut Vec<Folder>,
    ) -> Result<()> {
        if let Some(t) = target
            && (t == &source
                || t.len() != parent.len() + 1
                || !t.starts_with(&parent)
                || !self.folders.contains(t))
        {
            return Err("Choose an existing neighbouring folder.".into());
        }
        let moved = self.move_folder(source.clone(), parent.clone())?;
        rename_in_order(order, &source, &moved);
        self.rebuild_paths();
        let adjacent = |p: &Folder| p.len() == parent.len() + 1 && p.starts_with(&parent);
        let mut seen = BTreeSet::new();
        let mut siblings = Vec::new();
        for path in order.iter().chain(&self.folders) {
            if adjacent(path)
                && *path != moved
                && self.folders.binary_search(path).is_ok()
                && seen.insert(path)
            {
                siblings.push(path.clone());
            }
        }
        let at = target
            .and_then(|t| siblings.iter().position(|p| p == t))
            .map(|i| i + usize::from(after))
            .unwrap_or(siblings.len());
        siblings.insert(at, moved);
        order.retain(|p| !adjacent(p) && self.folders.binary_search(p).is_ok());
        order.extend(siblings);
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn folder_drag_preserves_children_and_rejects_invalid_moves() -> Result<()> {
        let p = |s: &str| s.split('/').map(String::from).collect::<Folder>();
        let mut lib = Library::default();
        lib.folders = vec![p("A/Kid/Leaf"), p("B"), p("C/Kid"), vec!["x".into(); 39]];
        lib.marks.push(Bookmark {
            folder: p("A/Kid/Leaf"),
            title: "A bookmark".into(),
            url: "https://site.test/".into(),
        });
        lib.rebuild_paths();
        let mut order = vec![p("A/Kid/Leaf")];
        let before = serde_json::to_vec(&lib)?;
        for parent in [p("A/Kid/Leaf"), p("C"), p("Missing"), vec!["x".into(); 39]] {
            assert!(
                lib.drop_folder(p("A/Kid"), parent, None, false, &mut order)
                    .is_err()
            );
            assert_eq!(before, serde_json::to_vec(&lib)?);
        }
        lib.drop_folder(p("A/Kid"), p("B"), None, false, &mut order)?;
        assert!(order.contains(&p("B/Kid/Leaf")));
        assert_eq!(lib.marks[0].folder, p("B/Kid/Leaf"));
        lib.drop_folder(p("B/Kid"), vec![], Some(&p("A")), true, &mut order)?;
        let mut idx = crate::bookmarks::Index::new(&lib);
        idx.apply_order(&lib, &order);
        let (_, _, ids) = idx.page(&lib, &vec![], 0);
        assert_eq!(lib.folders[ids[1]], p("Kid"));
        assert_eq!(lib.marks[0].folder, p("Kid/Leaf"));
        assert!(lib.folders.contains(&p("B")));
        Ok(())
    }
    #[test]
    fn renamed_folder_keeps_its_place() {
        let path = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Folder>();
        let mut order = vec![
            path(&["B"]),
            path(&["A"]),
            path(&["A", "Sub"]),
            path(&["Ab"]),
        ];
        assert!(!rename_in_order(&mut order, &path(&["A"]), &path(&["A"])));
        assert!(rename_in_order(&mut order, &path(&["A"]), &path(&["C"])));
        assert_eq!(
            order,
            [
                path(&["B"]),
                path(&["C"]),
                path(&["C", "Sub"]),
                path(&["Ab"])
            ]
        );
    }
    #[test]
    fn move_nested() {
        let mut l = Library::default();
        l.folder_change(None, vec![], "Music").unwrap();
        let path = vec!["Music".to_owned()];
        l.folder_change(None, path.clone(), "Live").unwrap();
        l.edit_mark(
            None,
            Bookmark {
                title: "Jam".into(),
                url: "https://example.com".into(),
                folder: vec!["Music".into(), "Live".into()],
            },
        )
        .unwrap();
        assert!(
            l.folder_change(Some(path.clone()), path.clone(), "Impossible")
                .is_err()
        );
        l.folder_change(Some(path), vec![], "Songs").unwrap();
        assert_eq!(l.marks[0].folder, ["Songs", "Live"]);
    }
    #[test]
    fn delete_tree_keeps_siblings_and_duplicate_links_elsewhere() -> Result<()> {
        let mut lib = Library::default();
        for names in [vec!["A"], vec!["A", "B"], vec!["A", "B", "C"], vec!["A", "BB"], vec!["B"]] {
            lib.marks.push(Bookmark {
                folder: names.into_iter().map(String::from).collect(),
                title: "Link".into(),
                url: "https://example.org/".into(),
            });
        }
        lib.folders.push(vec!["A".into(), "B".into(), "Empty".into()]);
        lib.rebuild_paths();
        assert!(lib.remove_folder(&vec![]).is_err());
        assert!(lib.remove_folder(&vec!["Missing".into()]).is_err());
        let path = vec!["A".into(), "B".into()];
        lib.remove_folder(&path)?;
        lib.rebuild_paths();
        assert_eq!(lib.marks.len(), 3);
        assert_eq!(lib.folders.len(), 3);
        assert!(!lib.folders.iter().any(|f| f.starts_with(&path)));
        assert_eq!(lib.marks[1].folder, ["A", "BB"]);
        Ok(())
    }
    #[test]
    fn grouped_drop_round_trips_and_preserves_siblings() -> Result<()> {
        let mut lib = Library::default();
        for (name, parent) in [("one", "Other"), ("two", "Work"), ("three", "Work")] {
            lib.marks.push(Bookmark {
                title: name.to_string(),
                url: format!("https://{name}.example/"),
                folder: vec![parent.into()],
            });
        }
        lib.folders.push(vec!["Work".into(), "New folder".into()]);
        lib.rebuild_paths();
        let msg = serde_json::json!({"url":"https://one.example/", "from":["Other"],
            "dest":["Work"],"targetFolder":["Work"],"targetUrl":"https://two.example/","group":true});
        lib.drop_bookmark(serde_json::from_value(msg)?)?;
        lib.rebuild_paths();
        let temp = tempfile::tempdir()?;
        std::fs::write(temp.path().join("library.json"), serde_json::to_vec(&lib)?)?;
        let (loaded, warning) = crate::load_library(temp.path())?;
        assert!(warning.is_empty());
        let index = crate::bookmarks::Index::new(&loaded);
        let (rows, _) = index.menu(&loaded, &vec!["Work".into(), "New folder (2)".into()]);
        assert_eq!(
            rows.iter().map(|b| b.title.as_str()).collect::<Vec<_>>(),
            ["two", "one"]
        );
        let (siblings, children) = index.menu(&loaded, &vec!["Work".into()]);
        assert_eq!(children.len(), 2);
        assert_eq!(siblings[0].title, "three");
        assert_eq!(loaded.marks.len(), 3);
        Ok(())
    }
    #[test]
    fn invalid_group_does_not_move_either_link() {
        let mut lib = Library::default();
        let deep = vec![String::from("nested"); 40];
        for (url, folder) in [
            ("https://a.test/", vec![]),
            ("https://b.test/", deep.clone()),
        ] {
            lib.marks.push(Bookmark {
                title: url.into(),
                url: url.into(),
                folder,
            });
        }
        lib.rebuild_paths();
        let before = serde_json::to_vec(&lib).unwrap();
        for (link, parent) in [
            ("https://a.test/", vec![]),
            ("https://gone.test/", vec![]),
            ("https://b.test/", deep),
        ] {
            let msg = serde_json::json!({"url":"https://a.test/", "from":[], "dest":parent,
                "targetFolder":parent, "targetUrl":link, "group":true});
            assert!(lib.drop_bookmark(serde_json::from_value(msg).unwrap()).is_err());
            assert_eq!(serde_json::to_vec(&lib).unwrap(), before);
        }
    }
    #[test]
    fn drag_reorder_and_move_marks_into_folders() {
        let mut l = Library::default();
        l.folder_change(None, vec![], "Work").unwrap();
        l.folder_change(None, vec!["Work".into()], "Sub").unwrap();
        for (title, url) in [
            ("One", "https://one.example/"),
            ("Two", "https://two.example/"),
            ("Three", "https://three.example/"),
        ] {
            l.edit_mark(
                None,
                Bookmark {
                    title: title.into(),
                    url: url.into(),
                    folder: vec![],
                },
            )
            .unwrap();
        }
        // Reorder Three before One on root toolbar
        l.move_mark(
            "https://three.example/",
            &vec![],
            vec![],
            Some(("https://one.example/", &vec![])),
            false,
        )
        .unwrap();
        assert_eq!(
            l.marks.iter().map(|m| m.title.as_str()).collect::<Vec<_>>(),
            ["Three", "One", "Two"]
        );
        // Move One into Work folder, then move Two into Work before One
        l.move_mark(
            "https://one.example/",
            &vec![],
            vec!["Work".into()],
            None,
            false,
        )
        .unwrap();
        l.move_mark(
            "https://two.example/",
            &vec![],
            vec!["Work".into()],
            Some(("https://one.example/", &vec!["Work".into()])),
            false,
        )
        .unwrap();
        let in_work: Vec<&str> = l
            .marks
            .iter()
            .filter(|m| m.folder == ["Work"])
            .map(|m| m.title.as_str())
            .collect();
        assert_eq!(in_work, ["Two", "One"]);
        // Move folder Sub to root
        let moved = l
            .move_folder(vec!["Work".into(), "Sub".into()], vec![])
            .unwrap();
        assert_eq!(moved, ["Sub"]);
    }
}
