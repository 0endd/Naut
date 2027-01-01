//! Single owner of ordered profile writes. Edits publish immutable snapshots,
//! so neither JSON serialization nor filesystem operations block the event loop.
use crate::{Folder, Library, Result, history::SearchIndex, icons, save_json};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, OnceLock, mpsc},
    thread,
    time::{Duration, Instant},
};

pub type Index = Arc<OnceLock<SearchIndex>>;
type Sites = Arc<HashSet<String>>;

enum Job {
    Library(Arc<Library>, Index, bool),
    Order(Vec<Folder>),
    Icons(Sites, HashSet<String>),
    Finish,
}

pub struct Writer {
    tx: mpsc::Sender<Job>,
    handle: Option<thread::JoinHandle<std::result::Result<(), String>>>,
}

impl Writer {
    pub fn new(
        path: PathBuf,
        icons: icons::SharedIcons,
        private: bool,
        warn: impl Fn(String) + Send + 'static,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("naut-library".into())
            .spawn(move || {
                let cache = (!private).then(|| path.with_file_name("bookmark-search.dpapi"));
                let mut library = None;
                let mut order = None;
                let mut sites = None;
                let mut icon_deadline: Option<Instant> = None;
                let mut last_icons = None;
                let mut retry = None;
                let mut last_error = None;
                let mut done = false;
                while !done {
                    let deadline = retry.or(icon_deadline);
                    let mut job = match deadline {
                        Some(at) => {
                            match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                                Ok(j) => Some(j),
                                Err(mpsc::RecvTimeoutError::Timeout) => None,
                                Err(_) => Some(Job::Finish),
                            }
                        }
                        None => Some(rx.recv().unwrap_or(Job::Finish)),
                    };
                    // Fold a burst of drags into the last complete snapshot.
                    while let Some(next) = job {
                        match next {
                            Job::Library(lib, index, save) => library = Some((lib, index, save)),
                            Job::Order(list) => order = Some(list),
                            Job::Icons(marks, shortcuts) => {
                                sites = Some((marks, shortcuts));
                                icon_deadline.get_or_insert_with(|| {
                                    Instant::now() + Duration::from_millis(700)
                                });
                            }
                            Job::Finish => {
                                done = true;
                                break;
                            }
                        }
                        job = rx.try_recv().ok();
                    }
                    let result = (|| -> Result<()> {
                        if let Some((lib, index, save)) = &library {
                            if *save {
                                save_json(&path, &**lib, false)?;
                            }
                            let built = SearchIndex::load(lib, cache.as_deref());
                            let _ = index.set(built);
                            library = None;
                        }
                        if let Some(list) = &order {
                            save_json(&path.with_file_name("toolbar-order.json"), list, false)?;
                            order = None;
                        }
                        if let Some((marks, shortcuts)) = &sites
                            && (done || icon_deadline.is_some_and(|at| at <= Instant::now()))
                        {
                            icons::save_changed(
                                &path.with_file_name(icons::FILE),
                                &icons,
                                marks,
                                shortcuts,
                                &mut last_icons,
                            )?;
                            sites = None;
                            icon_deadline = None;
                        }
                        Ok(())
                    })();
                    match result {
                        Ok(()) => {
                            retry = None;
                            last_error = None;
                        }
                        Err(error) => {
                            let message = format!("Could not save bookmarks or icons. {error}");
                            if done {
                                return Err(message);
                            }
                            if last_error.as_ref() != Some(&message) {
                                warn(message.clone());
                                last_error = Some(message);
                            }
                            // Keep failed snapshots pending until recovery or a newer edit.
                            retry = Some(Instant::now() + Duration::from_secs(3));
                        }
                    }
                }
                Ok(())
            })?;
        Ok(Self {
            tx,
            handle: Some(handle),
        })
    }
    fn enqueue(&self, job: Job) -> Result<()> {
        self.tx
            .send(job)
            .map_err(|_| "Bookmark writer stopped.".into())
    }
    pub fn library(&self, library: &Arc<Library>, save: bool) -> Result<Index> {
        let index = Index::default();
        self.enqueue(Job::Library(library.clone(), index.clone(), save))?;
        Ok(index)
    }
    pub fn order(&self, list: &[Folder]) -> Result<()> {
        self.enqueue(Job::Order(list.to_owned()))
    }
    pub fn icons(&self, marks: &Sites, shortcuts: &HashSet<String>) -> Result<()> {
        self.enqueue(Job::Icons(marks.clone(), shortcuts.clone()))
    }
    pub fn finish(&mut self) -> Result<()> {
        if let Some(handle) = self.handle.take() {
            let _ = self.tx.send(Job::Finish);
            handle.join().map_err(|_| "Bookmark writer stopped.")??;
        }
        Ok(())
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rapid_edits_flush_the_last_complete_snapshot_and_only_saved_icons() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("library.json");
        let icons = icons::SharedIcons::default();
        let mut writer = Writer::new(path.clone(), icons.clone(), false, |_| {})?;
        let origins = Arc::new(HashSet::from(["https://keep.invalid".to_owned()]));
        for i in 0..50 {
            let list = vec![vec![i.to_string()]];
            let lib = Library {
                folders: list.clone(),
                ..Default::default()
            };
            writer.library(&Arc::new(lib), true)?;
            writer.order(&list)?;
            icons
                .write()
                .unwrap()
                .insert("https://keep.invalid".into(), i.to_string());
            icons
                .write()
                .unwrap()
                .insert("https://other.invalid".into(), "omitted".into());
            writer.icons(&origins, &HashSet::new())?;
        }
        writer.finish()?;
        let lib: Library = serde_json::from_slice(&std::fs::read(&path)?)?;
        assert_eq!(lib.folders, vec![vec!["49"]]);
        assert_eq!(crate::bookmarks::read_order(&path), lib.folders);
        let saved = icons::load(&path.with_file_name(icons::FILE));
        assert_eq!(saved.len(), 1);
        assert_eq!(saved["https://keep.invalid"], "49");
        Ok(())
    }

    #[test]
    fn failed_write_is_reported_and_retried_on_close() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("missing").join("library.json");
        let (tx, rx) = mpsc::channel();
        let mut writer = Writer::new(path.clone(), Default::default(), true, move |e| {
            let _ = tx.send(e);
        })?;
        writer.library(&Arc::new(Library::default()), true)?;
        assert!(
            rx.recv_timeout(Duration::from_secs(5))?
                .contains("Could not save")
        );
        std::fs::create_dir(path.parent().unwrap())?;
        writer.finish()?;
        assert!(path.is_file());
        Ok(())
    }
}
