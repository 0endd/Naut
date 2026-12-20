use super::{Bookmark, Library, Result, privacy};
use std::collections::BTreeSet;
pub type Folder = Vec<String>;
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
}
#[cfg(test)]
mod tests {
    use super::*;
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
}
