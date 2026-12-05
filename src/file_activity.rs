use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

struct Entry {
    id: String,
    message: String,
    active: bool,
    failed: bool,
    path: Option<PathBuf>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_activity_keeps_pending_and_finished_entries_until_dismissal() {
        let mut activity = FileActivities::default();
        let id = activity.next_id();
        activity.set(id.clone(), "Saving…".into(), true, false, None);
        activity.dismiss(&id);
        assert!(activity.contains(&id));
        let path = PathBuf::from("/private/a/backup.zip");
        activity.set(
            id.clone(),
            "Saved backup.zip".into(),
            false,
            false,
            Some(path.clone()),
        );
        assert_eq!(activity.path(&id), Some(path));
        let script = activity.render_script("", false);
        assert!(script.contains("Saved backup.zip"));
        assert!(script.contains("\"can_reveal\":true"));
        assert!(!script.contains("/private/a/"));
        activity.dismiss(&id);
        assert!(!activity.contains(&id));
    }

    #[test]
    fn simultaneous_downloads_reserve_distinct_names_and_group_mixed_outcomes() {
        let mut activity = FileActivities::default();
        let url = "http://example.invalid/media";
        let source = std::env::temp_dir().join(format!(
            "archivewiki-activity-test-{}.zip",
            std::process::id()
        ));
        let mut first = source.clone();
        let mut second = source;
        activity.download_started(url.into(), &mut first);
        activity.download_started(url.into(), &mut second);
        assert_ne!(first, second);
        assert!(activity.download_finished(url, None, false).is_none());
        let result = activity.download_finished(url, None, true).unwrap();
        assert!(result.contains("Saved 1 of 2 downloads"));
        assert!(activity.path("1").is_none());
    }
}

struct DownloadBatch {
    id: String,
    paths: Vec<PathBuf>,
    finished: usize,
    failed: usize,
}

#[derive(Default)]
pub struct FileActivities {
    entries: Vec<Entry>,
    next_id: usize,
    downloads: HashMap<String, DownloadBatch>,
}

pub fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

impl FileActivities {
    pub fn next_id(&mut self) -> String {
        self.next_id += 1;
        self.next_id.to_string()
    }

    pub fn set(
        &mut self,
        id: String,
        message: String,
        active: bool,
        failed: bool,
        path: Option<PathBuf>,
    ) -> String {
        let entry = Entry {
            id,
            message: message.clone(),
            active,
            failed,
            path,
        };
        if let Some(old) = self.entries.iter_mut().find(|old| old.id == entry.id) {
            *old = entry;
        } else {
            self.entries.insert(0, entry);
        }
        message
    }

    pub fn dismiss(&mut self, id: &str) {
        self.entries.retain(|entry| entry.id != id || entry.active);
    }

    pub fn contains(&self, id: &str) -> bool {
        self.entries.iter().any(|entry| entry.id == id)
    }

    pub fn path(&self, id: &str) -> Option<PathBuf> {
        self.entries
            .iter()
            .find(|entry| entry.id == id && !entry.active)?
            .path
            .clone()
    }

    pub fn mark_reveal_failed(&mut self, id: &str) -> Option<String> {
        let item = self.entries.iter_mut().find(|entry| entry.id == id)?;
        let message = " Finder couldn't show the saved file. Check where it was saved.";
        item.message.push_str(message);
        item.path = None;
        Some(item.message.clone())
    }

    pub fn render_script(&self, announcement: &str, restoring: bool) -> String {
        let rows = self
            .entries
            .iter()
            .map(|entry| {
                serde_json::json!({
                    "id": entry.id, "message": entry.message, "active": entry.active,
                    "failed": entry.failed, "can_reveal": entry.path.is_some()
                })
            })
            .collect::<Vec<_>>();
        let rows = serde_json::Value::Array(rows);
        let announcement = serde_json::to_string(announcement)
            .expect("file activity announcement is serializable");
        format!("window.archivewikiRenderFileActivity?.({rows}, {announcement}, {restoring})")
    }

    pub fn download_started(&mut self, url: String, path: &mut PathBuf) -> String {
        let stem = path.file_stem().unwrap_or_default().to_os_string();
        let ext = path.extension().map(|extension| extension.to_os_string());
        let mut suffix = 2;
        while path.exists()
            || self
                .downloads
                .values()
                .any(|batch| batch.paths.contains(path))
        {
            let mut name = stem.clone();
            name.push(format!(" ({suffix})"));
            if let Some(ext) = &ext {
                name.push(".");
                name.push(ext);
            }
            path.set_file_name(name);
            suffix += 1;
        }
        let id = self
            .downloads
            .get(&url)
            .map(|batch| batch.id.clone())
            .unwrap_or_else(|| self.next_id());
        let batch = self.downloads.entry(url).or_insert_with(|| DownloadBatch {
            id: id.clone(),
            paths: Vec::new(),
            finished: 0,
            failed: 0,
        });
        batch.paths.push(path.clone());
        let message = if batch.paths.len() == 1 {
            format!("Downloading “{}”…", filename(path))
        } else {
            format!(
                "Downloading {} copies of “{}”…",
                batch.paths.len(),
                filename(&batch.paths[0])
            )
        };
        self.set(id, message, true, false, None)
    }

    pub fn download_finished(
        &mut self,
        url: &str,
        path: Option<PathBuf>,
        success: bool,
    ) -> Option<String> {
        let Some(batch) = self.downloads.get_mut(url) else {
            let id = self.next_id();
            let message = if success {
                "Download saved."
            } else {
                "The download couldn't be saved. Try downloading the file again."
            };
            return Some(self.set(
                id,
                message.into(),
                false,
                !success,
                path.filter(|path| success && path.is_file()),
            ));
        };
        batch.finished += 1;
        batch.failed += usize::from(!success);
        if batch.finished < batch.paths.len() {
            return None;
        }
        // macOS reports the original URL on completion without a destination or download identifier.
        // Group simultaneous downloads of the same URL so mixed outcomes never reveal the wrong copy.
        let batch = self
            .downloads
            .remove(url)
            .expect("the completed download batch exists");
        let name = filename(&batch.paths[0]);
        let count = batch.paths.len();
        let path = if batch.failed == 0 {
            if count == 1 {
                path.or_else(|| batch.paths.into_iter().next())
                    .filter(|path| path.is_file())
            } else {
                batch.paths[0]
                    .parent()
                    .filter(|folder| folder.is_dir())
                    .map(Path::to_path_buf)
            }
        } else {
            None
        };
        let message = match (count, batch.failed) {
            (1, 0) => format!("Download saved as “{name}”."),
            (1, _) => format!("“{name}” couldn't be downloaded. Try downloading it again."),
            (_, 0) => format!("Saved {count} downloads of “{name}”."),
            (_, failed) if failed == count => format!("No copies of “{name}” could be downloaded. Try downloading the file again."),
            (_, failed) => format!("Saved {} of {count} downloads of “{name}”. Check Downloads for the copies that finished.", count - failed),
        };
        Some(self.set(batch.id, message, false, batch.failed != 0, path))
    }
}
