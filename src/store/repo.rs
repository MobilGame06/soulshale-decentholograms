//! The data folder layout, scanning, atomic writes and deferred loading by world.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::{StoreError, yaml};
use crate::config::Defaults;
use crate::model::Hologram;

/// Sub folder of classic holograms (searched recursively).
pub const HOLOGRAMS_DIR: &str = "holograms";
/// Sub folder of display holograms.
pub const DISPLAYS_DIR: &str = "displays";
/// Sub folder of custom animations.
pub const ANIMATIONS_DIR: &str = "animations";

/// Files larger than this are refused (a hologram file is a few kilobytes).
pub const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;
/// Folders nested deeper than this are not searched (symlink loops).
const MAX_DEPTH: usize = 16;

/// Answers whether a world is loaded (the SDK adapter implements it; tests use closures).
pub trait WorldProbe {
    /// Whether the named world (or world UUID text) is loaded.
    fn is_loaded(&self, world: &str) -> bool;
}

impl<F: Fn(&str) -> bool> WorldProbe for F {
    fn is_loaded(&self, world: &str) -> bool {
        self(world)
    }
}

/// A probe for tests and for hosts that cannot tell: every world is loaded.
#[derive(Debug, Clone, Copy, Default)]
pub struct AllWorlds;

impl WorldProbe for AllWorlds {
    fn is_loaded(&self, _world: &str) -> bool {
        true
    }
}

/// A hologram file waiting for its world.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deferred {
    /// Hologram name (file stem).
    pub name: String,
    /// The file.
    pub path: PathBuf,
}

/// Result of a scan.
#[derive(Debug, Default)]
pub struct Scan {
    /// Holograms that loaded.
    pub holograms: Vec<Hologram>,
    /// Files by world name, to load on world load.
    pub deferred: BTreeMap<String, Vec<Deferred>>,
    /// Problems to log.
    pub warnings: Vec<String>,
}

/// The name of a hologram file (`shop.yml` gives `shop`), `None` for other files. Like the
/// original, a leading `hologram_` is not part of the name (`hologram_shop.yml` is `shop`).
#[must_use]
pub fn hologram_name_of(file_name: &str) -> Option<&str> {
    let stem = file_name.strip_suffix(".yml")?;
    let stem = match stem.get(..9) {
        Some(prefix) if prefix.eq_ignore_ascii_case("hologram_") && stem.len() > 9 => &stem[9..],
        _ => stem,
    };
    crate::model::is_valid_name(stem).then_some(stem)
}

fn collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            if depth < MAX_DEPTH {
                // An unreadable sub folder must not hide the rest.
                let _ = collect(&p, depth + 1, out);
            }
        } else {
            out.push(p);
        }
    }
    Ok(())
}

/// Every hologram file under `<data>/holograms/` by hologram name; with two files of one name
/// the first in path order wins.
#[must_use]
pub fn index(data_dir: &Path) -> BTreeMap<String, PathBuf> {
    let mut files = Vec::new();
    let _ = collect(&data_dir.join(HOLOGRAMS_DIR), 0, &mut files);
    let mut map = BTreeMap::new();
    for path in files {
        if let Some(name) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(hologram_name_of)
        {
            map.entry(name.to_owned()).or_insert(path);
        }
    }
    map
}

/// Reads a text file: refuses oversized or non-UTF-8 files, drops a byte order mark.
///
/// # Errors
/// [`StoreError::Io`] when the file cannot be read, [`StoreError::Invalid`] when it is too
/// large or not UTF-8.
pub fn read_text(path: &Path) -> Result<String, StoreError> {
    let io = |e| StoreError::Io(path.display().to_string(), e);
    let len = fs::metadata(path).map_err(io)?.len();
    if len > MAX_FILE_BYTES {
        return Err(StoreError::Invalid(format!(
            "the file is {len} bytes, more than the {MAX_FILE_BYTES} allowed"
        )));
    }
    let bytes = fs::read(path).map_err(io)?;
    let text = String::from_utf8(bytes)
        .map_err(|_| StoreError::Invalid("the file is not valid UTF-8".to_owned()))?;
    Ok(match text.strip_prefix('\u{feff}') {
        Some(rest) => rest.to_owned(),
        None => text,
    })
}

fn load_failed(path: &Path, e: &StoreError) -> String {
    format!(
        "Failed to load hologram from file '{}': {e}",
        path.display()
    )
}

/// Scans `<data>/holograms/**.yml`. Files of worlds the probe reports as not loaded are
/// deferred; broken files are skipped with a warning; the second of two files with the same name
/// is skipped.
#[must_use]
pub fn scan(data_dir: &Path, d: &Defaults, worlds: &dyn WorldProbe) -> Scan {
    let mut scan = Scan::default();
    let mut files = Vec::new();
    if collect(&data_dir.join(HOLOGRAMS_DIR), 0, &mut files).is_err() {
        return scan; // no folder yet
    }
    let mut seen = HashSet::new();
    for path in files {
        let Some(name) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(hologram_name_of)
        else {
            continue;
        };
        let name = name.to_owned();
        if !seen.insert(name.clone()) {
            scan.warnings.push(format!(
                "{}: a hologram named `{name}` already exists, skipped",
                path.display()
            ));
            continue;
        }
        let value = match read_text(&path)
            .and_then(|t| yaml::parse_text(&t))
            .and_then(|v| yaml::world_of(&v).map(|w| (v, w)))
        {
            Ok(ok) => ok,
            Err(e) => {
                scan.warnings.push(load_failed(&path, &e));
                continue;
            }
        };
        let (value, world) = value;
        if !worlds.is_loaded(&world) {
            scan.deferred
                .entry(world)
                .or_default()
                .push(Deferred { name, path });
            continue;
        }
        match yaml::parse_hologram_value(&name, &value, d) {
            Ok((h, w)) => {
                scan.warnings.extend(w);
                scan.holograms.push(h);
            }
            Err(e) => scan.warnings.push(load_failed(&path, &e)),
        }
    }
    scan
}

/// Loads the files that were deferred for a world.
#[must_use]
pub fn load_deferred(list: &[Deferred], d: &Defaults) -> (Vec<Hologram>, Vec<String>) {
    let (mut loaded, mut warnings) = (Vec::new(), Vec::new());
    for item in list {
        let result = read_text(&item.path).and_then(|t| yaml::parse_hologram(&item.name, &t, d));
        match result {
            Ok((h, w)) => {
                warnings.extend(w);
                loaded.push(h);
            }
            Err(e) => warnings.push(load_failed(&item.path, &e)),
        }
    }
    (loaded, warnings)
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Writes `text` to `path` atomically: a temp file in the same folder (unique per call, flushed
/// to disk), then a rename over the target. Readers see the old or the new file, never a mix.
///
/// # Errors
/// [`StoreError::Io`] on any file system error.
pub fn write_atomic(path: &Path, text: &str) -> Result<(), StoreError> {
    let io = |e| StoreError::Io(path.display().to_string(), e);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io)?;
    }
    let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let mut tmp_name = path.file_name().map(|n| n.to_owned()).unwrap_or_default();
    tmp_name.push(format!(".{}.{n}.tmp", std::process::id()));
    let tmp = path.with_file_name(tmp_name);
    let result = (|| {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    result.map_err(|e| {
        let _ = fs::remove_file(&tmp);
        io(e)
    })
}

/// Where the file of a hologram lives: its existing file (any sub folder), else
/// `<data>/holograms/<name>.yml`.
#[must_use]
pub fn path_of(data_dir: &Path, name: &str, files: &BTreeMap<String, PathBuf>) -> PathBuf {
    files.get(name).cloned().unwrap_or_else(|| {
        // A leading `hologram_` is dropped when a file name is read back, so a hologram that is
        // really named `hologram_x` needs the prefix twice to keep its name.
        let prefixed = name
            .get(..9)
            .is_some_and(|p| p.eq_ignore_ascii_case("hologram_"));
        let file = if prefixed {
            format!("hologram_{name}.yml")
        } else {
            format!("{name}.yml")
        };
        data_dir.join(HOLOGRAMS_DIR).join(file)
    })
}

/// Names a file system may treat as a device (Windows): never used as a file name.
#[must_use]
pub fn is_reserved_file_stem(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ((base.starts_with("COM") || base.starts_with("LPT"))
        && base.len() == 4
        && base.as_bytes()[3].is_ascii_digit())
}

/// Reads the file a save is about to replace, to carry its unknown keys over. A file that
/// exists but cannot be read as text (not UTF-8, too large) is copied to `<file>.bak` first, so
/// the owner's content is never lost silently.
#[must_use]
pub fn read_for_merge(path: &Path) -> Option<String> {
    match read_text(path) {
        Ok(text) => Some(text),
        Err(StoreError::Io(_, e)) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => {
            let _ = fs::copy(path, path.with_extension("yml.bak"));
            None
        }
    }
}

/// Saves a hologram text to its file, keeping the unknown keys of the file that is there.
/// A file that exists but is not YAML is copied to `<file>.bak` first.
///
/// # Errors
/// [`StoreError`] on serialization or file system errors.
pub fn write_hologram(path: &Path, h: &Hologram) -> Result<(), StoreError> {
    let existing = read_for_merge(path);
    if let Some(old) = &existing
        && yaml::parse_text(old).is_err()
    {
        let _ = fs::copy(path, path.with_extension("yml.bak"));
    }
    write_atomic(path, &yaml::serialize_merged(h, existing.as_deref())?)
}

/// Saves a hologram to its file (`<data>/holograms/<name>.yml` or the existing one); temporary
/// holograms are not written.
///
/// # Errors
/// [`StoreError`] on serialization or file system errors.
pub fn save_hologram(data_dir: &Path, h: &Hologram) -> Result<(), StoreError> {
    if !h.persistent {
        return Ok(());
    }
    if !crate::model::is_valid_name(&h.name) {
        return Err(StoreError::Invalid(format!(
            "`{}` is not a valid hologram name",
            h.name
        )));
    }
    if is_reserved_file_stem(&h.name) {
        return Err(StoreError::Invalid(format!(
            "`{}` is a reserved file name",
            h.name
        )));
    }
    write_hologram(&path_of(data_dir, &h.name, &index(data_dir)), h)
}

/// Deletes a hologram file (found recursively); returns whether a file was removed.
///
/// # Errors
/// [`StoreError::Io`] when removing fails.
pub fn delete_hologram(data_dir: &Path, name: &str) -> Result<bool, StoreError> {
    match index(data_dir).get(name) {
        Some(p) => {
            fs::remove_file(p).map_err(|e| StoreError::Io(p.display().to_string(), e))?;
            Ok(true)
        }
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Location;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dh-repo-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn file_names() {
        assert_eq!(hologram_name_of("a_b-1.yml"), Some("a_b-1"));
        assert_eq!(hologram_name_of("a b.yml"), None);
        assert_eq!(hologram_name_of("a.txt"), None);
    }

    #[test]
    fn save_scan_delete() {
        let dir = scratch("ssd");
        let d = Defaults::default();
        let h = Hologram::new("one", Location::new("world", 1.0, 2.0, 3.0), &d);
        save_hologram(&dir, &h).unwrap();
        let mut temp = Hologram::new("tmp", Location::new("world", 1.0, 2.0, 3.0), &d);
        temp.persistent = false;
        save_hologram(&dir, &temp).unwrap();
        assert!(!dir.join("holograms/tmp.yml").exists());
        let scan = scan(&dir, &d, &AllWorlds);
        assert_eq!(scan.holograms, vec![h]);
        assert!(scan.warnings.is_empty());
        assert!(delete_hologram(&dir, "one").unwrap());
        assert!(!delete_hologram(&dir, "one").unwrap());
    }

    #[test]
    fn nested_folders_deferral_and_broken_files() {
        let dir = scratch("defer");
        let d = Defaults::default();
        write_atomic(&dir.join("holograms/sub/a.yml"), "location: end:1:2:3\n").unwrap();
        write_atomic(&dir.join("holograms/b.yml"), "location: world:1:2:3\n").unwrap();
        write_atomic(&dir.join("holograms/c.yml"), "oops: [").unwrap();
        write_atomic(&dir.join("holograms/readme.txt"), "x").unwrap();
        let s = scan(&dir, &d, &|w: &str| w == "world");
        assert_eq!(s.holograms.len(), 1);
        assert_eq!(s.holograms[0].name, "b");
        assert_eq!(s.deferred["end"][0].name, "a");
        assert_eq!(s.warnings.len(), 1);
        let (loaded, w) = load_deferred(&s.deferred["end"], &d);
        assert_eq!(loaded.len(), 1);
        assert!(w.is_empty());
    }

    #[test]
    fn a_missing_folder_is_an_empty_scan() {
        let dir = scratch("none");
        let s = scan(&dir.join("nope"), &Defaults::default(), &AllWorlds);
        assert!(s.holograms.is_empty() && s.warnings.is_empty());
    }

    #[test]
    fn atomic_write_leaves_no_temp_file() {
        let dir = scratch("atomic");
        let p = dir.join("x/y.yml");
        write_atomic(&p, "a: 1\n").unwrap();
        write_atomic(&p, "a: 2\n").unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "a: 2\n");
        assert!(!dir.join("x/y.yml.tmp").exists());
    }
}
