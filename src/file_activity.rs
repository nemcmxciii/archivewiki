use anyhow::{bail, Context, Result};
use std::{
    collections::{HashMap, HashSet},
    fs, io,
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
        activity.download_started(url.into(), &mut first).unwrap();
        activity.download_started(url.into(), &mut second).unwrap();
        assert_ne!(first, second);
        assert!(activity.download_finished(url, None, false).is_none());
        let result = activity.download_finished(url, None, true).unwrap();
        assert!(result.contains("Saved 1 of 2 downloads"));
        assert!(activity.path("1").is_none());
    }

    #[test]
    fn download_allocator_avoids_dangling_symlinks_and_case_aliased_reservations() {
        let mut activity = FileActivities::default();
        let root = std::env::temp_dir().join(format!(
            "archivewiki-download-collisions-{}",
            crate::random_token()
        ));
        fs::create_dir(&root).unwrap();
        let original = root.join("Note.txt");
        let untouched = root.join("missing-target");
        std::os::unix::fs::symlink(&untouched, &original).unwrap();
        let mut first = original.clone();
        activity
            .download_started("http://example.invalid/a".into(), &mut first)
            .unwrap();
        assert_eq!(first, root.join("Note (2).txt"));
        let mut second = root.join("note (2).TXT");
        activity
            .download_started("http://example.invalid/b".into(), &mut second)
            .unwrap();
        assert_ne!(
            crate::snapshot::path_alias_key(&first.to_string_lossy()),
            crate::snapshot::path_alias_key(&second.to_string_lossy())
        );
        assert!(fs::symlink_metadata(original)
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(!untouched.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn rejected_same_url_never_reveals_or_reuses_an_uncertain_path() {
        let mut activity = FileActivities::default();
        let url = "http://example.invalid/shared";
        let original = std::env::temp_dir().join(format!(
            "archivewiki-cancel-download-{}.zip",
            crate::random_token()
        ));
        let mut accepted = original.clone();
        activity
            .download_started(url.into(), &mut accepted)
            .unwrap();
        activity.note_rejected_download(url);
        let message = activity.download_finished(url, None, false).unwrap();
        assert!(message.contains("cannot match completion"));
        assert!(activity.path("1").is_none());
        // If the accepted completion arrives after the rejected one, it is still
        // ambiguous. It must not reveal or allow a new download to reuse the path.
        assert!(activity
            .download_finished(url, Some(accepted.clone()), true)
            .is_none());
        let mut next = original.clone();
        activity.download_started(url.into(), &mut next).unwrap();
        assert_ne!(accepted, next);
        assert!(activity
            .download_finished(url, Some(next), true)
            .unwrap()
            .contains("cannot match completion"));
        assert!(activity.path("2").is_none());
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
    // Wry's macOS completion callbacks expose the original URL but no download
    // identity. Rejected starts may also get a completion; never claim which
    // copy finished or reallocate its reserved filename in the same session.
    uncertain_urls: HashSet<String>,
    retained_reservations: HashSet<String>,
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
                    "failed": entry.failed, "can_reveal": !entry.active && entry.path.is_some()
                })
            })
            .collect::<Vec<_>>();
        let rows = serde_json::Value::Array(rows);
        let announcement = serde_json::to_string(announcement)
            .expect("file activity announcement is serializable");
        format!("window.archivewikiRenderFileActivity?.({rows}, {announcement}, {restoring})")
    }

    /// Allocate a new destination without selecting an existing directory, file,
    /// or even a dangling symlink. Names already reserved by in-progress downloads
    /// are compared conservatively using portable filesystem alias rules.
    pub fn download_started(&mut self, url: String, path: &mut PathBuf) -> Result<String> {
        let stem = path
            .file_stem()
            .context("Download has no filename")?
            .to_os_string();
        let ext = path.extension().map(|extension| extension.to_os_string());
        let mut chosen = None;
        for suffix in 1..=1000 {
            let candidate = if suffix == 1 {
                path.clone()
            } else {
                let mut name = stem.clone();
                name.push(format!(" ({suffix})"));
                if let Some(ext) = &ext {
                    name.push(".");
                    name.push(ext);
                }
                path.with_file_name(name)
            };
            match fs::symlink_metadata(&candidate) {
                Ok(_) => continue,
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error).context("checking the download destination"),
            }
            let key = crate::snapshot::path_alias_key(&candidate.to_string_lossy());
            let reserved = self.retained_reservations.contains(&key)
                || self.downloads.values().any(|batch| {
                    batch.paths.iter().any(|other| {
                        crate::snapshot::path_alias_key(&other.to_string_lossy()) == key
                    })
                });
            if !reserved {
                chosen = Some(candidate);
                break;
            }
        }
        let Some(chosen) = chosen else {
            bail!("Couldn't find an unused download filename.")
        };
        *path = chosen;
        if self.uncertain_urls.contains(&url) {
            self.retained_reservations
                .insert(crate::snapshot::path_alias_key(&path.to_string_lossy()));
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
        Ok(self.set(id, message, true, false, None))
    }

    /// Mark a cancelled/rejected destination. A later URL-only callback cannot
    /// distinguish it from another accepted download of the same resource.
    pub fn note_rejected_download(&mut self, url: &str) {
        self.uncertain_urls.insert(url.to_owned());
        if let Some(batch) = self.downloads.get(url) {
            for path in &batch.paths {
                self.retained_reservations
                    .insert(crate::snapshot::path_alias_key(&path.to_string_lossy()));
            }
        }
    }

    pub fn download_finished(
        &mut self,
        url: &str,
        path: Option<PathBuf>,
        success: bool,
    ) -> Option<String> {
        let uncertain = self.uncertain_urls.contains(url);
        let Some(batch) = self.downloads.get_mut(url) else {
            // The rejection already received an explicit failure message; a
            // URL-only late completion can't safely be matched to another entry.
            if uncertain {
                return None;
            }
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
                path.filter(|path| {
                    success && fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
                }),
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
        if uncertain {
            return Some(self.set(batch.id, "A download could not be started, so ArchiveWiki cannot match completion to a particular copy. Check Downloads for saved files.".into(), false, true, None));
        }
        let name = filename(&batch.paths[0]);
        let count = batch.paths.len();
        let path = if batch.failed == 0 {
            if count == 1 {
                path.or_else(|| batch.paths.into_iter().next())
                    .filter(|path| {
                        fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
                    })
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
