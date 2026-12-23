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
    pub fn remove_empty(&mut self, path: Folder) -> Result<()> {
        if path.is_empty()
            || self
                .folders
                .iter()
                .any(|f| f != &path && f.starts_with(&path))
            || self.marks.iter().any(|m| m.folder.starts_with(&path))
        {
            return Err(
                "Move the bookmarks and subfolders out before deleting this folder.".into(),
            );
        }
        self.folders.retain(|f| f != &path);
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
        } else if let Some(last) = self
            .marks
            .iter()
            .rposition(|m| m.folder == dest_folder)
        {
            last + 1
        } else {
            self.marks.len()
        };
        self.marks.insert(insert_at.min(self.marks.len()), mark);
        Ok(())
    }
    pub fn move_folder(&mut self, source: Folder, dest_parent: Folder) -> Result<Folder> {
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
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renamed_folder_keeps_its_place() {
        let path = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Folder>();
        let mut order = vec![path(&["B"]), path(&["A"]), path(&["A", "Sub"]), path(&["Ab"])];
        assert!(!rename_in_order(&mut order, &path(&["A"]), &path(&["A"])));
        assert!(rename_in_order(&mut order, &path(&["A"]), &path(&["C"])));
        assert_eq!(
            order,
            [path(&["B"]), path(&["C"]), path(&["C", "Sub"]), path(&["Ab"])]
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
        assert!(l.remove_empty(path.clone()).is_err());
        l.folder_change(Some(path), vec![], "Songs").unwrap();
        assert_eq!(l.marks[0].folder, ["Songs", "Live"]);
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
        l.move_mark("https://one.example/", &vec![], vec!["Work".into()], None, false)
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
        let moved = l.move_folder(vec!["Work".into(), "Sub".into()], vec![]).unwrap();
        assert_eq!(moved, ["Sub"]);
    }
}
