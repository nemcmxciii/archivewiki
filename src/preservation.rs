//! Stable, verified preservation archives for both daily backups and archive snapshots.
//! Writes only to a private staging directory until the payload and checksum have passed
//! verification; never overwrites an existing backup or publishes a partly written ZIP.

use anyhow::{anyhow, bail, Context, Result};
use std::{
    collections::BTreeMap,
    ffi::CString,
    fs::{self, DirBuilder, File, FileTimes, Metadata, OpenOptions},
    io::{self, BufWriter, Read, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
        io::{AsRawFd, FromRawFd},
    },
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};
use zip::{
    write::{FullFileOptions, SimpleFileOptions},
    CompressionMethod, DateTime, ZipWriter,
};

use crate::{archive, snapshot};

const ABOUT: &str = "SNAPSHOT.txt";
static STAGE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct PrivateStage(PathBuf);

impl PrivateStage {
    fn create(parent: &Path) -> Result<Self> {
        for _ in 0..1000 {
            let n = STAGE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            let path = parent.join(format!(".archivewiki-stage-{}-{n}", std::process::id()));
            match DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => {
                    let stage = Self(path);
                    fs::set_permissions(&stage.0, fs::Permissions::from_mode(0o700))?;
                    return Ok(stage);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e).context("creating a private backup staging folder"),
            }
        }
        bail!("could not allocate a unique backup staging folder")
    }
}

impl Drop for PrivateStage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileState {
    dev: u64,
    ino: u64,
    mode: u32,
    size: u64,
    mtime: (i64, i64),
    ctime: (i64, i64),
}

impl FileState {
    fn of(meta: &Metadata) -> Self {
        Self {
            dev: meta.dev(),
            ino: meta.ino(),
            mode: meta.mode(),
            size: meta.size(),
            mtime: (meta.mtime(), meta.mtime_nsec()),
            ctime: (meta.ctime(), meta.ctime_nsec()),
        }
    }

    fn matches(&self, meta: &Metadata) -> bool {
        self == &Self::of(meta)
    }
}

type Inventory = BTreeMap<PathBuf, FileState>;

fn changed(path: &Path) -> anyhow::Error {
    anyhow!(
        "Wiki files changed during backup ({}). Retry when the wiki is idle.",
        path.display()
    )
}

fn regular_or_dir(path: &Path) -> Result<Metadata> {
    let meta = fs::symlink_metadata(path).with_context(|| format!("reading {}", path.display()))?;
    if !meta.is_file() && !meta.is_dir() {
        bail!(
            "Backup cannot include a symbolic link or special file: {}",
            path.display()
        );
    }
    Ok(meta)
}

/// Open relative to an already validated directory handle, so neither the entry nor
/// an intervening ancestor can redirect the file read through a symbolic link.
fn open_child(parent: &File, name: &std::ffi::OsStr, meta: &Metadata) -> Result<File> {
    let component = CString::new(name.as_bytes())?;
    let mut flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK;
    if meta.is_dir() {
        flags |= libc::O_DIRECTORY;
    }
    // SAFETY: component is a live NUL-terminated string and parent owns its fd.
    let fd = unsafe { libc::openat(parent.as_raw_fd(), component.as_ptr(), flags) };
    if fd < 0 {
        return Err(io::Error::last_os_error())
            .context("opening wiki entry without following links");
    }
    // SAFETY: openat succeeded and returned a new owned descriptor.
    let file = unsafe { File::from_raw_fd(fd) };
    if !FileState::of(meta).matches(&file.metadata()?) {
        return Err(changed(Path::new(name)));
    }
    Ok(file)
}

fn open_root(wiki: &Path) -> Result<File> {
    let meta = regular_or_dir(wiki)?;
    if !meta.is_dir() {
        bail!("Wiki data root isn't a directory");
    }
    let root = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(wiki)
        .context("opening wiki data root")?;
    if !FileState::of(&meta).matches(&root.metadata()?) {
        return Err(changed(wiki));
    }
    Ok(root)
}

fn supported_name(name: &std::ffi::OsStr) -> Result<&str> {
    let s = name
        .to_str()
        .context("Backup filenames must be valid UTF-8")?;
    if s.is_empty()
        || s == "."
        || s == ".."
        || s.chars()
            .any(|c| c.is_control() || matches!(c, '\\' | '*' | '?' | '[' | ']'))
    {
        bail!("Unsupported filename in the wiki: {s:?}");
    }
    Ok(s)
}

fn hex_lower(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(b))
}

fn cache_shard(name: &str) -> bool {
    name.len() == 1 && hex_lower(name.as_bytes())
}

fn draft_name(shard: &str, name: &str) -> bool {
    // DokuWiki getCacheName(): cache/<first hex digit>/<32-digit MD5><suffix>.
    let hash = name
        .strip_suffix(".draft")
        .or_else(|| name.strip_suffix(".aw-drafts"));
    hash.is_some_and(|h| h.len() == 32 && h.starts_with(shard) && hex_lower(h.as_bytes()))
}

fn private_dir(path: &Path) -> Result<()> {
    DirBuilder::new().mode(0o700).create(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

fn private_file(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    Ok(file)
}

fn parent_path(path: &Path) -> Result<&Path> {
    let parent = path.parent().context("Missing parent folder")?;
    Ok(if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    })
}

/// Refuse an output tree inside the live wiki before creating any directories.
/// Resolve existing ancestors to detect symbolic links into the source.
fn prepare_output(parent: &Path, wiki: &Path) -> Result<PathBuf> {
    if parent
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        bail!("Backup destination must not contain parent directory components");
    }
    let mut ancestor = parent;
    loop {
        match fs::canonicalize(ancestor) {
            Ok(p) => {
                if p.starts_with(wiki) {
                    bail!("Backup destination must be outside the wiki");
                }
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                ancestor = parent_path(ancestor)?;
            }
            Err(e) => return Err(e.into()),
        }
    }
    fs::create_dir_all(parent)?;
    let output = fs::canonicalize(parent)?;
    if output.starts_with(wiki) {
        bail!("Backup destination must be outside the wiki");
    }
    Ok(output)
}

fn preserve_times(dest: &File, source: &Metadata) -> Result<()> {
    dest.set_times(
        FileTimes::new()
            .set_accessed(source.accessed()?)
            .set_modified(source.modified()?),
    )?;
    Ok(())
}

fn copy_file(source: &mut File, source_meta: &Metadata, dest: &Path) -> Result<()> {
    archive::ensure_staging_space(
        dest.parent().context("Backup file has no parent folder")?,
        source_meta.len(),
        1,
    )?;
    let mut out = private_file(dest)?;
    let copied = io::copy(
        &mut source.take(source_meta.len().saturating_add(1)),
        &mut out,
    )?;
    if copied != source_meta.len() {
        return Err(changed(dest));
    }
    preserve_times(&out, source_meta)?;
    Ok(())
}

/// Verify both the open directory and its current path before listing child names.
/// Reads themselves are anchored to the descriptor via openat, not the listed path.
fn child_names(dir: &File, path: &Path) -> Result<Vec<std::ffi::OsString>> {
    let actual = dir.metadata()?;
    if !FileState::of(&actual).matches(&regular_or_dir(path)?) {
        return Err(changed(path));
    }
    let names = fs::read_dir(path)?
        .map(|entry| entry.map(|e| e.file_name()))
        .collect::<io::Result<Vec<_>>>()?;
    Ok(names)
}

fn save_regular(
    parent: &File,
    name: &std::ffi::OsStr,
    path: &Path,
    rel: &Path,
    meta: &Metadata,
    stage: Option<&Path>,
    inventory: &mut Inventory,
) -> Result<()> {
    if !meta.is_file() {
        bail!("Backup expected a regular file: {}", path.display());
    }
    let state = FileState::of(meta);
    let mut file =
        open_child(parent, name, meta).with_context(|| format!("opening {}", path.display()))?;
    if let Some(stage) = stage {
        copy_file(&mut file, meta, &stage.join(rel))?;
    }
    if !state.matches(&file.metadata()?) || !state.matches(&regular_or_dir(path)?) {
        return Err(changed(path));
    }
    inventory.insert(rel.to_path_buf(), state);
    Ok(())
}

/// Inspect cache shards, saving only actual hashed draft files and ArchiveWiki's draft
/// list. Ignore mutations to ordinary cache entries since they are not part of the archive.
fn scan_cache(
    cache: &File,
    source: &Path,
    stage: Option<&Path>,
    inventory: &mut Inventory,
) -> Result<()> {
    let cache_state = cache.metadata()?;
    for shard in child_names(cache, source)? {
        let shard_path = source.join(&shard);
        let shard_meta = regular_or_dir(&shard_path)?;
        let Some(s) = shard.to_str().filter(|s| cache_shard(s)) else {
            continue;
        };
        if !shard_meta.is_dir() {
            continue;
        }
        let shard_dir = open_child(cache, &shard, &shard_meta)?;
        for name in child_names(&shard_dir, &shard_path)? {
            let Some(n) = name.to_str().filter(|name| draft_name(s, name)) else {
                continue;
            };
            let rel = Path::new("data/cache").join(&shard).join(&name);
            let path = shard_path.join(&name);
            let meta = regular_or_dir(&path)?;
            if let Some(stage) = stage {
                for folder in [
                    stage.join("data/cache"),
                    stage.join("data/cache").join(&shard),
                ] {
                    match private_dir(&folder) {
                        Ok(()) => {}
                        Err(e)
                            if e.downcast_ref::<io::Error>()
                                .is_some_and(|e| e.kind() == io::ErrorKind::AlreadyExists) => {}
                        Err(e) => return Err(e),
                    }
                }
            }
            // The predicate above guarantees a safe UTF-8 name and supported extension.
            save_regular(
                &shard_dir,
                std::ffi::OsStr::new(n),
                &path,
                &rel,
                &meta,
                stage,
                inventory,
            )?;
        }
    }
    let current = regular_or_dir(source)?;
    if !current.is_dir() || cache_state.dev() != current.dev() || cache_state.ino() != current.ino()
    {
        return Err(changed(source));
    }
    Ok(())
}

fn scan_dir(
    dir: &File,
    source: &Path,
    rel: &Path,
    source_meta: &Metadata,
    stage: Option<&Path>,
    inventory: &mut Inventory,
) -> Result<()> {
    let state = FileState::of(source_meta);
    inventory.insert(rel.to_path_buf(), state.clone());
    if let Some(stage) = stage {
        private_dir(&stage.join(rel))?;
    }
    for name in child_names(dir, source)? {
        let child_rel = rel.join(&name);
        let child_path = source.join(&name);
        let meta = regular_or_dir(&child_path)?;
        if rel == Path::new("data") && matches!(name.to_str(), Some("cache" | "tmp" | "locks")) {
            if !meta.is_dir() {
                bail!("Expected a DokuWiki directory: {}", child_path.display());
            }
            if name == "cache" {
                let child = open_child(dir, &name, &meta)?;
                scan_cache(&child, &child_path, stage, inventory)?;
            }
            continue;
        }
        supported_name(&name)?;
        if meta.is_dir() {
            let child = open_child(dir, &name, &meta)?;
            scan_dir(&child, &child_path, &child_rel, &meta, stage, inventory)?;
        } else {
            save_regular(dir, &name, &child_path, &child_rel, &meta, stage, inventory)?;
        }
    }
    if !state.matches(&dir.metadata()?) || !state.matches(&regular_or_dir(source)?) {
        return Err(changed(source));
    }
    if let Some(stage) = stage {
        preserve_times(&File::open(stage.join(rel))?, source_meta)?;
    }
    Ok(())
}

fn capture(wiki: &Path, stage: Option<&Path>) -> Result<Inventory> {
    let root = open_root(wiki)?;
    let mut inventory = Inventory::new();
    for top in snapshot::TOP_DIRS {
        let source = wiki.join(top);
        let meta = regular_or_dir(&source)?;
        if !meta.is_dir() {
            bail!("Expected a wiki directory: {}", source.display());
        }
        let dir = open_child(&root, std::ffi::OsStr::new(top), &meta)?;
        scan_dir(&dir, &source, Path::new(top), &meta, stage, &mut inventory)?;
    }
    let actual_root = root.metadata()?;
    if !FileState::of(&actual_root).matches(&regular_or_dir(wiki)?) {
        return Err(changed(wiki));
    }
    Ok(inventory)
}

// The DOS field is a local wall-clock time with two-second resolution. It is
// only a compatibility fallback; preserve Unix seconds in UT or NTFS fields.
fn dos_mtime(seconds: i64) -> DateTime {
    let raw = seconds as libc::time_t;
    // SAFETY: libc::tm is plain C data and localtime_r initializes it on success.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let result = unsafe { libc::localtime_r(&raw, &mut tm) };
    if result.is_null() {
        return DateTime::default();
    }
    let year = tm.tm_year + 1900;
    if year < 1980 {
        return DateTime::default();
    }
    if year > 2107 {
        return DateTime::from_date_and_time(2107, 12, 31, 23, 59, 58)
            .expect("valid ZIP maximum date");
    }
    DateTime::from_date_and_time(
        year as u16,
        (tm.tm_mon + 1) as u8,
        tm.tm_mday as u8,
        tm.tm_hour as u8,
        tm.tm_min as u8,
        tm.tm_sec as u8,
    )
    .unwrap_or_default()
}

fn zip_options(meta: &Metadata) -> Result<FullFileOptions<'static, 'static>> {
    let seconds = meta.mtime();
    let ordinary = (315_532_800..=i64::from(i32::MAX)).contains(&seconds);
    let base = SimpleFileOptions::default()
        .compression_method(if meta.is_dir() {
            CompressionMethod::Stored
        } else {
            CompressionMethod::Deflated
        })
        .last_modified_time(dos_mtime(seconds))
        .unix_permissions(if meta.is_dir() { 0o700 } else { 0o600 })
        // Allow ZIP64 before reaching the classic entry-size boundary (Deflate
        // may expand incompressible inputs slightly).
        .large_file(meta.is_file() && meta.len() >= 3 * 1024 * 1024 * 1024);
    if ordinary {
        // Standard Info-ZIP extended UTC timestamp; independent unzip readers
        // preserve the exact whole second used by DokuWiki.
        return Ok(base.with_extended_timestamp(Some(seconds as u32), None, None)?);
    }
    // DOS clamps dates before 1980 and UT's signed Unix time range ends in 2038.
    // Use a widely understood 64-bit Windows FILETIME field for these uncommon
    // dates rather than silently changing an imported archival file timestamp.
    const EPOCH_TICKS: i128 = 116_444_736_000_000_000;
    let ticks =
        EPOCH_TICKS + i128::from(seconds) * 10_000_000 + i128::from(meta.mtime_nsec()) / 100;
    let ticks = u64::try_from(ticks)
        .ok()
        .filter(|ticks| *ticks != 0)
        .context("File modification time is outside the ZIP timestamp range")?;
    let options = base.with_ntfs_times(ticks, 0, 0)?;
    if (0..=i64::from(i32::MAX)).contains(&seconds) {
        Ok(options.with_extended_timestamp(Some(seconds as u32), None, None)?)
    } else {
        Ok(options)
    }
}

fn write_zip_entry(writer: &mut ZipWriter<BufWriter<File>>, tree: &Path, rel: &Path) -> Result<()> {
    let path = tree.join(rel);
    let meta = regular_or_dir(&path)?;
    let name = rel
        .to_str()
        .context("Backup ZIP entry names must be valid UTF-8")?;
    let options = zip_options(&meta)?;
    if meta.is_dir() {
        writer.add_directory(name, options)?;
        let mut names = fs::read_dir(&path)?
            .map(|entry| entry.map(|item| item.file_name()))
            .collect::<io::Result<Vec<_>>>()?;
        names.sort();
        for child in names {
            write_zip_entry(writer, tree, &rel.join(child))?;
        }
    } else {
        let mut source = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&path)?;
        if !FileState::of(&meta).matches(&source.metadata()?) {
            return Err(changed(&path));
        }
        writer.start_file(name, options)?;
        let copied = io::copy(
            &mut (&mut source).take(meta.len().saturating_add(1)),
            writer,
        )?;
        if copied != meta.len() || !FileState::of(&meta).matches(&source.metadata()?) {
            return Err(changed(&path));
        }
    }
    Ok(())
}

fn write_staged_zip(tree: &Path, zip: &Path, with_metadata: bool) -> Result<()> {
    let mut writer = ZipWriter::new(BufWriter::new(private_file(zip)?));
    for root in ["data", "conf", snapshot::MANIFEST] {
        write_zip_entry(&mut writer, tree, Path::new(root))?;
    }
    if with_metadata {
        write_zip_entry(&mut writer, tree, Path::new(ABOUT))?;
    }
    let mut file = writer.finish()?;
    file.flush()?;
    file.get_ref().sync_all()?;
    Ok(())
}

fn verify_round_trip_mtimes(tree: &Path, check: &Path, files: &[PathBuf]) -> Result<()> {
    for relative in files {
        let staged = fs::metadata(tree.join(relative))?.mtime();
        let unpacked = fs::metadata(check.join(relative))?.mtime();
        if staged != unpacked {
            bail!(
                "Backup timestamp did not survive ZIP verification: {}",
                relative.display()
            );
        }
    }
    Ok(())
}

pub fn checksum_path(archive: &Path) -> PathBuf {
    let mut path = archive.as_os_str().to_owned();
    path.push(".sha256");
    PathBuf::from(path)
}

fn command_ok(command: &mut Command, description: &str) -> Result<()> {
    let output = command
        .env_remove("ZIPOPT")
        .env_remove("ZIP")
        .env_remove("UNZIPOPT")
        .env_remove("UNZIP")
        .output()
        .with_context(|| description.to_owned())?;
    if !output.status.success() {
        bail!(
            "{description}: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

fn publish(
    staged_zip: &Path,
    staged_checksum: &Path,
    requested: &Path,
    archive_hash: &str,
) -> Result<PathBuf> {
    let stem = requested
        .file_stem()
        .and_then(|s| s.to_str())
        .context("Missing backup filename")?;
    for i in 0..1000 {
        let out = if i == 0 {
            requested.to_path_buf()
        } else {
            requested.with_file_name(format!("{stem} ({i}).zip"))
        };
        let sidecar = checksum_path(&out);
        // Even dangling symlinks are collisions; do not overwrite or follow them.
        match fs::symlink_metadata(&out) {
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        match fs::symlink_metadata(&sidecar) {
            Ok(_) => continue,
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        let filename = supported_name(out.file_name().context("Missing backup filename")?)?;
        {
            let mut checksum = private_file(staged_checksum)?;
            writeln!(checksum, "{archive_hash}  {filename}")?;
            checksum.sync_all()?;
        }
        // Same-filesystem hard links publish the completed files without any window
        // during which the visible ZIP is partial, and without clobbering another backup.
        // Publish the sidecar first, then the ZIP; remove our sidecar if ZIP publication fails.
        let linked = fs::hard_link(staged_checksum, &sidecar);
        if let Err(error) = linked {
            fs::remove_file(staged_checksum)?;
            if error.kind() == io::ErrorKind::AlreadyExists {
                continue;
            }
            return Err(error).context("publishing the backup checksum");
        }
        if let Err(error) = fs::hard_link(staged_zip, &out) {
            // An external sync tool may have replaced the pathname after our
            // hard link was created. Never remove another process's checksum.
            let ours = fs::metadata(staged_checksum)?;
            match fs::symlink_metadata(&sidecar) {
                Ok(current) if current.dev() == ours.dev() && current.ino() == ours.ino() => {
                    fs::remove_file(&sidecar).context("removing unpublished backup checksum")?
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                _ => bail!(
                    "The published checksum name changed concurrently; it has been left untouched."
                ),
            }
            fs::remove_file(staged_checksum)?;
            if error.kind() == io::ErrorKind::AlreadyExists {
                continue;
            }
            return Err(error).context("publishing the verified backup");
        }
        File::open(parent_path(&out)?)?.sync_all()
            .context("The verified files were published, but their directory could not be synchronized. Keep the files and retry verification before relying on them.")?;
        return Ok(out);
    }
    bail!("could not allocate a unique backup filename")
}

/// Prepare the existing-or-new advisory lock without following links or truncating it.
/// PHP takes shared locks on the same inode before accessing wiki files.
pub fn prepare_request_lock(path: &Path) -> Result<()> {
    open_request_lock(path).map(drop)
}

fn open_request_lock(path: &Path) -> Result<File> {
    match fs::symlink_metadata(path) {
        Ok(meta) if !meta.is_file() => bail!("Wiki request lock is not a regular file"),
        Ok(_) => (),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e.into()),
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .context("opening wiki request lock")?;
    let meta = file.metadata()?;
    // SAFETY: geteuid has no arguments and always returns the effective account ID.
    let uid = unsafe { libc::geteuid() };
    let current = fs::symlink_metadata(path)?;
    if !meta.is_file()
        || meta.nlink() != 1
        || meta.uid() != uid
        || !FileState::of(&meta).matches(&current)
    {
        bail!("Wiki request lock was replaced or has unsafe ownership");
    }
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    Ok(file)
}

struct RequestCaptureLock(File);

impl Drop for RequestCaptureLock {
    fn drop(&mut self) {
        // Explicitly release before closing. This also avoids retaining the
        // advisory lock in a transient forked descriptor from another thread.
        // SAFETY: the file owns a live descriptor for the acquired lock.
        unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}

fn acquire_request_lock(path: &Path) -> Result<RequestCaptureLock> {
    let file = open_request_lock(path)?;
    loop {
        // SAFETY: file owns a live descriptor; flock blocks until readers release it.
        let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
        if result == 0 {
            return Ok(RequestCaptureLock(file));
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error).context("pausing wiki requests while the backup is captured");
        }
    }
}

/// Capture data/ and conf/ in a private staging tree under the same request lock as
/// PHP. Release the lock before ZIP compression and round-trip verification.
pub fn create_archive_with_lock(
    wiki: &Path,
    requested: &Path,
    snapshot_metadata: Option<&dyn Fn(usize) -> String>,
    request_lock: &Path,
) -> Result<(PathBuf, usize)> {
    create_archive(wiki, requested, snapshot_metadata, Some(request_lock))
}

/// The callback, if supplied, produces a SNAPSHOT.txt using the number of captured wiki files.
fn create_archive(
    wiki: &Path,
    requested: &Path,
    snapshot_metadata: Option<&dyn Fn(usize) -> String>,
    request_lock: Option<&Path>,
) -> Result<(PathBuf, usize)> {
    if requested.extension().and_then(|s| s.to_str()) != Some("zip") {
        bail!("Archive filename must end in .zip");
    }
    supported_name(requested.file_name().context("Missing archive filename")?)?;
    if !regular_or_dir(wiki)?.is_dir() {
        bail!("Wiki data root isn't a directory");
    }
    let wiki = fs::canonicalize(wiki)?;
    let output_dir = prepare_output(parent_path(requested)?, &wiki)?;
    let requested = output_dir.join(requested.file_name().context("Missing archive filename")?);
    let private = PrivateStage::create(&output_dir)?;
    let tree = private.0.join("payload");
    private_dir(&tree)?;

    {
        let _request_guard = request_lock.map(acquire_request_lock).transpose()?;
        let before = capture(&wiki, Some(&tree))?;
        let after = capture(&wiki, None)?;
        if before != after {
            bail!("Wiki files changed during backup. Retry when the wiki is idle.");
        }
    }
    let files = snapshot::list_files(&tree)?;
    let count = files.len();
    if let Some(metadata) = snapshot_metadata {
        let mut file = private_file(&tree.join(ABOUT))?;
        file.write_all(metadata(count).as_bytes())?;
    }
    if snapshot::write_manifest(&tree)? != count {
        bail!("Unexpected file count in staged backup manifest");
    }
    fs::set_permissions(
        tree.join(snapshot::MANIFEST),
        fs::Permissions::from_mode(0o600),
    )?;
    let staged_zip = private.0.join("archive.zip");
    // Space for an incompressible ZIP plus its independent verification tree.
    let payload_size = files.iter().try_fold(0u64, |size, rel| -> Result<u64> {
        size.checked_add(fs::metadata(tree.join(rel))?.len())
            .context("Backup data size overflow")
    })?;
    let manifest_size = fs::metadata(tree.join(snapshot::MANIFEST))?.len();
    let about_size = if snapshot_metadata.is_some() {
        fs::metadata(tree.join(ABOUT))?.len()
    } else {
        0
    };
    let total = payload_size
        .checked_add(manifest_size)
        .and_then(|n| n.checked_add(about_size))
        .context("Backup data size overflow")?;
    let required = total
        .checked_mul(2)
        .and_then(|n| n.checked_add(total / 100))
        .context("Backup verification would exceed addressable storage")?;
    archive::ensure_staging_space(
        &private.0,
        required,
        (count as u64).saturating_mul(2).saturating_add(4),
    )?;
    write_staged_zip(&tree, &staged_zip, snapshot_metadata.is_some())
        .context("Creating the staged backup ZIP")?;
    command_ok(
        Command::new("/usr/bin/unzip")
            .args(["-tq"])
            .arg(&staged_zip),
        "Checking the staged backup ZIP CRC",
    )?;

    let entries = archive::inspect_archive(&staged_zip)?;
    let check = private.0.join("verification");
    archive::extract_archive(&staged_zip, &check, &entries)?;
    let verification = snapshot::verify_tree(&check)?;
    verify_round_trip_mtimes(&tree, &check, &files)?;
    if !verification.ok()
        || (snapshot_metadata.is_some() && verification.metadata_unchecked)
        || fs::read(check.join(snapshot::MANIFEST))? != fs::read(tree.join(snapshot::MANIFEST))?
        || (snapshot_metadata.is_some()
            && fs::read(check.join(ABOUT))? != fs::read(tree.join(ABOUT))?)
    {
        bail!("Backup content did not match the staged files after compression");
    }
    let sum = snapshot::sha256_file(&staged_zip)?;
    File::open(&staged_zip)?.sync_all()?;
    let out = publish(
        &staged_zip,
        &private.0.join("archive.zip.sha256"),
        &requested,
        &sum,
    )?;
    Ok((out, count))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        os::unix::fs::symlink,
        time::{Duration, UNIX_EPOCH},
    };

    const DRAFT: &str = "data/cache/a/a123456789abcdef0123456789abcdef.draft";
    const DRAFT_INDEX: &str = "data/cache/a/a123456789abcdef0123456789abcdef.aw-drafts";
    const IGNORED: [&str; 6] = [
        "data/cache/a/other.draft",
        "data/cache/a/b123456789abcdef0123456789abcdef.draft",
        "data/cache/a/a123456789abcdef0123456789abcdef.xhtml",
        "data/cache/other/a123456789abcdef0123456789abcdef.draft",
        "data/tmp/session",
        "data/locks/page.lock",
    ];

    fn write(root: &Path, rel: &str, contents: &[u8]) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn sample() -> (PrivateStage, PathBuf, PathBuf) {
        let root = PrivateStage::create(&std::env::temp_dir()).unwrap();
        let wiki = root.0.join("wiki");
        let destination = root.0.join("backups");
        write(&wiki, "conf/local.php", b"<?php");
        write(&wiki, "data/pages/test note.txt", b"saved content");
        (root, wiki, destination)
    }

    fn entries(zip: &Path) -> Vec<String> {
        archive::inspect_archive(zip)
            .unwrap()
            .into_iter()
            .map(|entry| entry.name)
            .collect()
    }

    #[test]
    fn verified_archive_contains_only_preservable_payload() {
        let (root, wiki, destination) = sample();
        write(&wiki, DRAFT, b"saved draft");
        write(&wiki, DRAFT_INDEX, b"[\"test note\"]");
        for rel in IGNORED {
            write(&wiki, rel, b"regenerable contents");
        }
        write(&wiki, "data/media/Greek α.png", &[0, 1, 2, 3]);
        fs::create_dir_all(wiki.join("data/pages/empty")).unwrap();
        let file = File::open(wiki.join(DRAFT)).unwrap();
        let mtime = UNIX_EPOCH + Duration::from_secs(1_700_000_001);
        file.set_times(FileTimes::new().set_modified(mtime))
            .unwrap();

        let (zip, count) = create_archive(
            &wiki,
            &destination.join("backup.zip"),
            Some(&|n| format!("File count: {n}\n")),
            None,
        )
        .unwrap();
        assert_eq!(count, 5);
        assert_eq!(fs::metadata(&zip).unwrap().mode() & 0o777, 0o600);
        let sidecar = checksum_path(&zip);
        assert_eq!(fs::metadata(&sidecar).unwrap().mode() & 0o777, 0o600);
        assert_eq!(
            fs::read_to_string(&sidecar).unwrap(),
            format!("{}  backup.zip\n", snapshot::sha256_file(&zip).unwrap())
        );
        let names = entries(&zip);
        for rel in [
            DRAFT,
            DRAFT_INDEX,
            "data/pages/test note.txt",
            "data/media/Greek α.png",
            "data/pages/empty/",
            ABOUT,
            snapshot::MANIFEST,
        ] {
            assert!(names.iter().any(|n| n == rel), "{rel}: {names:?}");
        }
        for rel in IGNORED {
            assert!(!names.iter().any(|n| n == rel));
        }
        assert!(!names
            .iter()
            .any(|n| n.starts_with("data/tmp/") || n.starts_with("data/locks/")));

        // Use macOS's system unzip as an independent consumer of ZIP timestamps.
        let restored = root.0.join("unpacked");
        command_ok(
            Command::new("/usr/bin/unzip")
                .arg("-q")
                .arg(&zip)
                .arg("-d")
                .arg(&restored),
            "Unpacking test backup",
        )
        .unwrap();
        assert_eq!(
            fs::metadata(restored.join(DRAFT))
                .unwrap()
                .modified()
                .unwrap(),
            mtime
        );
        assert_eq!(fs::read(restored.join(DRAFT)).unwrap(), b"saved draft");
        let app_restored = root.0.join("app-unpacked");
        let inspected = archive::inspect_archive(&zip).unwrap();
        archive::extract_archive(&zip, &app_restored, &inspected).unwrap();
        assert_eq!(
            fs::metadata(app_restored.join(DRAFT))
                .unwrap()
                .modified()
                .unwrap(),
            mtime
        );
        assert_eq!(snapshot::verify_archive_checksum(&zip).unwrap(), Some(true));
        assert!(snapshot::verify_tree(&restored).unwrap().ok());
        let manifest = fs::read_to_string(restored.join(snapshot::MANIFEST)).unwrap();
        assert!(manifest
            .lines()
            .any(|line| line.ends_with("  SNAPSHOT.txt")));
        assert!(destination.read_dir().unwrap().all(|e| {
            !e.unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with(".archivewiki-stage-")
        }));
    }

    #[test]
    fn backup_preserves_pre_1980_and_post_2038_mtimes() {
        let (root, wiki, destination) = sample();
        let before_1980 = UNIX_EPOCH - Duration::from_secs(157_744_739);
        let after_2038 = UNIX_EPOCH + Duration::from_secs(2_209_010_461);
        let fixtures = [
            ("data/media/old.txt", before_1980),
            ("data/media/future.txt", after_2038),
        ];
        for (relative, time) in fixtures {
            write(&wiki, relative, b"archival file timestamp");
            let file = File::open(wiki.join(relative)).unwrap();
            file.set_times(FileTimes::new().set_modified(time))
                .expect("macOS filesystem must support the fixture timestamp");
            assert_eq!(file.metadata().unwrap().modified().unwrap(), time);
        }
        let (zip, count) =
            create_archive(&wiki, &destination.join("timestamp.zip"), None, None).unwrap();
        assert_eq!(count, 4);
        assert_eq!(snapshot::verify_archive_checksum(&zip).unwrap(), Some(true));
        let check = root.0.join("timestamp-check");
        archive::extract_archive(&zip, &check, &archive::inspect_archive(&zip).unwrap()).unwrap();
        for (relative, time) in fixtures {
            assert_eq!(
                fs::metadata(check.join(relative))
                    .unwrap()
                    .modified()
                    .unwrap(),
                time,
                "{relative}"
            );
        }
        assert!(snapshot::verify_tree(&check).unwrap().ok());
    }

    #[test]
    fn backup_collision_does_not_replace_existing_zip_or_sidecar() {
        let (_root, wiki, destination) = sample();
        fs::create_dir_all(&destination).unwrap();
        fs::write(destination.join("backup.zip"), b"previous").unwrap();
        fs::write(
            destination.join("backup (1).zip.sha256"),
            b"orphan checksum",
        )
        .unwrap();
        symlink(
            destination.join("nonexistent"),
            destination.join("backup (2).zip"),
        )
        .unwrap();
        let (zip, count) =
            create_archive(&wiki, &destination.join("backup.zip"), None, None).unwrap();
        assert_eq!(count, 2);
        assert_eq!(zip.file_name().unwrap(), "backup (3).zip");
        assert_eq!(
            fs::read(destination.join("backup.zip")).unwrap(),
            b"previous"
        );
        assert_eq!(
            fs::read(destination.join("backup (1).zip.sha256")).unwrap(),
            b"orphan checksum"
        );
        assert!(destination
            .join("backup (2).zip")
            .symlink_metadata()
            .unwrap()
            .is_symlink());
        let sidecar_text = fs::read_to_string(checksum_path(&zip)).unwrap();
        assert!(sidecar_text.ends_with("  backup (3).zip\n"));
        assert!(!entries(&zip).iter().any(|name| name == ABOUT));
    }

    #[test]
    fn unsafe_source_never_publishes_an_archive() {
        let (_root, wiki, destination) = sample();
        let requested = destination.join("backup.zip");
        let path = wiki.join("data/pages/linked.txt");
        symlink(wiki.join("conf/local.php"), &path).unwrap();
        assert!(create_archive(&wiki, &requested, None, None).is_err());
        fs::remove_file(&path).unwrap();

        let handle = CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: path is a valid, NUL-terminated string in our private fixture.
        assert_eq!(unsafe { libc::mkfifo(handle.as_ptr(), 0o600) }, 0);
        assert!(create_archive(&wiki, &requested, None, None).is_err());
        fs::remove_file(path).unwrap();
        write(&wiki, "data/pages/unreadable\nname.txt", b"unsupported");
        assert!(create_archive(&wiki, &requested, None, None).is_err());
        assert_eq!(destination.read_dir().unwrap().count(), 0);
        assert!(!checksum_path(&requested).exists());
    }

    #[test]
    fn refuses_missing_top_dir_source_symlink_and_recursive_destination() {
        let (root, wiki, destination) = sample();
        let linked = root.0.join("linked");
        symlink(&wiki, &linked).unwrap();
        assert!(create_archive(&linked, &destination.join("backup.zip"), None, None).is_err());
        let nested = wiki.join("data/pages/backups");
        assert!(create_archive(&wiki, &nested.join("backup.zip"), None, None).is_err());
        assert!(!nested.exists());
        fs::remove_dir_all(wiki.join("conf")).unwrap();
        assert!(create_archive(&wiki, &destination.join("backup.zip"), None, None).is_err());
        assert_eq!(destination.read_dir().unwrap().count(), 0);
    }

    #[test]
    fn inventory_detects_content_changes() {
        let (_root, wiki, _destination) = sample();
        let before = capture(&wiki, None).unwrap();
        write(
            &wiki,
            "data/pages/test note.txt",
            b"saved content has changed",
        );
        let after = capture(&wiki, None).unwrap();
        assert_ne!(before, after);
    }

    #[test]
    fn request_lock_waits_for_reader_and_releases_before_compression() {
        let (root, wiki, destination) = sample();
        let request_lock = root.0.join("preservation.lock");
        prepare_request_lock(&request_lock).unwrap();
        let reader = File::open(&request_lock).unwrap();
        // SAFETY: reader owns a valid file descriptor.
        assert_eq!(unsafe { libc::flock(reader.as_raw_fd(), libc::LOCK_SH) }, 0);
        let (tx, rx) = std::sync::mpsc::channel();
        let request = destination.join("backup.zip");
        let lock_copy = request_lock.clone();
        let thread = std::thread::spawn(move || {
            let metadata = |n| {
                // The creation routine should release the lock before producing metadata.
                let observer = File::open(&lock_copy).unwrap();
                // SAFETY: observer owns a valid descriptor.
                assert_eq!(
                    unsafe { libc::flock(observer.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) },
                    0
                );
                format!("{n} files")
            };
            tx.send(create_archive_with_lock(
                &wiki,
                &request,
                Some(&metadata),
                &lock_copy,
            ))
            .unwrap();
        });
        assert!(matches!(
            rx.recv_timeout(Duration::from_millis(200)),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        ));
        // SAFETY: the reader still owns the live shared-lock descriptor.
        assert_eq!(unsafe { libc::flock(reader.as_raw_fd(), libc::LOCK_UN) }, 0);
        drop(reader);
        assert!(rx.recv_timeout(Duration::from_secs(20)).unwrap().is_ok());
        thread.join().unwrap();
        assert_eq!(fs::metadata(&request_lock).unwrap().mode() & 0o777, 0o600);
        fs::remove_file(&request_lock).unwrap();
        symlink(root.0.join("wiki/conf/local.php"), &request_lock).unwrap();
        assert!(prepare_request_lock(&request_lock).is_err());
    }
}
