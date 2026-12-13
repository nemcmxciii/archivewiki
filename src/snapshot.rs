//! SHA-256 manifests for ArchiveWiki backups and snapshots.
//! The manifest uses the standard `<hex>  <relative path>` checksum format.
//! To verify a manifest independently: `shasum -a 256 -c MANIFEST.sha256`.

use anyhow::{Context, Result};
use icu_normalizer::ComposingNormalizer;
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
};

pub const MANIFEST: &str = "MANIFEST.sha256";
pub const METADATA: &str = "SNAPSHOT.txt";
pub const TOP_DIRS: [&str; 2] = ["data", "conf"];

// Open the exact regular file, not a final-component symlink or a device/FIFO.
// Parent directories of staged content are independently inspected by collect_tree.
fn open_regular(p: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    if !fs::symlink_metadata(p)?.file_type().is_file() {
        return Err(invalid_data(format!("not a regular file: {}", p.display())));
    }
    let file = options.open(p)?;
    if !file.metadata()?.file_type().is_file() {
        return Err(invalid_data(format!("not a regular file: {}", p.display())));
    }
    Ok(file)
}

pub fn sha256_file(p: &Path) -> Result<String> {
    let mut f = open_regular(p).with_context(|| format!("opening {}", p.display()))?;
    let initial = f.metadata()?;
    let mut h = Sha256::new();
    let read = io::copy(&mut (&mut f).take(initial.len().saturating_add(1)), &mut h)
        .with_context(|| format!("hashing {}", p.display()))?;
    let stable = |m: &fs::Metadata| {
        (
            m.dev(),
            m.ino(),
            m.mode(),
            m.len(),
            m.mtime(),
            m.mtime_nsec(),
            m.ctime(),
            m.ctime_nsec(),
        )
    };
    if read != initial.len()
        || stable(&initial) != stable(&f.metadata()?)
        || stable(&initial) != stable(&fs::symlink_metadata(p)?)
    {
        anyhow::bail!("File changed while it was being verified: {}", p.display());
    }
    Ok(format!("{:x}", h.finalize()))
}

fn normalized_sha256(expected: &str) -> Result<String> {
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        anyhow::bail!("expected SHA-256 must contain exactly 64 hexadecimal characters");
    }
    Ok(expected.to_ascii_lowercase())
}

pub fn verify_sha256(p: &Path, expected: &str) -> Result<()> {
    let expected = normalized_sha256(expected.trim())?;
    let got = sha256_file(p)?;
    if got != expected {
        anyhow::bail!("SHA-256 mismatch: expected {expected}, got {got}");
    }
    Ok(())
}

/// Compare an archive to its adjacent .sha256 file, when that file exists.
/// New sidecars bind the checksum to the exact archive basename; a single bare
/// hash is accepted for legacy snapshots. Extra records and links are rejected.
pub fn verify_archive_checksum(archive: &Path) -> Result<Option<bool>> {
    if !fs::symlink_metadata(archive)?.file_type().is_file() {
        anyhow::bail!("The archive must be a regular file");
    }
    let mut sidecar = archive.as_os_str().to_owned();
    sidecar.push(".sha256");
    let sidecar = PathBuf::from(sidecar);
    match fs::symlink_metadata(&sidecar) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).context("Checking the .sha256 file beside the zip"),
        Ok(meta) if !meta.file_type().is_file() => {
            anyhow::bail!("The .sha256 file beside the zip must be a regular file")
        }
        Ok(_) => {}
    }
    let mut text = String::new();
    // A single ordinary checksum line and basename fit comfortably in this limit.
    open_regular(&sidecar)?
        .take(4097)
        .read_to_string(&mut text)
        .context("Reading the .sha256 file beside the zip")?;
    if text.len() > 4096 {
        anyhow::bail!("The .sha256 file beside the zip is too large");
    }
    let mut lines = text.lines();
    let line = lines
        .next()
        .context("The .sha256 file beside the zip is empty")?;
    if lines.next().is_some() {
        anyhow::bail!("The .sha256 file beside the zip must contain exactly one checksum");
    }
    let hash = if line.len() == 64 {
        line
    } else {
        let (hash, suffix) = line
            .get(..64)
            .zip(line.get(64..))
            .context("The .sha256 file beside the zip is not a valid checksum record")?;
        let filename = archive
            .file_name()
            .and_then(|name| name.to_str())
            .context("The archive has no UTF-8 filename")?;
        if suffix != format!("  {filename}") && suffix != format!(" *{filename}") {
            anyhow::bail!("The .sha256 file does not name this exact zip file ({filename})");
        }
        hash
    };
    let expected = normalized_sha256(hash)
        .context("The .sha256 file beside the zip does not contain a valid checksum")?;
    Ok(Some(sha256_file(archive)? == expected))
}

fn invalid_data(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// Portable, conservative collision key: fold case and canonical Unicode spellings
/// without changing any stored path. APFS can alias different spellings on lookup;
/// all subsequent checks still compare exact names from the actual staged tree.
pub(crate) fn path_alias_key(path: &str) -> String {
    let folded = path.to_uppercase().to_lowercase();
    ComposingNormalizer::new_nfc()
        .normalize(&folded)
        .into_owned()
}

/// Match the supported macOS path limit and bound recursive traversal.
pub(crate) fn check_path_bounds(path: &str) -> bool {
    path.len() < 1024 && path.split('/').count() <= 128
}

fn validate_payload_path(path: &str) -> io::Result<()> {
    if !check_path_bounds(path) {
        return Err(invalid_data("archive path is too long or deeply nested"));
    }
    let mut parts = path.split('/');
    let top = parts.next().unwrap_or_default();
    if !TOP_DIRS.contains(&top) || !path.contains('/') {
        return Err(invalid_data(format!("unsafe payload path: {path:?}")));
    }
    if parts.any(|part| {
        part.is_empty()
            || part == "."
            || part == ".."
            || part
                .chars()
                .any(|c| c.is_control() || matches!(c, '\\' | '*' | '?' | '[' | ']'))
    }) {
        return Err(invalid_data(format!("unsafe payload path: {path:?}")));
    }
    Ok(())
}

/// Track filesystem spellings by parent node and component, not duplicated
/// full path prefixes. This detects aliases in any ancestor while keeping
/// memory proportional to the distinct path components, not depth squared.
#[derive(Default)]
pub(crate) struct PathAliases {
    children: HashMap<(usize, String), (usize, String)>,
}

impl PathAliases {
    pub(crate) fn record(&mut self, path: &str) -> io::Result<()> {
        let mut parent = 0;
        for component in path.split('/') {
            let key = (parent, path_alias_key(component));
            let next_node = self.children.len() + 1;
            match self.children.entry(key) {
                std::collections::hash_map::Entry::Occupied(entry) => {
                    let (node, previous) = entry.get();
                    if previous != component {
                        return Err(invalid_data(format!(
                            "ambiguous path spellings at {path:?}: {previous:?} and {component:?}"
                        )));
                    }
                    parent = *node;
                }
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert((next_node, component.to_owned()));
                    parent = next_node;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn node_count(&self) -> usize {
        self.children.len()
    }
}

#[derive(Default)]
struct Tree {
    payload: BTreeMap<String, PathBuf>,
    metadata: Option<PathBuf>,
    manifest: Option<PathBuf>,
}

fn entry_name(entry: &fs::DirEntry) -> io::Result<String> {
    entry
        .file_name()
        .into_string()
        .map_err(|_| invalid_data("archive contains a filename that is not valid UTF-8"))
}

fn walk(
    root: &Path,
    rel: &str,
    files: &mut BTreeMap<String, PathBuf>,
    aliases: &mut PathAliases,
) -> io::Result<()> {
    for entry in fs::read_dir(root.join(rel))? {
        let entry = entry?;
        let path = format!("{rel}/{}", entry_name(&entry)?);
        validate_payload_path(&path)?;
        aliases.record(&path)?;
        let ty = entry.file_type()?; // does not follow symlinks
        if ty.is_dir() {
            walk(root, &path, files, aliases)?;
        } else if ty.is_file() {
            files.insert(path.clone(), root.join(&path));
        } else {
            return Err(invalid_data(format!(
                "archive contains a non-regular entry: {path:?}"
            )));
        }
    }
    Ok(())
}

fn collect_tree(root: &Path) -> io::Result<Tree> {
    if !fs::symlink_metadata(root)?.file_type().is_dir() {
        return Err(invalid_data(
            "archive staging root must be a real directory",
        ));
    }
    let mut tree = Tree::default();
    let mut aliases = PathAliases::default();
    let mut present = [false; TOP_DIRS.len()];
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry_name(&entry)?;
        let ty = entry.file_type()?;
        if let Some(index) = TOP_DIRS.iter().position(|top| *top == name) {
            if !ty.is_dir() {
                return Err(invalid_data(format!(
                    "archive {name} must be a real directory"
                )));
            }
            present[index] = true;
            aliases.record(&name)?;
            walk(root, &name, &mut tree.payload, &mut aliases)?;
        } else if name == MANIFEST || name == METADATA {
            if !ty.is_file() {
                return Err(invalid_data(format!(
                    "archive {name} must be a regular file"
                )));
            }
            if name == MANIFEST {
                tree.manifest = Some(entry.path());
            } else {
                tree.metadata = Some(entry.path());
            }
        } else {
            return Err(invalid_data(format!(
                "unexpected top-level archive entry: {name:?}"
            )));
        }
    }
    for (top, exists) in TOP_DIRS.into_iter().zip(present) {
        if !exists {
            return Err(invalid_data(format!(
                "archive is missing the {top} directory"
            )));
        }
    }
    Ok(tree)
}

/// All regular files beneath the exact data and conf roots, sorted and relative
/// to root. SNAPSHOT.txt, when present, must be regular but is not payload.
pub fn list_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    Ok(collect_tree(root)?
        .payload
        .into_keys()
        .map(PathBuf::from)
        .collect())
}

/// Write SHA-256 records for all payload files and SNAPSHOT.txt if present.
/// Return the number of payload files (compatible with earlier snapshot counts).
pub fn write_manifest(root: &Path) -> Result<usize> {
    let tree = collect_tree(root)?;
    if tree.manifest.is_some() {
        anyhow::bail!("refusing to overwrite an existing {MANIFEST}");
    }
    let count = tree.payload.len();
    let mut files = tree.payload;
    if let Some(metadata) = tree.metadata {
        files.insert(METADATA.to_string(), metadata);
    }
    let manifest = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(root.join(MANIFEST))?;
    let mut writer = BufWriter::new(manifest);
    for (relative, actual) in files {
        let hash = sha256_file(&actual)?;
        writeln!(writer, "{hash}  {relative}")?;
    }
    writer.flush()?;
    Ok(count)
}

#[derive(Debug, Default)]
pub struct Verification {
    pub checked: usize,
    pub changed: Vec<String>,
    pub missing: Vec<String>,
    pub extra: Vec<String>,
    /// Older snapshots wrote SNAPSHOT.txt after the manifest, leaving it out.
    pub metadata_unchecked: bool,
}

impl Verification {
    pub fn ok(&self) -> bool {
        self.changed.is_empty() && self.missing.is_empty() && self.extra.is_empty()
    }
}

// A legitimate manifest has one record per payload file, plus at most one
// metadata record. Leave room to report meaningful missing-file damages, but
// don't store an unbounded dictionary of nonexistent paths from an untrusted ZIP.
const MAX_UNMATCHED_MANIFEST_RECORDS: usize = 4096;
const MAX_MANIFEST_RECORD_BYTES: usize = 64 + 2 + 1024 + 2;

fn parse_manifest(
    reader: &mut impl BufRead,
    record_limit: usize,
) -> Result<BTreeMap<String, String>> {
    let mut expected = BTreeMap::new();
    let mut aliases = PathAliases::default();
    let mut line = String::new();
    loop {
        line.clear();
        let amount = (&mut *reader)
            .take((MAX_MANIFEST_RECORD_BYTES + 1) as u64)
            .read_line(&mut line)
            .context("reading MANIFEST.sha256")?;
        if amount == 0 {
            break;
        }
        if amount > MAX_MANIFEST_RECORD_BYTES {
            anyhow::bail!("MANIFEST.sha256 contains an oversized checksum record.");
        }
        if expected.len() >= record_limit {
            anyhow::bail!(
                "MANIFEST.sha256 lists too many paths not accounted for in this archive."
            );
        }
        // Accept LF, CRLF and a final unterminated legacy checksum record.
        if line.ends_with('\n') {
            line.pop();
            if line.ends_with('\r') {
                line.pop();
            }
        }
        let (hash, path) = line
            .split_once("  ")
            .context("invalid entry in MANIFEST.sha256")?;
        let hash = normalized_sha256(hash).context("invalid SHA-256 value in MANIFEST.sha256")?;
        if path != METADATA {
            validate_payload_path(path).context("invalid path in MANIFEST.sha256")?;
        }
        aliases
            .record(path)
            .context("ambiguous paths in MANIFEST.sha256")?;
        if expected.insert(path.to_string(), hash).is_some() {
            anyhow::bail!("duplicate path in MANIFEST.sha256: {path:?}");
        }
    }
    for path in expected.keys() {
        let mut prefix = path.as_str();
        while let Some((parent, _)) = prefix.rsplit_once('/') {
            if expected.contains_key(parent) {
                anyhow::bail!("file is also a directory in MANIFEST.sha256: {parent:?}");
            }
            prefix = parent;
        }
    }
    Ok(expected)
}

#[cfg(test)]
fn manifest_entries(text: &str) -> Result<BTreeMap<String, String>> {
    parse_manifest(&mut io::Cursor::new(text), usize::MAX)
}

fn verify_manifest(tree: &Tree) -> Result<Verification> {
    let manifest = tree
        .manifest
        .as_ref()
        .context("this folder has no MANIFEST.sha256")?;
    let limit = tree
        .payload
        .len()
        .saturating_add(1)
        .saturating_add(MAX_UNMATCHED_MANIFEST_RECORDS);
    let expected = parse_manifest(&mut BufReader::new(open_regular(manifest)?), limit)?;
    let mut v = Verification::default();
    // Match literal names against the scanned regular-file tree first. Never open
    // a path supplied by the untrusted manifest, even if the filesystem accepts it.
    for (path, want) in &expected {
        let actual = if path == METADATA {
            tree.metadata.as_ref()
        } else {
            tree.payload.get(path)
        };
        let Some(actual) = actual else {
            v.missing.push(path.clone());
            continue;
        };
        v.checked += 1;
        if &sha256_file(actual)? != want {
            v.changed.push(path.clone());
        }
    }
    for path in tree.payload.keys() {
        if !expected.contains_key(path) {
            v.extra.push(path.clone());
        }
    }
    v.metadata_unchecked = tree.metadata.is_some() && !expected.contains_key(METADATA);
    Ok(v)
}

/// Compare the already-staged regular-file tree with MANIFEST.sha256.
pub fn verify_tree(root: &Path) -> Result<Verification> {
    verify_manifest(&collect_tree(root)?)
}

/// Verification of both layers. A legacy archive without checksums can be safely
/// unpacked but cannot prove original fixity; this is distinct from a mismatch.
#[derive(Debug)]
pub struct ArchiveVerification {
    pub archive_checksum: Option<bool>,
    pub manifest: Option<Verification>,
    pub files: usize,
}

impl ArchiveVerification {
    pub fn ok(&self) -> bool {
        self.archive_checksum != Some(false) && self.manifest.as_ref().is_none_or(Verification::ok)
    }

    pub fn has_recorded_checksums(&self) -> bool {
        self.archive_checksum.is_some() || self.manifest.is_some()
    }

    pub fn report(&self) -> String {
        let mut report = match self.archive_checksum {
            Some(true) => String::from("The zip file matches its saved checksum.\n"),
            Some(false) => String::from("This zip does not match its saved checksum. It may have been changed or damaged.\n"),
            None => String::from("No .sha256 file was found beside the zip; the whole zip could not be compared with a saved checksum.\n"),
        };
        report.push_str(&format!(
            "{} wiki files could be safely unpacked.\n",
            self.files
        ));
        if let Some(v) = &self.manifest {
            report.push_str(&format!(
                "{} files checked against MANIFEST.sha256.\n",
                v.checked
            ));
            if v.ok() {
                report.push_str("Every listed file matches its checksum, and there are no unexpected wiki files.\n");
            }
            if v.metadata_unchecked {
                report.push_str("SNAPSHOT.txt is not listed in this legacy manifest.");
                if self.archive_checksum == Some(true) {
                    report.push_str(" The matching whole-zip checksum still covers it.\n");
                } else {
                    report.push_str(" Its original contents could not be verified.\n");
                }
            }
            for (label, paths) in [
                ("Changed", &v.changed),
                ("Missing", &v.missing),
                ("Unexpected extra", &v.extra),
            ] {
                if !paths.is_empty() {
                    report.push_str(&format!("\n{label} ({}):\n", paths.len()));
                    for path in paths.iter().take(8) {
                        report.push_str(&format!("  {path}\n"));
                    }
                    if paths.len() > 8 {
                        report.push_str(&format!("  …and {} more\n", paths.len() - 8));
                    }
                }
            }
        } else {
            report.push_str(
                "No MANIFEST.sha256 was found; individual file checksums were not available.\n",
            );
        }
        if !self.has_recorded_checksums() {
            report.push_str("This archive has no recorded checksums. Its structure could be checked, but its original contents cannot be verified.\n");
        }
        report
    }
}

/// Verify a safely unpacked archive after checking its optional sidecar against the
/// zip. Missing integrity metadata is reported separately for legacy backups;
/// present-but-invalid metadata, unsafe entries and checksum mismatches never pass.
pub fn verify_staged_archive(
    root: &Path,
    archive_checksum: Option<bool>,
) -> Result<ArchiveVerification> {
    let tree = collect_tree(root)?;
    let manifest = if tree.manifest.is_some() {
        Some(verify_manifest(&tree)?)
    } else {
        None
    };
    Ok(ArchiveVerification {
        archive_checksum,
        manifest,
        files: tree.payload.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("aw-snap-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn sample(root: &Path) {
        fs::create_dir_all(root.join("data/pages/people")).unwrap();
        fs::create_dir_all(root.join("data/media")).unwrap();
        fs::create_dir_all(root.join("conf")).unwrap();
        fs::write(root.join("data/pages/start.txt"), "hello\n").unwrap();
        fs::write(
            root.join("data/pages/people/jane doe.txt"),
            "Jane — née Smith\n",
        )
        .unwrap();
        fs::write(root.join("data/media/blob.bin"), vec![7u8; 100_000]).unwrap();
        fs::write(root.join("conf/local.php"), "<?php\n").unwrap();
    }

    #[test]
    fn sha256_matches_known_value() {
        let d = temp("known");
        fs::write(d.join("abc.txt"), "abc").unwrap();
        assert_eq!(
            sha256_file(&d.join("abc.txt")).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn manifest_then_verify_is_clean() {
        let d = temp("clean");
        sample(&d);
        assert_eq!(write_manifest(&d).unwrap(), 4);
        let v = verify_tree(&d).unwrap();
        assert!(v.ok(), "{v:?}");
        assert_eq!(v.checked, 4);
    }

    #[test]
    fn detects_changed_missing_and_extra() {
        let d = temp("tamper");
        sample(&d);
        write_manifest(&d).unwrap();
        fs::write(d.join("data/pages/start.txt"), "hello!\n").unwrap();
        fs::remove_file(d.join("conf/local.php")).unwrap();
        fs::write(d.join("data/pages/new.txt"), "x").unwrap();
        let v = verify_tree(&d).unwrap();
        assert!(!v.ok());
        assert_eq!(v.changed, vec!["data/pages/start.txt"]);
        assert_eq!(v.missing, vec!["conf/local.php"]);
        assert_eq!(v.extra, vec!["data/pages/new.txt"]);
    }

    #[test]
    fn missing_manifest_is_an_error() {
        let d = temp("nomanifest");
        sample(&d);
        assert!(verify_tree(&d).is_err());
    }

    #[test]
    fn sha256_verification_rejects_a_mismatch() {
        let d = temp("checksum-mismatch");
        let p = d.join("artifact.bin");
        fs::write(&p, b"artifact").unwrap();
        assert!(verify_sha256(&p, &"0".repeat(64)).is_err());
    }

    #[test]
    fn archive_checksum_distinguishes_missing_invalid_and_mismatched_files() {
        let d = temp("archive-checksum");
        let archive = d.join("my archive.zip");
        let sidecar = d.join("my archive.zip.sha256");
        fs::write(&archive, b"archive").unwrap();
        assert_eq!(verify_archive_checksum(&archive).unwrap(), None);

        for invalid in ["", "not a checksum"] {
            fs::write(&sidecar, invalid).unwrap();
            assert!(verify_archive_checksum(&archive).is_err());
        }

        let checksum = sha256_file(&archive).unwrap().to_uppercase();
        fs::write(&sidecar, format!("{checksum}  my archive.zip\n")).unwrap();
        assert_eq!(verify_archive_checksum(&archive).unwrap(), Some(true));
        fs::write(&archive, b"damaged archive").unwrap();
        assert_eq!(verify_archive_checksum(&archive).unwrap(), Some(false));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn checksum_sidecar_binds_exact_filename_and_rejects_other_records() {
        let d = temp("checksum-binding");
        let archive = d.join("my archive.zip");
        let sidecar = d.join("my archive.zip.sha256");
        fs::write(&archive, b"archive").unwrap();
        let hash = sha256_file(&archive).unwrap();
        for valid in [format!("{hash}\n"), format!("{hash} *my archive.zip\n")] {
            fs::write(&sidecar, valid).unwrap();
            assert_eq!(verify_archive_checksum(&archive).unwrap(), Some(true));
        }
        for invalid in [
            format!("{hash}  other.zip\n"),
            format!("{hash}  My archive.zip\n"),
            format!("{hash}  ./my archive.zip\n"),
            format!("{hash} my archive.zip\n"),
            format!("{hash}  my archive.zip\n{hash}  other.zip\n"),
            format!("{hash}\n\n"),
        ] {
            fs::write(&sidecar, invalid).unwrap();
            assert!(verify_archive_checksum(&archive).is_err());
        }
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn rejects_noncanonical_manifest_paths_and_aliases() {
        let hash = "a".repeat(64);
        for path in [
            "data/../conf/local.php",
            "data/./x",
            "data//x",
            "data/x/",
            "/data/x",
            "data",
            "Data/x",
            "other/x",
            "data/x\\y",
            "data/x[1]",
            "data/x?",
            "data/x*",
            "data/x\t",
            "snapshot.txt",
            "SNAPSHOT.txt/x",
            MANIFEST,
        ] {
            let entry = format!("{hash}  {path}\n");
            assert!(manifest_entries(&entry).is_err(), "accepted {path:?}");
        }

        for (left, right) in [
            ("data/a", "data/a"),
            ("data/A", "data/a"),
            ("data/People/a", "data/people/b"),
            ("data/café/a", "data/cafe\u{301}/b"),
            ("data/straße", "data/STRASSE"),
            ("data/file", "data/file/child"),
        ] {
            let entries = format!("{hash}  {left}\n{hash}  {right}\n");
            assert!(
                manifest_entries(&entries).is_err(),
                "accepted {left:?} and {right:?}"
            );
        }
        for path in [
            format!("data/{}", "x".repeat(4096)),
            format!("data/{}x", "a/".repeat(128)),
        ] {
            assert!(manifest_entries(&format!("{hash}  {path}\n")).is_err());
        }
    }

    #[test]
    fn exact_path_names_are_compared_before_finding_file_content() {
        let d = temp("exact-paths");
        sample(&d);
        write_manifest(&d).unwrap();
        let manifest_path = d.join(MANIFEST);
        let text = fs::read_to_string(&manifest_path).unwrap();
        fs::write(
            &manifest_path,
            text.replace("data/pages/start.txt", "data/pages/START.txt"),
        )
        .unwrap();
        let v = verify_tree(&d).unwrap();
        assert!(!v.ok());
        assert_eq!(v.missing, vec!["data/pages/START.txt"]);
        assert_eq!(v.extra, vec!["data/pages/start.txt"]);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn manifest_covers_new_metadata_but_accepts_legacy_metadata() {
        let d = temp("new-metadata");
        sample(&d);
        fs::write(d.join(METADATA), "Metadata for this snapshot\n").unwrap();
        assert_eq!(write_manifest(&d).unwrap(), 4);
        let v = verify_tree(&d).unwrap();
        assert_eq!(v.checked, 5);
        assert!(v.ok());
        assert!(!v.metadata_unchecked);
        fs::write(d.join(METADATA), "changed metadata").unwrap();
        let v = verify_staged_archive(&d, None).unwrap();
        assert!(!v.ok());
        assert!(v.report().contains("Changed (1):\n  SNAPSHOT.txt"));
        fs::remove_dir_all(&d).unwrap();

        let legacy = temp("legacy-metadata");
        sample(&legacy);
        write_manifest(&legacy).unwrap();
        fs::write(legacy.join(METADATA), "old metadata").unwrap();
        let v = verify_staged_archive(&legacy, None).unwrap();
        assert!(v.ok());
        assert!(v.has_recorded_checksums());
        assert!(v.manifest.as_ref().unwrap().metadata_unchecked);
        assert!(v
            .report()
            .contains("Its original contents could not be verified"));
        let v = verify_staged_archive(&legacy, Some(true)).unwrap();
        assert!(v.report().contains("whole-zip checksum still covers it"));
        fs::remove_dir_all(legacy).unwrap();
    }

    #[test]
    fn reports_structurally_valid_legacy_archive_without_claiming_fixity() {
        let d = temp("legacy-archive");
        sample(&d);
        let v = verify_staged_archive(&d, None).unwrap();
        assert!(v.ok());
        assert!(!v.has_recorded_checksums());
        assert_eq!(v.files, 4);
        assert!(v.report().contains("original contents cannot be verified"));
        let v = verify_staged_archive(&d, Some(false)).unwrap();
        assert!(!v.ok());
        assert!(v.report().contains("does not match its saved checksum"));
        fs::remove_dir_all(d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_ancestors_metadata_and_sidecar() {
        use std::os::unix::fs::symlink;
        let d = temp("unsafe-links");
        let stage = d.join("stage");
        fs::create_dir_all(&stage).unwrap();
        sample(&stage);
        write_manifest(&stage).unwrap();
        fs::rename(stage.join("data/pages"), d.join("outside")).unwrap();
        symlink(d.join("outside"), stage.join("data/pages")).unwrap();
        assert!(verify_staged_archive(&stage, None).is_err());
        fs::remove_file(stage.join("data/pages")).unwrap();
        fs::rename(d.join("outside"), stage.join("data/pages")).unwrap();
        symlink(stage.join("data/pages/start.txt"), stage.join(METADATA)).unwrap();
        assert!(verify_tree(&stage).is_err());
        fs::remove_file(stage.join(METADATA)).unwrap();
        fs::rename(stage.join(MANIFEST), d.join("external-manifest")).unwrap();
        symlink(d.join("external-manifest"), stage.join(MANIFEST)).unwrap();
        assert!(verify_tree(&stage).is_err());
        let archive = d.join("archive.zip");
        fs::write(&archive, "archive").unwrap();
        symlink(d.join("nonexistent"), d.join("archive.zip.sha256")).unwrap();
        assert!(verify_archive_checksum(&archive).is_err());
        symlink(&archive, d.join("alias.zip")).unwrap();
        assert!(verify_archive_checksum(&d.join("alias.zip")).is_err());
        assert!(sha256_file(&d.join("alias.zip")).is_err());
        fs::remove_dir_all(d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn rejects_nonregular_payload_without_opening_fifo() {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let d = temp("nonregular");
        sample(&d);
        let fifo = d.join("data/fifo");
        let path = CString::new(fifo.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(path.as_ptr(), 0o600) }, 0);
        assert!(list_files(&d).is_err());
        assert!(write_manifest(&d).is_err());
        assert!(sha256_file(&fifo).is_err());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn requires_exact_wiki_roots_and_rejects_unknown_root_entries() {
        let d = temp("wrong-roots");
        fs::create_dir_all(d.join("data")).unwrap();
        assert!(write_manifest(&d).is_err());
        fs::create_dir_all(d.join("conf")).unwrap();
        fs::write(d.join("unrecognized.txt"), "x").unwrap();
        assert!(verify_staged_archive(&d, None).is_err());
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn oversized_manifest_records_and_unaccounted_paths_are_bounded() {
        let d = temp("manifest-bounds");
        sample(&d);
        let manifest = d.join(MANIFEST);
        let hash = "0".repeat(64);
        fs::write(
            &manifest,
            format!(
                "{hash}  data/pages/{}\n",
                "a".repeat(MAX_MANIFEST_RECORD_BYTES * 3)
            ),
        )
        .unwrap();
        assert!(verify_tree(&d)
            .unwrap_err()
            .to_string()
            .contains("oversized"));
        let mut contents = String::new();
        for i in 0..(MAX_UNMATCHED_MANIFEST_RECORDS + 10) {
            contents.push_str(&format!("{hash}  data/pages/missing-{i}.txt\n"));
        }
        fs::write(&manifest, contents).unwrap();
        assert!(verify_tree(&d)
            .unwrap_err()
            .to_string()
            .contains("too many paths"));
        fs::remove_dir_all(d).unwrap();
    }
}
