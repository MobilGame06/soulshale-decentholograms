//! File persistence of displays: `<data>/displays/<name>.yml` and `<data>/attribute-defaults.yml`.
//!
//! Saves serialise on the caller and write through a [`Spawner`] (the adapter passes
//! `scheduler::run_async`; tests run inline). A per-name sequence number makes sure an older
//! queued write never overwrites a newer one.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use super::DisplayHologram;
use super::defaults::{self, AttributeDefaults};
use super::hub::DisplayStore;
use super::yaml;
use crate::model::is_valid_name;
use crate::store::StoreError;
use crate::store::repo::{DISPLAYS_DIR, is_reserved_file_stem, read_text, write_atomic};

/// Runs a job somewhere else (a background thread) or inline.
pub type Spawner = Arc<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync>;

/// A spawner that runs the job at once on the calling thread.
#[must_use]
pub fn inline_spawner() -> Spawner {
    Arc::new(|job| job())
}

/// What a scan found.
#[derive(Debug, Default)]
pub struct Scan {
    /// Loaded displays, sorted by name.
    pub displays: Vec<DisplayHologram>,
    /// Problems to log.
    pub warnings: Vec<String>,
}

/// Folders nested deeper than this are not searched (symlink loops).
const MAX_DEPTH: usize = 16;

fn collect(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut entries: Vec<_> = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            if depth < MAX_DEPTH {
                // An unreadable sub folder must not hide the other displays.
                let _ = collect(&p, depth + 1, out);
            }
        } else {
            out.push(p);
        }
    }
    Ok(())
}

/// Reads `<data>/displays/**.yml`. Broken files are skipped with a warning, the second of two
/// files with the same name too.
#[must_use]
pub fn scan(data_dir: &Path) -> Scan {
    let mut scan = Scan::default();
    let mut files = Vec::new();
    if collect(&data_dir.join(DISPLAYS_DIR), 0, &mut files).is_err() {
        return scan;
    }
    let mut seen = std::collections::HashSet::new();
    for path in files {
        let Some(stem) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".yml"))
        else {
            continue;
        };
        if !is_valid_name(stem) {
            scan.warnings.push(format!(
                "{}: `{stem}` is not a valid display name, skipped",
                path.display()
            ));
            continue;
        }
        if !seen.insert(stem.to_owned()) {
            scan.warnings.push(format!(
                "{}: a display named `{stem}` already exists, skipped",
                path.display()
            ));
            continue;
        }
        let text = match read_text(&path) {
            Ok(t) => t,
            Err(e) => {
                scan.warnings.push(format!(
                    "Failed to load display from file '{}': {e}",
                    path.display()
                ));
                continue;
            }
        };
        match yaml::parse_display(stem, &text) {
            Ok(p) => {
                for w in p.warnings {
                    scan.warnings.push(format!("{}: {w}", path.display()));
                }
                scan.displays.push(p.display);
            }
            Err(e) => scan.warnings.push(format!(
                "Failed to load display from file '{}': {e}",
                path.display()
            )),
        }
    }
    scan.displays.sort_by(|a, b| a.name.cmp(&b.name));
    scan
}

/// The file a scan would load for the display `name`, if any.
fn find_file(data_dir: &Path, name: &str) -> Option<PathBuf> {
    let mut files = Vec::new();
    collect(&data_dir.join(DISPLAYS_DIR), 0, &mut files).ok()?;
    let wanted = format!("{name}.yml");
    files
        .into_iter()
        .find(|p| p.file_name().and_then(|n| n.to_str()) == Some(wanted.as_str()))
}

/// Loads `<data>/attribute-defaults.yml`, writing the default file first when it is missing.
#[must_use]
pub fn load_defaults(data_dir: &Path) -> (AttributeDefaults, Vec<String>) {
    let path = data_dir.join(defaults::FILE_NAME);
    match read_text(&path) {
        Ok(text) => AttributeDefaults::parse(&text),
        Err(StoreError::Io(_, e)) if e.kind() == std::io::ErrorKind::NotFound => {
            let mut warnings = Vec::new();
            if let Err(e) = write_atomic(&path, &defaults::default_yaml()) {
                warnings.push(format!("could not write {}: {e}", path.display()));
            }
            (AttributeDefaults::builtin_only(), warnings)
        }
        Err(e) => (
            AttributeDefaults::builtin_only(),
            vec![format!(
                "could not read {}: {e}; using the built-in defaults",
                path.display()
            )],
        ),
    }
}

/// The file-backed [`DisplayStore`].
pub struct FileDisplayStore {
    dir: PathBuf,
    spawn: Spawner,
    sequence: Arc<Mutex<HashMap<String, u64>>>,
}

impl FileDisplayStore {
    /// A store writing below `data_dir`, running its writes through `spawn`.
    #[must_use]
    pub fn new(data_dir: impl Into<PathBuf>, spawn: Spawner) -> Self {
        Self {
            dir: data_dir.into(),
            spawn,
            sequence: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Where the file of a display lives: its existing file (any sub folder, the one a scan
    /// would load), else `<data>/displays/<name>.yml`.
    fn path_of(&self, name: &str) -> PathBuf {
        find_file(&self.dir, name)
            .unwrap_or_else(|| self.dir.join(DISPLAYS_DIR).join(format!("{name}.yml")))
    }

    fn bump(&self, name: &str) -> u64 {
        let mut m = self.sequence.lock().unwrap_or_else(PoisonError::into_inner);
        let n = m.entry(name.to_owned()).or_insert(0);
        *n += 1;
        *n
    }
}

impl std::fmt::Debug for FileDisplayStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileDisplayStore")
            .field("dir", &self.dir)
            .finish()
    }
}

impl DisplayStore for FileDisplayStore {
    fn save(&self, d: &DisplayHologram) -> Result<(), String> {
        if !is_valid_name(&d.name) {
            return Err(format!("`{}` is not a valid display name", d.name));
        }
        if is_reserved_file_stem(&d.name) {
            return Err(format!("`{}` is a reserved file name", d.name));
        }
        let text = yaml::serialize_display(d)?;
        let (name, mine) = (d.name.clone(), self.bump(&d.name));
        let sequence = self.sequence.clone();
        let dir = self.dir.clone();
        (self.spawn)(Box::new(move || {
            // Held while writing: a newer save cannot slip in between the check and the write.
            let guard = sequence.lock().unwrap_or_else(PoisonError::into_inner);
            if guard.get(&name) == Some(&mine) {
                let path = find_file(&dir, &name)
                    .unwrap_or_else(|| dir.join(DISPLAYS_DIR).join(format!("{name}.yml")));
                // The failure has nowhere to go from a background job; the next save retries.
                let _ = write_atomic(&path, &text);
            }
        }));
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<bool, String> {
        if !is_valid_name(name) {
            return Ok(false);
        }
        let path = self.path_of(name);
        let existed = path.exists();
        let mine = self.bump(name);
        let sequence = self.sequence.clone();
        let name = name.to_owned();
        (self.spawn)(Box::new(move || {
            let guard = sequence.lock().unwrap_or_else(PoisonError::into_inner);
            if guard.get(&name) == Some(&mine) {
                let _ = fs::remove_file(&path);
            }
        }));
        Ok(existed)
    }
}

#[cfg(test)]
#[path = "edge_a_store.rs"]
mod edge_a;

#[cfg(test)]
mod tests {
    use super::super::{AttributeValue, DisplayKind};
    use super::*;

    type Job = Box<dyn FnOnce() + Send>;
    use crate::model::Location;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dh-wp9-store-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn block(name: &str) -> DisplayHologram {
        let mut d =
            DisplayHologram::new(name, DisplayKind::Block, Location::new("w", 0.0, 1.0, 2.0));
        d.block = Some("minecraft:stone".into());
        d
    }

    #[test]
    fn save_scan_delete_round_trip() {
        let dir = scratch("rt");
        let store = FileDisplayStore::new(&dir, inline_spawner());
        let mut d = block("one");
        d.set_attr("scale", AttributeValue::Vector3f([2.0; 3]));
        store.save(&d).unwrap();
        store.save(&block("two")).unwrap();
        let scan = scan(&dir);
        assert!(scan.warnings.is_empty(), "{:?}", scan.warnings);
        assert_eq!(scan.displays.len(), 2);
        assert_eq!(scan.displays[0], d);
        assert!(store.delete("one").unwrap());
        assert!(!store.delete("one").unwrap());
        assert_eq!(super::scan(&dir).displays.len(), 1);
    }

    #[test]
    fn invalid_names_are_refused() {
        let dir = scratch("names");
        let store = FileDisplayStore::new(&dir, inline_spawner());
        assert!(store.save(&block("../evil")).is_err());
        assert!(store.save(&block("a b")).is_err());
        assert_eq!(store.delete("../evil"), Ok(false));
        assert!(!dir.join("displays").exists() || scan(&dir).displays.is_empty());
    }

    #[test]
    fn an_older_queued_write_never_wins() {
        let dir = scratch("seq");
        let queue: Arc<Mutex<Vec<Job>>> = Arc::default();
        let q = queue.clone();
        let spawner: Spawner = Arc::new(move |job| q.lock().unwrap().push(job));
        let store = FileDisplayStore::new(&dir, spawner);
        let mut d = block("x");
        store.save(&d).unwrap();
        d.settings.update_interval = 99;
        store.save(&d).unwrap();
        // Run the jobs newest first: the stale one must be skipped.
        let jobs: Vec<_> = queue.lock().unwrap().drain(..).collect();
        for job in jobs.into_iter().rev() {
            job();
        }
        let s = scan(&dir);
        assert_eq!(s.displays[0].settings.update_interval, 99);
        // A delete queued after a save wins over it.
        store.save(&d).unwrap();
        store.delete("x").unwrap();
        let jobs: Vec<_> = queue.lock().unwrap().drain(..).collect();
        for job in jobs {
            job();
        }
        assert!(scan(&dir).displays.is_empty());
    }

    #[test]
    fn scan_skips_broken_files_and_reports_them() {
        let dir = scratch("scan");
        let d = dir.join("displays");
        fs::create_dir_all(d.join("sub")).unwrap();
        fs::write(
            d.join("good.yml"),
            "type: BLOCK\nlocation: {world: w, x: 0, y: 0, z: 0}\nblock: minecraft:stone\n",
        )
        .unwrap();
        fs::write(
            d.join("sub").join("deep.yml"),
            "type: BLOCK\nlocation: {world: w, x: 0, y: 0, z: 0}\nblock: minecraft:dirt\n",
        )
        .unwrap();
        fs::write(
            d.join("sub").join("good.yml"),
            "type: BLOCK\nlocation: {world: w, x: 0, y: 0, z: 0}\nblock: minecraft:dirt\n",
        )
        .unwrap();
        fs::write(d.join("bad.yml"), "{{{").unwrap();
        fs::write(d.join("empty.yml"), "").unwrap();
        fs::write(d.join("not yaml.yml"), "x").unwrap();
        fs::write(d.join("notes.txt"), "hi").unwrap();
        fs::write(d.join("good.yml.tmp"), "x").unwrap();
        let s = scan(&dir);
        let names: Vec<_> = s.displays.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, vec!["deep", "good"]);
        assert_eq!(s.warnings.len(), 4, "{:#?}", s.warnings);
        assert!(scan(&dir.join("nothing")).displays.is_empty());
    }

    #[test]
    fn the_defaults_file_is_written_once_and_read_back() {
        let dir = scratch("defaults");
        let (d, w) = load_defaults(&dir);
        assert!(w.is_empty() && d.is_empty());
        let text = fs::read_to_string(dir.join("attribute-defaults.yml")).unwrap();
        assert!(text.contains("display:") && text.contains("billboard"));
        fs::write(
            dir.join("attribute-defaults.yml"),
            "display:\n  TEXT:\n    scale: {enabled: true, value-type: vector3f, value: {x: 3, y: 3, z: 3}}\n",
        )
        .unwrap();
        let (d, _) = load_defaults(&dir);
        assert_eq!(d.len(), 1);
        let (d, w) = load_defaults(&dir.join("missing-dir"));
        assert!(d.is_empty());
        assert!(w.is_empty(), "{w:?}");
    }
}
