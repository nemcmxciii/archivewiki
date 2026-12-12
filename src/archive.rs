use anyhow::{bail, Context, Result};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs::{self, File, FileTimes},
    io::{self, BufReader, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use zip::{read::ZipFile, ExtraField, ZipArchive};

#[derive(Debug, PartialEq, Eq)]
pub struct ArchiveEntry {
    pub name: String,
    pub is_dir: bool,
    size: u64,
    crc: u32,
    modified: Option<SystemTime>,
}

type Reader = ZipArchive<BufReader<File>>;

fn open_regular(path: &Path) -> Result<File> {
    let file = fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .with_context(|| format!("Opening {}", path.display()))?;
    if !file.metadata()?.is_file() {
        bail!("Please select a regular file: {}", path.display());
    }
    Ok(file)
}

fn open_archive(path: &Path) -> Result<Reader> {
    ZipArchive::new(BufReader::new(open_regular(path)?)).context("It isn't a readable ZIP file.")
}

/// A private unchanging copy of the selected ZIP and optional adjacent .sha256.
/// Preserve the original basename because the sidecar may bind it explicitly.
pub struct StagedArchiveInput {
    directory: PathBuf,
    zip: PathBuf,
}

impl StagedArchiveInput {
    pub fn path(&self) -> &Path {
        &self.zip
    }
}

impl Drop for StagedArchiveInput {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn copy_regular_stable(mut source: File, target: &Path, max_size: Option<u64>) -> Result<()> {
    let before = source.metadata()?;
    if max_size.is_some_and(|max| before.len() > max) {
        bail!("The .sha256 file beside the ZIP is too large.");
    }
    let expected = before.len();
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(target)?;
    let count = io::copy(
        &mut (&mut source).take(expected.saturating_add(1)),
        &mut output,
    )?;
    let after = source.metadata()?;
    let signature = |m: &fs::Metadata| {
        (
            m.dev(),
            m.ino(),
            m.len(),
            m.mtime(),
            m.mtime_nsec(),
            m.ctime(),
            m.ctime_nsec(),
        )
    };
    if count != expected || signature(&before) != signature(&after) {
        bail!("The selected backup changed while it was copied. Please choose a stable copy and try again.");
    }
    Ok(())
}

fn sidecar_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".sha256");
    PathBuf::from(name)
}

pub fn stage_archive_input(zip: &Path, parent: &Path) -> Result<StagedArchiveInput> {
    let basename = zip
        .file_name()
        .context("The selected archive has no filename")?;
    let source = open_regular(zip)?;
    let sidecar = sidecar_path(zip);
    let checksum = match fs::symlink_metadata(&sidecar) {
        Ok(m) if m.file_type().is_file() => Some(open_regular(&sidecar)?),
        Ok(_) => bail!("The .sha256 file beside the ZIP must be a regular file."),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).context("Checking the .sha256 file beside the ZIP"),
    };
    for _ in 0..8 {
        let directory = parent.join(format!(
            "archivewiki-archive-input-{}",
            crate::random_token()
        ));
        match fs::DirBuilder::new().mode(0o700).create(&directory) {
            Ok(()) => {
                let staged = StagedArchiveInput {
                    zip: directory.join(basename),
                    directory,
                };
                copy_regular_stable(source, staged.path(), None)?;
                if let Some(checksum) = checksum {
                    copy_regular_stable(checksum, &sidecar_path(staged.path()), Some(4096))?;
                }
                return Ok(staged);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error).context("Creating private backup input staging"),
        }
    }
    bail!("Couldn't allocate a private archive input folder.")
}

/// Inspect the ZIP structure before touching the filesystem. Reject duplicate, aliased
/// or overlapping paths, and refuse links and other special files.
pub fn inspect_archive(zip: &Path) -> Result<Vec<ArchiveEntry>> {
    read_entries(&mut open_archive(zip)?)
}

fn read_entries(archive: &mut Reader) -> Result<Vec<ArchiveEntry>> {
    if archive.has_duplicate_names() {
        bail!("The ZIP contains duplicate entry names.");
    }
    archive
        .validate_header_consistency()
        .context("The ZIP has inconsistent or overlapping entries.")?;
    let mut entries = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let file = archive
            .by_index(index)
            .context("The ZIP contains an unreadable or unsupported entry.")?;
        let name = std::str::from_utf8(file.name_raw())
            .context("ZIP contains filenames that aren't valid UTF-8")?;
        let is_dir = name.ends_with('/');
        let mode = file.unix_mode().unwrap_or_default() & 0o170000;
        // Some external ZIP writers provide permissions but no Unix type bits. A trailing
        // slash is the ZIP directory convention; explicitly declared types must agree.
        if file.is_symlink() || (mode != 0 && mode != if is_dir { 0o040000 } else { 0o100000 }) {
            bail!("The ZIP contains a symbolic link or a non-regular file: {name}");
        }
        if file.encrypted() {
            bail!("Encrypted ZIP entries aren't supported: {name}");
        }
        if is_dir && (file.size() != 0 || file.crc32() != 0) {
            bail!("The ZIP contains a directory with unexpected contents: {name}");
        }
        entries.push(ArchiveEntry {
            name: name.to_owned(),
            is_dir,
            size: file.size(),
            crc: file.crc32(),
            modified: entry_modified(&file),
        });
    }
    validate_archive_entries(&entries)?;
    Ok(entries)
}

fn validate_archive_entries(entries: &[ArchiveEntry]) -> Result<()> {
    let mut seen = HashSet::new();
    let mut canonical: HashMap<String, String> = HashMap::new();
    let mut files = HashSet::new();
    let mut directories = HashSet::new();
    let mut has_data = false;
    let mut has_conf = false;
    for entry in entries {
        let name = &entry.name;
        if name
            .chars()
            .any(|c| c.is_control() || matches!(c, '\\' | '*' | '?' | '[' | ']'))
        {
            bail!("The ZIP contains an unsupported entry name: {name:?}");
        }
        let path = name.strip_suffix('/').unwrap_or(name);
        // Bound pathological prefix expansion before allocating canonical keys;
        // the application's supported macOS filesystem has PATH_MAX=1024.
        if path.len() >= 1024 || !crate::snapshot::check_path_bounds(path) {
            bail!("The ZIP contains an entry path too long to restore safely.");
        }
        let parts: Vec<&str> = path.split('/').collect();
        if parts
            .iter()
            .any(|part| part.is_empty() || *part == "." || *part == "..")
        {
            bail!("The ZIP contains an unsafe entry path: {name}");
        }
        let metadata = path == crate::snapshot::MANIFEST || path == "SNAPSHOT.txt";
        let root = parts.first().copied().unwrap_or_default();
        let in_wiki_tree = root == "data" || root == "conf";
        if !(metadata || in_wiki_tree)
            || (metadata && (entry.is_dir || parts.len() != 1))
            || (in_wiki_tree && parts.len() == 1 && !entry.is_dir)
        {
            bail!("It doesn't look like an ArchiveWiki backup (unexpected entry: {name}).");
        }
        if !seen.insert(path) {
            bail!("The ZIP contains a duplicate entry: {name}");
        }
        let mut prefix = String::new();
        for (index, part) in parts.iter().enumerate() {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            let key = crate::snapshot::path_alias_key(&prefix);
            if let Some(old) = canonical.get(&key) {
                if old != &prefix {
                    bail!("The ZIP contains filesystem-aliased paths: {old} and {prefix}");
                }
            } else {
                canonical.insert(key, prefix.clone());
            }
            if index + 1 < parts.len() || entry.is_dir {
                directories.insert(prefix.clone());
            } else {
                files.insert(prefix.clone());
            }
        }
        has_data |= root == "data";
        has_conf |= root == "conf";
    }
    if let Some(conflict) = files.intersection(&directories).next() {
        bail!("The ZIP uses a file as a directory: {conflict}");
    }
    if !has_data || !has_conf {
        bail!("The ZIP must contain both wiki data and configuration.");
    }
    Ok(())
}

/// ZIP's UTC extended timestamp preserves the exact integer seconds DokuWiki uses
/// for draft freshness. Use NTFS extended timestamps (when present) for additional
/// precision and fall back to DOS local wall-clock time for older external archives.
fn entry_modified<R: io::Read>(file: &ZipFile<'_, R>) -> Option<SystemTime> {
    let mut unix = None;
    for field in file.extra_data_fields() {
        match field {
            ExtraField::Ntfs(ntfs) => {
                // NTFS FILETIME counts 100-nanosecond ticks since 1601-01-01 UTC.
                const UNIX_EPOCH_TICKS: u64 = 116_444_736_000_000_000;
                let ticks = ntfs.mtime();
                if ticks != 0 {
                    let delta = ticks.abs_diff(UNIX_EPOCH_TICKS);
                    let d = Duration::new(delta / 10_000_000, (delta % 10_000_000 * 100) as u32);
                    return if ticks >= UNIX_EPOCH_TICKS {
                        SystemTime::UNIX_EPOCH.checked_add(d)
                    } else {
                        SystemTime::UNIX_EPOCH.checked_sub(d)
                    };
                }
            }
            ExtraField::ExtendedTimestamp(t) => {
                if let Some(seconds) = t.mod_time() {
                    unix =
                        SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(u64::from(seconds)));
                }
            }
            _ => {}
        }
    }
    if unix.is_some() {
        return unix;
    }
    let dos = file.last_modified()?;
    // SAFETY: tm is a plain C struct. The timestamp came from the ZIP's validated
    // date fields; mktime interprets these as local time, per the ZIP specification.
    let seconds = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        tm.tm_year = i32::from(dos.year()) - 1900;
        tm.tm_mon = i32::from(dos.month()) - 1;
        tm.tm_mday = i32::from(dos.day());
        tm.tm_hour = i32::from(dos.hour());
        tm.tm_min = i32::from(dos.minute());
        tm.tm_sec = i32::from(dos.second());
        tm.tm_isdst = -1;
        libc::mktime(&mut tm)
    };
    (seconds >= 0)
        .then(|| SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds as u64)))
        .flatten()
}

fn check_contents(
    reader: &mut Reader,
    index: usize,
    entry: &ArchiveEntry,
    out: &mut impl Write,
) -> Result<()> {
    let mut file = reader.by_index(index)?;
    // ZipFile verifies CRC and bounds on the decompressed stream. Consume through
    // EOF (including empty directory entries) so a short/corrupt stream is rejected.
    let amount = io::copy(&mut file, out).with_context(|| {
        format!(
            "The ZIP entry couldn't be read or failed its CRC check: {}",
            entry.name
        )
    })?;
    if amount != entry.size {
        bail!("The ZIP entry size doesn't match: {}", entry.name);
    }
    Ok(())
}

pub fn validate_backup_zip(zip: &Path) -> Result<()> {
    let mut reader = open_archive(zip)?;
    let entries = read_entries(&mut reader)?;
    for (index, entry) in entries.iter().enumerate() {
        check_contents(&mut reader, index, entry, &mut io::sink())?;
    }
    Ok(())
}

fn fresh_private_dir(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_dir() => fs::remove_dir_all(path)?,
        Ok(_) => bail!("Expected a private directory at {}", path.display()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    fs::DirBuilder::new().mode(0o700).create(path)?;
    Ok(())
}

/// Extract a fully revalidated archive into a private staging folder. A single
/// open ZIP reader supplies all data; there is no shell interpolation or per-entry
/// subprocess. Every file is created exclusively and receives its archived mtime.
pub fn extract_archive(zip: &Path, stage: &Path, entries: &[ArchiveEntry]) -> Result<()> {
    let mut reader = open_archive(zip)?;
    if read_entries(&mut reader)? != entries {
        bail!("The ZIP entries changed since initial inspection. Please choose the backup again.");
    }
    fresh_private_dir(stage)?;
    let result = (|| -> Result<()> {
        // Create every exact directory name once without create_dir_all. If the filesystem
        // aliases two spellings (including Unicode normalization), the second mkdir fails.
        let mut directories = BTreeSet::new();
        for entry in entries {
            let relative = entry.name.strip_suffix('/').unwrap_or(&entry.name);
            let path = Path::new(relative);
            let mut parent = if entry.is_dir {
                Some(path)
            } else {
                path.parent()
            };
            while let Some(dir) = parent {
                if dir.as_os_str().is_empty() {
                    break;
                }
                directories.insert(dir.to_owned());
                parent = dir.parent();
            }
        }
        for dir in &directories {
            fs::DirBuilder::new()
                .mode(0o700)
                .create(stage.join(dir))
                .with_context(|| format!("creating staged folder {}", dir.display()))?;
        }
        for (index, entry) in entries.iter().enumerate() {
            let relative = entry.name.strip_suffix('/').unwrap_or(&entry.name);
            let path = stage.join(relative);
            if entry.is_dir {
                check_contents(&mut reader, index, entry, &mut io::sink())?;
                continue;
            }
            let mut out = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
                .with_context(|| format!("creating staged file {}", path.display()))?;
            check_contents(&mut reader, index, entry, &mut out)?;
            if let Some(modified) = entry.modified {
                out.set_times(FileTimes::new().set_modified(modified))?;
            }
            out.sync_all()?;
        }
        // Set explicit directory mtimes only after all child creation has finished.
        for entry in entries.iter().filter(|entry| entry.is_dir) {
            let target = stage.join(entry.name.trim_end_matches('/'));
            if let Some(modified) = entry.modified {
                File::open(&target)?.set_times(FileTimes::new().set_modified(modified))?;
            }
        }
        for dir in directories.iter().rev() {
            sync_dir(&stage.join(dir))?;
        }
        sync_dir(stage)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(stage);
    }
    result
}

const RESTORE_MARKER: &str = ".restore-in-progress";
const ROOTS: [&str; 2] = ["data", "conf"];

fn present_dir(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_dir() => Ok(true),
        Ok(_) => bail!("Expected a regular directory at {}", path.display()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

fn sync_dir(path: &Path) -> Result<()> {
    File::open(path)?
        .sync_all()
        .with_context(|| format!("synchronizing {}", path.display()))
}

fn stage_name(previous: &Path, stage: &Path) -> Result<String> {
    if stage.parent() != previous.parent() || stage == previous {
        bail!("Restore staging and previous folders must be distinct siblings.");
    }
    let name = stage
        .file_name()
        .and_then(|name| name.to_str())
        .context("Restore staging folder has no readable name")?;
    if name.is_empty()
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
    {
        bail!("Invalid restore staging folder name.");
    }
    Ok(name.to_owned())
}

fn note_restore(previous: &Path, stage: &Path, original: [bool; 2]) -> Result<()> {
    // Publish the journal atomically, before any wiki roots are renamed. An
    // interrupted marker write leaves only an innocuous .tmp file.
    let pending = previous.join(".restore-in-progress.tmp");
    let mut marker = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&pending)?;
    writeln!(
        marker,
        "archivewiki-restore-v1\n{}\n{}\n{}",
        u8::from(original[0]),
        u8::from(original[1]),
        stage_name(previous, stage)?,
    )?;
    marker.sync_all()?;
    fs::rename(pending, previous.join(RESTORE_MARKER))?;
    sync_dir(previous)?;
    sync_dir(previous.parent().context("Restore folder has no parent")?)
}

fn read_restore_marker(previous: &Path) -> Result<Option<([bool; 2], PathBuf)>> {
    if !present_dir(previous)? {
        return Ok(None);
    }
    let marker = previous.join(RESTORE_MARKER);
    match fs::symlink_metadata(&marker) {
        Ok(m) if m.file_type().is_file() && m.len() <= 1024 => {}
        Ok(_) => {
            bail!("The interrupted restore marker is invalid. The saved wiki has been preserved.")
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let invalid = || {
        anyhow::anyhow!(
            "The interrupted restore marker is invalid. The saved wiki has been preserved."
        )
    };
    let text = fs::read_to_string(marker)?;
    let lines: Vec<_> = text.lines().collect();
    if lines.len() != 4 || lines[0] != "archivewiki-restore-v1" {
        return Err(invalid());
    }
    let flag = |value| match value {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(invalid()),
    };
    let name = lines[3];
    if name.is_empty()
        || name == "."
        || name == ".."
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
    {
        return Err(invalid());
    }
    let stage = previous
        .parent()
        .context("Restore folder has no parent")?
        .join(name);
    stage_name(previous, &stage)?;
    Ok(Some(([flag(lines[1])?, flag(lines[2])?], stage)))
}

fn finish_restore(previous: &Path) -> Result<()> {
    fs::remove_file(previous.join(RESTORE_MARKER))?;
    sync_dir(previous)
}

/// Roll back any transaction that was interrupted while replacing the wiki roots.
/// This is idempotent: a root already put back is not removed on a second startup.
/// A previous folder from a successful or legacy restore has no marker and is left alone.
pub fn recover_interrupted_restore(wiki: &Path, previous: &Path) -> Result<bool> {
    let Some((original, stage)) = read_restore_marker(previous)? else {
        return Ok(false);
    };
    if !present_dir(wiki)? {
        bail!(
            "The wiki folder is missing during restore recovery. Saved data was preserved at {}",
            previous.display()
        );
    }
    if stage == wiki {
        bail!("The interrupted restore marker names the live wiki as staging. The saved wiki has been preserved.");
    }
    let stage_exists = present_dir(&stage)?;
    // Check that each original root still has a recoverable copy before changing either one.
    let mut saved = [false; 2];
    for (i, top) in ROOTS.iter().enumerate() {
        saved[i] = present_dir(&previous.join(top))?;
        let has_current = present_dir(&wiki.join(top))?;
        if (original[i] && !saved[i] && !has_current) || (!original[i] && saved[i]) {
            bail!("Restore recovery cannot safely identify the original {top} folder. Saved files were preserved at {}", previous.display());
        }
        if (saved[i] || !original[i])
            && has_current
            && stage_exists
            && present_dir(&stage.join(top))?
        {
            bail!("Restore recovery found two replacements for {top}; their files were preserved.");
        }
    }
    if !stage_exists {
        fs::DirBuilder::new().mode(0o700).create(&stage)?;
        sync_dir(
            stage
                .parent()
                .context("Restore staging folder has no parent")?,
        )?;
    }
    for (i, top) in ROOTS.iter().enumerate() {
        let target = wiki.join(top);
        if (saved[i] || !original[i]) && present_dir(&target)? {
            // Keep the displaced replacement instead of deleting it. In particular,
            // a rollback of a failed server restart uses the older wiki as its stage.
            fs::rename(&target, stage.join(top))
                .with_context(|| format!("setting aside the replacement {top} folder"))?;
            sync_dir(stage.as_path())?;
            sync_dir(wiki)?;
        }
        if saved[i] {
            fs::rename(previous.join(top), &target)
                .with_context(|| format!("putting back the original {top} folder"))?;
        }
        sync_dir(wiki)?;
        sync_dir(previous)?;
    }
    finish_restore(previous)?;
    Ok(true)
}

/// Replace data and configuration transactionally; restore both previous folders if
/// a rename fails, and leave a durable marker for startup recovery if interrupted.
pub fn install_staged_restore(wiki: &Path, stage: &Path, previous: &Path) -> Result<()> {
    if wiki == stage
        || wiki == previous
        || stage == previous
        || !present_dir(wiki)?
        || !present_dir(stage)?
    {
        bail!("Restore requires distinct wiki, staging and previous folders.");
    }
    stage_name(previous, stage)?;
    recover_interrupted_restore(wiki, previous)?;
    let mut original = [false; 2];
    for (i, top) in ROOTS.iter().enumerate() {
        if !present_dir(&stage.join(top))? {
            bail!("The backup is missing its staged {top} folder.");
        }
        original[i] = present_dir(&wiki.join(top))?;
    }
    fresh_private_dir(previous)?;
    note_restore(previous, stage, original)?;
    let result = (|| -> Result<()> {
        for (i, top) in ROOTS.iter().enumerate() {
            if original[i] {
                fs::rename(wiki.join(top), previous.join(top))
                    .with_context(|| format!("setting aside the current {top} folder"))?;
                sync_dir(previous)?;
                sync_dir(wiki)?;
            }
        }
        for top in ROOTS {
            fs::rename(stage.join(top), wiki.join(top))
                .with_context(|| format!("installing restored {top}"))?;
            sync_dir(wiki)?;
            sync_dir(stage)?;
        }
        Ok(())
    })();
    if let Err(error) = result {
        return match recover_interrupted_restore(wiki, previous) {
            Ok(_) => Err(error).context("Restore failed; the previous wiki folders were put back."),
            Err(recovery) => Err(error).context(format!("Restore recovery is incomplete: {recovery:#}. Original files have been retained at {}. Restart to retry recovery.", previous.display())),
        };
    }
    finish_restore(previous)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::unix::fs::symlink, process::Command};

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("archivewiki-archive-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn entries(names: &[&str]) -> Vec<ArchiveEntry> {
        names
            .iter()
            .map(|name| ArchiveEntry {
                name: (*name).to_owned(),
                is_dir: name.ends_with('/'),
                size: 0,
                crc: 0,
                modified: None,
            })
            .collect()
    }

    #[test]
    fn accepts_regular_data_and_configuration_entries() {
        validate_archive_entries(&entries(&["data/pages/start.txt", "conf/local.php"])).unwrap();
        validate_archive_entries(&entries(&[
            "conf/",
            "data/",
            "data/pages/",
            "data/pages/start.txt",
        ]))
        .unwrap();
    }

    #[test]
    fn rejects_traversal_duplicate_alias_and_conflicting_paths() {
        for bad in [
            vec!["data/pages/../escape", "conf/local.php"],
            vec!["data/pages//escape", "conf/local.php"],
            vec![
                "data/pages/start.txt",
                "data/pages/start.txt",
                "conf/local.php",
            ],
            vec!["data/Pages/one.txt", "data/pages/two.txt", "conf/local.php"],
            vec![
                "data/pages/Café.txt",
                "data/pages/Cafe\u{301}.txt",
                "conf/local.php",
            ],
            vec!["data/pages", "data/pages/start.txt", "conf/local.php"],
            vec!["data/pages/", "data/pages", "conf/local.php"],
            vec!["data/pages/\nstart.txt", "conf/local.php"],
            vec!["data/pages/start.txt\0suffix", "conf/local.php"],
            vec!["data/pages/start.txt", "conf\\local.php"],
            vec!["data/pages/start[1].txt", "conf/local.php"],
            vec!["data/pages/start.txt"],
        ] {
            assert!(
                validate_archive_entries(&entries(&bad)).is_err(),
                "accepted {:?}",
                bad
            );
        }
    }

    fn info_zip(root: &Path, archive: &Path, store: bool) {
        let status = Command::new("/usr/bin/zip")
            .arg(if store { "-0qr" } else { "-qr" })
            .arg(archive)
            .args(["data", "conf"])
            .current_dir(root)
            .status()
            .unwrap();
        assert!(status.success());
    }

    #[test]
    fn preserves_info_zip_odd_second_mtime_and_rejects_corruption() {
        let tmp = Temp::new("zip-time");
        let src = tmp.0.join("source");
        let archive = tmp.0.join("backup.zip");
        let stage = tmp.0.join("stage");
        fs::create_dir_all(src.join("data/pages")).unwrap();
        fs::create_dir_all(src.join("data/cache/e")).unwrap();
        fs::create_dir_all(src.join("conf")).unwrap();
        let page = src.join("data/pages/start.txt");
        let draft = src.join("data/cache/e/eaedaebc9cd3efeefde978629faee84c.draft");
        let payload = b"unique test page bytes for the backup integrity check";
        fs::write(&page, payload).unwrap();
        fs::write(&draft, b"draft contents").unwrap();
        fs::write(src.join("conf/local.php"), b"test config contents").unwrap();
        let stamp = SystemTime::UNIX_EPOCH + Duration::from_secs(1_765_000_001);
        File::open(&page)
            .unwrap()
            .set_times(FileTimes::new().set_modified(stamp))
            .unwrap();
        let draft_stamp = stamp + Duration::from_secs(2);
        File::open(&draft)
            .unwrap()
            .set_times(FileTimes::new().set_modified(draft_stamp))
            .unwrap();
        info_zip(&src, &archive, true);
        validate_backup_zip(&archive).unwrap();
        let metadata = inspect_archive(&archive).unwrap();
        extract_archive(&archive, &stage, &metadata).unwrap();
        assert_eq!(
            fs::read(stage.join("data/pages/start.txt")).unwrap(),
            payload
        );
        assert_eq!(
            fs::metadata(stage.join("data/pages/start.txt"))
                .unwrap()
                .modified()
                .unwrap(),
            stamp
        );
        assert_eq!(
            fs::metadata(stage.join("data/cache/e/eaedaebc9cd3efeefde978629faee84c.draft"))
                .unwrap()
                .modified()
                .unwrap(),
            draft_stamp
        );
        // Corrupt bytes without touching the entry CRC or name. Both validation and
        // extraction must fail even if the inspected metadata was still available.
        let mut corrupted = fs::read(&archive).unwrap();
        let offset = corrupted
            .windows(payload.len())
            .position(|bytes| bytes == payload)
            .unwrap();
        corrupted[offset] ^= 1;
        fs::write(&archive, corrupted).unwrap();
        assert!(validate_backup_zip(&archive).is_err());
        assert!(extract_archive(&archive, &stage, &metadata).is_err());
        assert!(!stage.exists());
    }

    #[test]
    fn rejects_duplicate_central_names_and_conflicting_local_names() {
        let tmp = Temp::new("duplicate-names");
        let src = tmp.0.join("source");
        let archive = tmp.0.join("backup.zip");
        fs::create_dir_all(src.join("data")).unwrap();
        fs::create_dir_all(src.join("conf")).unwrap();
        fs::write(src.join("data/first_"), b"first bytes").unwrap();
        fs::write(src.join("data/second"), b"second bytes").unwrap();
        fs::write(src.join("conf/local.php"), b"test config contents").unwrap();
        info_zip(&src, &archive, true);
        validate_backup_zip(&archive).unwrap();
        let original = fs::read(&archive).unwrap();
        let second = b"data/second";
        let first = b"data/first_";
        let positions: Vec<_> = original
            .windows(second.len())
            .enumerate()
            .filter_map(|(i, bytes)| (bytes == second).then_some(i))
            .collect();
        assert_eq!(positions.len(), 2); // local header and central directory
        let mut aliased = original.clone();
        aliased[positions[0]..positions[0] + first.len()].copy_from_slice(first);
        fs::write(&archive, &aliased).unwrap();
        assert!(inspect_archive(&archive).is_err());
        aliased[positions[1]..positions[1] + first.len()].copy_from_slice(first);
        fs::write(&archive, &aliased).unwrap();
        assert!(inspect_archive(&archive).is_err());
    }

    #[test]
    fn rejects_symbolic_link_archives_and_does_not_follow_stage_symlink() {
        let tmp = Temp::new("symlinks");
        let src = tmp.0.join("source");
        let archive = tmp.0.join("backup.zip");
        fs::create_dir_all(src.join("data")).unwrap();
        fs::create_dir_all(src.join("conf")).unwrap();
        fs::write(src.join("conf/local.php"), b"config").unwrap();
        fs::write(src.join("data/note.txt"), b"note").unwrap();
        symlink(src.join("conf/local.php"), src.join("data/link")).unwrap();
        assert!(Command::new("/usr/bin/zip")
            .args(["-qry"])
            .arg(&archive)
            .args(["data", "conf"])
            .current_dir(&src)
            .status()
            .unwrap()
            .success());
        assert!(inspect_archive(&archive).is_err());
        fs::remove_file(&archive).unwrap();
        fs::remove_file(src.join("data/link")).unwrap();
        info_zip(&src, &archive, false);
        let metadata = inspect_archive(&archive).unwrap();
        let alias = tmp.0.join("alias.zip");
        symlink(&archive, &alias).unwrap();
        assert!(inspect_archive(&alias).is_err());
        let outside = tmp.0.join("unowned");
        let stage = tmp.0.join("stage");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("sentinel"), b"keep").unwrap();
        symlink(&outside, &stage).unwrap();
        assert!(extract_archive(&archive, &stage, &metadata).is_err());
        assert_eq!(fs::read(outside.join("sentinel")).unwrap(), b"keep");
    }

    #[test]
    fn selected_archive_and_sidecar_are_staged_with_exact_basename() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = Temp::new("stage-input");
        let source = tmp.0.join("my archive.zip");
        let sidecar = sidecar_path(&source);
        fs::write(&source, b"archive bytes").unwrap();
        fs::write(&sidecar, b"checksum text").unwrap();
        let copied = stage_archive_input(&source, &tmp.0).unwrap();
        let private = copied.path().parent().unwrap().to_owned();
        assert_eq!(copied.path().file_name(), source.file_name());
        assert_eq!(
            fs::metadata(&private).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(copied.path()).unwrap().permissions().mode() & 0o777,
            0o600
        );
        fs::write(&source, b"changed externally").unwrap();
        fs::write(&sidecar, b"different checksum").unwrap();
        assert_eq!(fs::read(copied.path()).unwrap(), b"archive bytes");
        assert_eq!(
            fs::read(sidecar_path(copied.path())).unwrap(),
            b"checksum text"
        );
        drop(copied);
        assert!(!private.exists());
        fs::remove_file(&sidecar).unwrap();
        symlink(&source, &sidecar).unwrap();
        assert!(stage_archive_input(&source, &tmp.0).is_err());
    }

    fn make_tree(path: &Path, data: &[u8], conf: &[u8]) {
        fs::create_dir_all(path.join("data")).unwrap();
        fs::create_dir_all(path.join("conf")).unwrap();
        fs::write(path.join("data/note.txt"), data).unwrap();
        fs::write(path.join("conf/local.php"), conf).unwrap();
    }

    #[test]
    fn restores_original_folders_when_staged_install_fails_preflight() {
        let tmp = Temp::new("restore-missing");
        let wiki = tmp.0.join("wiki");
        let stage = tmp.0.join("stage");
        let previous = tmp.0.join("previous");
        make_tree(&wiki, b"old data", b"old config");
        fs::create_dir_all(stage.join("data")).unwrap();
        fs::write(stage.join("data/replacement.txt"), b"new data").unwrap();
        assert!(install_staged_restore(&wiki, &stage, &previous).is_err());
        assert_eq!(fs::read(wiki.join("data/note.txt")).unwrap(), b"old data");
        assert_eq!(
            fs::read(wiki.join("conf/local.php")).unwrap(),
            b"old config"
        );
        assert!(!wiki.join("data/replacement.txt").exists());
        assert!(!recover_interrupted_restore(&wiki, &previous).unwrap());
    }

    #[test]
    fn successful_restore_and_health_rollback_leave_no_markers() {
        let tmp = Temp::new("restore-success");
        let wiki = tmp.0.join("wiki");
        let stage = tmp.0.join("stage");
        let previous = tmp.0.join("restore-previous");
        let failed = tmp.0.join("restore-failed");
        make_tree(&wiki, b"original data", b"original config");
        make_tree(&stage, b"new data", b"new config");
        install_staged_restore(&wiki, &stage, &previous).unwrap();
        assert_eq!(fs::read(wiki.join("data/note.txt")).unwrap(), b"new data");
        assert_eq!(
            fs::read(previous.join("conf/local.php")).unwrap(),
            b"original config"
        );
        assert!(!recover_interrupted_restore(&wiki, &previous).unwrap());
        install_staged_restore(&wiki, &previous, &failed).unwrap();
        assert_eq!(
            fs::read(wiki.join("data/note.txt")).unwrap(),
            b"original data"
        );
        assert_eq!(
            fs::read(wiki.join("conf/local.php")).unwrap(),
            b"original config"
        );
        assert_eq!(
            fs::read(failed.join("conf/local.php")).unwrap(),
            b"new config"
        );
        assert!(!recover_interrupted_restore(&wiki, &failed).unwrap());
    }

    #[test]
    fn interrupted_restore_recovers_both_versions_and_is_idempotent() {
        let tmp = Temp::new("restore-interrupted");
        let wiki = tmp.0.join("wiki");
        let stage = tmp.0.join("restore-previous");
        let previous = tmp.0.join("restore-failed");
        make_tree(&wiki, b"old data", b"old config");
        make_tree(&stage, b"new data", b"new config");
        fresh_private_dir(&previous).unwrap();
        note_restore(&previous, &stage, [true, true]).unwrap();
        // Simulate termination after both previous roots moved away and only one staged
        // root installed, including the case when rolling back a failed server restart.
        fs::rename(wiki.join("data"), previous.join("data")).unwrap();
        fs::rename(wiki.join("conf"), previous.join("conf")).unwrap();
        fs::rename(stage.join("data"), wiki.join("data")).unwrap();
        assert!(recover_interrupted_restore(&wiki, &previous).unwrap());
        assert_eq!(fs::read(wiki.join("data/note.txt")).unwrap(), b"old data");
        assert_eq!(
            fs::read(wiki.join("conf/local.php")).unwrap(),
            b"old config"
        );
        assert_eq!(fs::read(stage.join("data/note.txt")).unwrap(), b"new data");
        assert_eq!(
            fs::read(stage.join("conf/local.php")).unwrap(),
            b"new config"
        );
        assert!(!recover_interrupted_restore(&wiki, &previous).unwrap());
    }

    #[test]
    fn recovers_when_initial_install_had_no_original_root() {
        let tmp = Temp::new("restore-no-root");
        let wiki = tmp.0.join("wiki");
        let stage = tmp.0.join("stage");
        let previous = tmp.0.join("previous");
        fs::create_dir(&wiki).unwrap();
        make_tree(&stage, b"new data", b"new config");
        fresh_private_dir(&previous).unwrap();
        note_restore(&previous, &stage, [false, false]).unwrap();
        fs::rename(stage.join("data"), wiki.join("data")).unwrap();
        assert!(recover_interrupted_restore(&wiki, &previous).unwrap());
        assert!(!wiki.join("data").exists());
        assert!(!wiki.join("conf").exists());
        assert_eq!(fs::read(stage.join("data/note.txt")).unwrap(), b"new data");
    }
}
