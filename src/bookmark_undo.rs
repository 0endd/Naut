//! Session-only, shared across windows. Keep the deleted entries, never a
//! copy of the library or a snapshot that might overwrite later edits.
use super::*;
use std::collections::{HashSet, VecDeque};

#[derive(Default)]
pub struct Undo(VecDeque<Deletion>);

pub struct Deletion {
    token: u64,
    marks: Vec<(usize, Bookmark)>,
    folders: Vec<Folder>,
    order: Vec<(usize, Folder)>,
}
impl Deletion {
    pub fn mark(index: usize, mark: Bookmark) -> Self {
        Self {
            token: 0,
            marks: vec![(index, mark)],
            folders: vec![],
            order: vec![],
        }
    }
    pub fn folder(lib: &Library, order: &[Folder], path: &Folder) -> Self {
        Self {
            token: 0,
            marks: lib
                .marks
                .iter()
                .enumerate()
                .filter(|(_, m)| m.folder.starts_with(path))
                .map(|(i, m)| (i, m.clone()))
                .collect(),
            folders: lib
                .folders
                .iter()
                .filter(|p| p.starts_with(path))
                .cloned()
                .collect(),
            order: order
                .iter()
                .enumerate()
                .filter(|(_, p)| p.starts_with(path))
                .map(|(i, p)| (i, p.clone()))
                .collect(),
        }
    }
    fn message(&self) -> &'static str {
        if self.folders.is_empty() {
            "Bookmark deleted"
        } else {
            "Folder deleted"
        }
    }
    fn restore(&self, lib: &mut Library, order: &mut Vec<Folder>) {
        let existing: HashSet<_> = lib.marks.iter().map(|m| (&m.folder, &m.url)).collect();
        let missing = self
            .marks
            .iter()
            .filter(|(_, m)| !existing.contains(&(&m.folder, &m.url)))
            .cloned()
            .collect::<Vec<_>>();
        reinsert(&mut lib.marks, missing);
        lib.folders.extend(self.folders.iter().cloned());
        lib.rebuild_paths();
        let known: HashSet<_> = order.iter().collect();
        let missing = self
            .order
            .iter()
            .filter(|(_, p)| !known.contains(p))
            .cloned()
            .collect();
        reinsert(order, missing);
    }
}

fn reinsert<T>(items: &mut Vec<T>, deleted: Vec<(usize, T)>) {
    if deleted.is_empty() {
        return;
    }
    let mut result = Vec::with_capacity(items.len() + deleted.len());
    let mut current = std::mem::take(items).into_iter();
    for (at, value) in deleted {
        let count = at.saturating_sub(result.len());
        result.extend(current.by_ref().take(count));
        result.push(value);
    }
    result.extend(current);
    *items = result;
}

impl Undo {
    pub fn offer(&self) -> Option<(u64, &'static str)> {
        self.0.back().map(|d| (d.token, d.message()))
    }
    fn push(&mut self, mut deleted: Deletion, revision: u64) {
        deleted.token = revision;
        self.0.push_back(deleted);
        // Always allow undo of the most recent folder, even for a large import.
        while self.0.len() > 1
            && (self.0.len() > 16
                || self
                    .0
                    .iter()
                    .map(|d| d.marks.len() + d.folders.len())
                    .sum::<usize>()
                    > 4096)
        {
            self.0.pop_front();
        }
    }
}

impl Browser {
    pub fn remember_deletion(&mut self, deleted: Deletion) {
        self.warning = deleted.message().into();
        self.bookmark_undo.push(deleted, self.revision);
    }
    pub fn undo_deletion(&mut self, token: u64) -> Result<()> {
        let Some(deleted) = self.bookmark_undo.0.back().filter(|d| d.token == token) else {
            return Ok(());
        };
        let mut lib = (*self.library).clone();
        let mut order = self.folder_order.clone();
        deleted.restore(&mut lib, &mut order);
        self.store_library(lib)?;
        if self.folder_order != order {
            self.save_folder_order(&order)?;
        }
        self.bookmark_undo.0.pop_back();
        Ok(())
    }
}

#[test]
fn undo_restores_subtrees_order_and_empty_folders_without_losing_later_edits() -> Result<()> {
    let mut lib = Library::default();
    let root = vec!["Saved".to_owned()];
    let child = vec!["Saved".to_owned(), "Child".to_owned()];
    let empty = vec!["Saved".to_owned(), "Empty".to_owned()];
    lib.folders.push(empty.clone());
    for (i, folder) in [vec![], root.clone(), vec![], child.clone()]
        .into_iter()
        .enumerate()
    {
        lib.marks.push(Bookmark {
            title: i.to_string(),
            url: format!("https://example.org/{i}"),
            folder,
        });
    }
    lib.rebuild_paths();
    let mut order = vec![root.clone(), vec!["Other".into()], child.clone()];
    let snapshot = order.clone();
    let deleted = Deletion::folder(&lib, &order, &root);
    lib.remove_folder(&root)?;
    order.retain(|p| !p.starts_with(&root));
    lib.marks[0].title = "edited".into();
    deleted.restore(&mut lib, &mut order);
    deleted.restore(&mut lib, &mut order);
    assert_eq!(order, snapshot);
    assert!(lib.folders.contains(&empty));
    assert_eq!(
        lib.marks
            .iter()
            .map(|m| m.title.as_str())
            .collect::<Vec<_>>(),
        ["edited", "1", "2", "3"]
    );
    let single = Deletion::mark(2, lib.marks.remove(2));
    single.restore(&mut lib, &mut order);
    assert_eq!(lib.marks[2].title, "2");
    Ok(())
}
