//! [`FilePersist`]: the file-backed [`Persist`]. Saves are queued per hologram name and written
//! by one background drain at a time, so
//!
//! * the caller never waits for the disk (it only serialises the hologram),
//! * several edits of one hologram between two writes collapse into one write (latest wins),
//! * two writers never touch the same file, and every write is an atomic replace, so a reader (or
//!   a crash) never sees a half written file,
//! * keys of the existing file that this crate does not know survive every save.
//!
//! The thread that runs the drain is supplied by an [`Executor`] (the SDK adapter uses the
//! scheduler's background owner; tests run the drain by hand).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use serde_yaml_ng::Mapping;

use super::{StoreError, repo, yaml};
use crate::contracts::Persist;
use crate::model::{Hologram, is_valid_name};

/// Runs a job on some other thread.
pub trait Executor: Send + Sync {
    /// Starts `job` and returns at once.
    ///
    /// # Errors
    /// A message when the job could not be started (the caller then runs it itself).
    fn spawn(&self, job: Box<dyn FnOnce() + Send>) -> Result<(), String>;
}

/// Runs the job on the calling thread (tests, and the fallback when spawning fails).
#[derive(Debug, Default, Clone, Copy)]
pub struct InlineExecutor;

impl Executor for InlineExecutor {
    fn spawn(&self, job: Box<dyn FnOnce() + Send>) -> Result<(), String> {
        job();
        Ok(())
    }
}

/// Where problems of background writes are reported.
pub type LogSink = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Debug)]
enum Op {
    Save(Mapping),
    Delete,
}

#[derive(Debug, Default)]
struct Pending {
    ops: BTreeMap<String, Op>,
    /// A drain task was started and has not found the queue empty yet.
    scheduled: bool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// File persistence of classic holograms below one data folder.
pub struct FilePersist {
    dir: PathBuf,
    exec: Arc<dyn Executor>,
    log: LogSink,
    me: Weak<FilePersist>,
    pending: Mutex<Pending>,
    /// Held while the queue is written: one writer at a time.
    io: Mutex<()>,
    /// Names that have a file (or a queued save), so `delete` can answer without disk access.
    known: Mutex<BTreeSet<String>>,
    /// Holograms disabled by a world unload: their `enabled` is saved as `true`.
    world_disabled: Mutex<BTreeSet<String>>,
}

impl std::fmt::Debug for FilePersist {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FilePersist")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

impl FilePersist {
    /// A persistence over `<dir>/holograms/` (the existing files are indexed now).
    #[must_use]
    pub fn new(dir: &Path, exec: Arc<dyn Executor>, log: LogSink) -> Arc<FilePersist> {
        let known = repo::index(dir).into_keys().collect();
        Arc::new_cyclic(|me| FilePersist {
            dir: dir.to_owned(),
            exec,
            log,
            me: me.clone(),
            pending: Mutex::new(Pending::default()),
            io: Mutex::new(()),
            known: Mutex::new(known),
            world_disabled: Mutex::new(BTreeSet::new()),
        })
    }

    /// The data folder.
    #[must_use]
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Number of queued, not yet written operations.
    #[must_use]
    pub fn queued(&self) -> usize {
        lock(&self.pending).ops.len()
    }

    /// Writes everything queued now, on the calling thread (shutdown, reload, tests).
    pub fn flush(&self) {
        self.drain();
    }

    /// Re-reads which files exist (after a reload the folder may have changed by hand).
    pub fn reindex(&self) {
        let known = repo::index(&self.dir).into_keys().collect();
        *lock(&self.known) = known;
    }

    /// Marks a hologram as disabled by a world unload.
    pub fn mark_world_disabled(&self, name: &str) {
        lock(&self.world_disabled).insert(name.to_owned());
    }

    /// Clears the mark; returns whether it was set.
    pub fn clear_world_disabled(&self, name: &str) -> bool {
        lock(&self.world_disabled).remove(name)
    }

    /// The marked names.
    #[must_use]
    pub fn world_disabled(&self) -> Vec<String> {
        lock(&self.world_disabled).iter().cloned().collect()
    }

    /// Forgets all marks (reload).
    pub fn clear_all_world_disabled(&self) {
        lock(&self.world_disabled).clear();
    }

    fn enqueue(&self, name: &str, op: Op) {
        let start = {
            let mut p = lock(&self.pending);
            p.ops.insert(name.to_owned(), op);
            !std::mem::replace(&mut p.scheduled, true)
        };
        if !start {
            return;
        }
        let Some(me) = self.me.upgrade() else {
            return self.drain();
        };
        let job = {
            let me = Arc::clone(&me);
            Box::new(move || me.drain())
        };
        if let Err(e) = self.exec.spawn(job) {
            (self.log)(&format!(
                "could not start the background save ({e}); saving now"
            ));
            self.drain();
        }
    }

    fn drain(&self) {
        let _io = lock(&self.io);
        loop {
            let batch = {
                let mut p = lock(&self.pending);
                if p.ops.is_empty() {
                    p.scheduled = false;
                    return;
                }
                std::mem::take(&mut p.ops)
            };
            let files = repo::index(&self.dir);
            // Deletes first: a rename that only changes the case (`shop` to `SHOP`) is a delete
            // and a save of the same file on a case insensitive file system, and the save must
            // not run first (it would be refused, and then the delete would remove the file).
            let mut batch: Vec<_> = batch.into_iter().collect();
            batch.sort_by_key(|(_, op)| !matches!(op, Op::Delete));
            for (name, op) in batch {
                let path = repo::path_of(&self.dir, &name, &files);
                let result = match op {
                    // A file that is there under a name the index does not know is another
                    // hologram on a case insensitive file system: never overwrite it.
                    Op::Save(_) if !files.contains_key(&name) && path.exists() => {
                        Err(StoreError::Invalid(format!(
                            "{} exists already (a name that differs only in case, or a folder)",
                            path.display()
                        )))
                    }
                    Op::Save(m) => write_mapping(&path, &m),
                    Op::Delete => match files.get(&name) {
                        Some(p) => std::fs::remove_file(p)
                            .map_err(|e| StoreError::Io(p.display().to_string(), e)),
                        None => Ok(()),
                    },
                };
                if let Err(e) = result {
                    (self.log)(&format!("could not write the hologram `{name}`: {e}"));
                }
            }
        }
    }
}

fn write_mapping(path: &Path, m: &Mapping) -> Result<(), StoreError> {
    let existing = repo::read_for_merge(path);
    let mut m = m.clone();
    if let Some(old) = &existing {
        match yaml::parse_text(old) {
            Ok(v) => yaml::merge_unknown(&mut m, &v),
            Err(_) => {
                // Keep what the owner wrote by hand; never lose it silently.
                let _ = std::fs::copy(path, path.with_extension("yml.bak"));
            }
        }
    }
    repo::write_atomic(path, &yaml::render(&m)?)
}

impl Persist for FilePersist {
    fn save(&self, h: &Hologram) -> Result<(), StoreError> {
        if !h.persistent {
            return Ok(());
        }
        if !is_valid_name(&h.name) {
            return Err(StoreError::Invalid(format!(
                "`{}` is not a valid hologram name",
                h.name
            )));
        }
        if repo::is_reserved_file_stem(&h.name) {
            return Err(StoreError::Invalid(format!(
                "`{}` is a reserved file name",
                h.name
            )));
        }
        let mut m = yaml::hologram_to_mapping(h)?;
        if lock(&self.world_disabled).contains(&h.name) {
            // The disable came from a world unload, not from the owner.
            m.insert("enabled".into(), true.into());
        }
        lock(&self.known).insert(h.name.clone());
        self.enqueue(&h.name, Op::Save(m));
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<bool, StoreError> {
        if !is_valid_name(name) {
            return Ok(false);
        }
        lock(&self.world_disabled).remove(name);
        let existed = lock(&self.known).remove(name);
        if existed {
            self.enqueue(name, Op::Delete);
        } else {
            // Nothing on disk: only a queued save can still turn up.
            lock(&self.pending).ops.remove(name);
        }
        Ok(existed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Defaults;
    use crate::model::Location;
    use std::fs;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Collects jobs; the test decides when they run.
    #[derive(Default)]
    struct Manual {
        jobs: Mutex<Vec<Box<dyn FnOnce() + Send>>>,
        started: AtomicUsize,
    }

    impl Executor for Manual {
        fn spawn(&self, job: Box<dyn FnOnce() + Send>) -> Result<(), String> {
            self.started.fetch_add(1, Ordering::SeqCst);
            lock(&self.jobs).push(job);
            Ok(())
        }
    }

    impl Manual {
        fn run_all(&self) {
            let jobs = std::mem::take(&mut *lock(&self.jobs));
            for j in jobs {
                j();
            }
        }
    }

    struct Failing;
    impl Executor for Failing {
        fn spawn(&self, _: Box<dyn FnOnce() + Send>) -> Result<(), String> {
            Err("no scheduler".to_owned())
        }
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dh-svc-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("holograms")).unwrap();
        dir
    }

    fn holo(name: &str, text: &str) -> Hologram {
        let d = Defaults::default();
        let mut h = Hologram::new(name, Location::new("world", 1.0, 2.0, 3.0), &d);
        h.pages[0].lines[0].content = text.to_owned();
        h
    }

    fn sink() -> (LogSink, Arc<Mutex<Vec<String>>>) {
        let store = Arc::new(Mutex::new(Vec::new()));
        let s = Arc::clone(&store);
        (Arc::new(move |m: &str| lock(&s).push(m.to_owned())), store)
    }

    #[test]
    fn saves_are_deferred_and_coalesced_to_the_latest_value() {
        let dir = scratch("coalesce");
        let exec = Arc::new(Manual::default());
        let (log, logged) = sink();
        let p = FilePersist::new(&dir, exec.clone(), log);
        for i in 0..50 {
            p.save(&holo("a", &format!("v{i}"))).unwrap();
        }
        p.save(&holo("b", "other")).unwrap();
        assert!(!dir.join("holograms/a.yml").exists(), "nothing written yet");
        assert_eq!(p.queued(), 2);
        assert_eq!(exec.started.load(Ordering::SeqCst), 1, "one drain task");
        exec.run_all();
        assert_eq!(p.queued(), 0);
        let a = fs::read_to_string(dir.join("holograms/a.yml")).unwrap();
        assert!(a.contains("content: v49"), "{a}");
        assert!(dir.join("holograms/b.yml").exists());
        assert!(lock(&logged).is_empty());
        // The next save starts a new drain task.
        p.save(&holo("a", "again")).unwrap();
        assert_eq!(exec.started.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn temporary_holograms_and_bad_names_are_not_written() {
        let dir = scratch("temp");
        let p = FilePersist::new(&dir, Arc::new(InlineExecutor), sink().0);
        let mut t = holo("tmp", "x");
        t.persistent = false;
        p.save(&t).unwrap();
        assert!(!dir.join("holograms/tmp.yml").exists());
        let mut bad = holo("ok", "x");
        bad.name = "../evil".to_owned();
        assert!(p.save(&bad).is_err());
        assert!(!p.delete("../evil").unwrap());
        assert_eq!(p.queued(), 0);
    }

    #[test]
    fn delete_removes_the_file_and_reports_existence() {
        let dir = scratch("delete");
        let p = FilePersist::new(&dir, Arc::new(InlineExecutor), sink().0);
        p.save(&holo("a", "x")).unwrap();
        assert!(dir.join("holograms/a.yml").exists());
        assert!(p.delete("a").unwrap());
        assert!(!dir.join("holograms/a.yml").exists());
        assert!(!p.delete("a").unwrap());
        assert!(!p.delete("never").unwrap());
    }

    #[test]
    fn a_queued_save_is_cancelled_by_a_delete_and_revived_by_a_save() {
        let dir = scratch("order");
        let exec = Arc::new(Manual::default());
        let p = FilePersist::new(&dir, exec.clone(), sink().0);
        p.save(&holo("a", "x")).unwrap();
        assert!(p.delete("a").unwrap(), "a queued save counts as existing");
        exec.run_all();
        assert!(!dir.join("holograms/a.yml").exists());
        p.save(&holo("a", "one")).unwrap();
        p.delete("a").unwrap();
        p.save(&holo("a", "two")).unwrap();
        exec.run_all();
        assert!(
            fs::read_to_string(dir.join("holograms/a.yml"))
                .unwrap()
                .contains("two")
        );
    }

    #[test]
    fn a_case_only_rename_deletes_before_it_saves() {
        // `SHOP` sorts before `shop`: the save of the new name used to run first and, on a case
        // insensitive file system, be refused while the delete then removed the only file.
        let dir = scratch("caserename");
        let exec = Arc::new(Manual::default());
        let (log, lines) = sink();
        let p = FilePersist::new(&dir, exec.clone(), log);
        p.save(&holo("shop", "x")).unwrap();
        exec.run_all();
        p.delete("shop").unwrap();
        p.save(&holo("SHOP", "x")).unwrap();
        exec.run_all();
        let names: Vec<_> = fs::read_dir(dir.join("holograms"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["SHOP.yml"]);
        assert!(lock(&lines).is_empty(), "{:?}", lock(&lines));
    }

    #[test]
    fn existing_files_in_sub_folders_are_overwritten_in_place() {
        let dir = scratch("subdir");
        let sub = dir.join("holograms/shops");
        fs::create_dir_all(&sub).unwrap();
        fs::write(sub.join("hologram_a.yml"), "location: world:1:2:3\n").unwrap();
        let p = FilePersist::new(&dir, Arc::new(InlineExecutor), sink().0);
        p.save(&holo("a", "new")).unwrap();
        assert!(!dir.join("holograms/a.yml").exists());
        assert!(
            fs::read_to_string(sub.join("hologram_a.yml"))
                .unwrap()
                .contains("content: new")
        );
        assert!(p.delete("a").unwrap());
        assert!(!sub.join("hologram_a.yml").exists());
    }

    #[test]
    fn unknown_keys_survive_a_save() {
        let dir = scratch("unknown");
        let text = "\
# my notes
location: world:1:2:3
owner-note: keep me
custom:
  a: [1, 2]
pages:
- note: page note
  lines:
  - content: first
    sparkle: true
  - content: second
  actions:
    LEFT: ['MESSAGE:hi']
    MIDDLE: ['NONE']
";
        fs::write(dir.join("holograms/a.yml"), text).unwrap();
        let d = Defaults::default();
        let (h, _) = yaml::parse_hologram("a", text, &d).unwrap();
        let p = FilePersist::new(&dir, Arc::new(InlineExecutor), sink().0);
        let mut edited = h.clone();
        edited.pages[0]
            .lines
            .insert(0, crate::model::Line::new("zero", &d));
        p.save(&edited).unwrap();
        let out = fs::read_to_string(dir.join("holograms/a.yml")).unwrap();
        let v = yaml::parse_text(&out).unwrap();
        assert_eq!(v["owner-note"].as_str(), Some("keep me"));
        assert_eq!(v["custom"]["a"][1].as_i64(), Some(2));
        assert_eq!(v["pages"][0]["note"].as_str(), Some("page note"));
        // The line moved from index 0 to 1: its extra key moved with the content.
        assert_eq!(v["pages"][0]["lines"][0]["content"].as_str(), Some("zero"));
        assert!(v["pages"][0]["lines"][0]["sparkle"].is_null());
        assert_eq!(v["pages"][0]["lines"][1]["sparkle"].as_bool(), Some(true));
        assert_eq!(v["pages"][0]["actions"]["MIDDLE"][0].as_str(), Some("NONE"));
        assert_eq!(
            v["pages"][0]["actions"]["LEFT"][0].as_str(),
            Some("MESSAGE:hi")
        );
        let (again, w) = yaml::parse_hologram("a", &out, &d).unwrap();
        assert_eq!(again, edited);
        assert_eq!(w.len(), 1, "only the unknown click type: {w:?}");
    }

    #[test]
    fn a_broken_existing_file_is_backed_up() {
        let dir = scratch("backup");
        fs::write(dir.join("holograms/a.yml"), "location: [oops\n").unwrap();
        let p = FilePersist::new(&dir, Arc::new(InlineExecutor), sink().0);
        p.save(&holo("a", "x")).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join("holograms/a.yml.bak")).unwrap(),
            "location: [oops\n"
        );
        assert!(
            fs::read_to_string(dir.join("holograms/a.yml"))
                .unwrap()
                .contains("content: x")
        );
    }

    #[test]
    fn world_disabled_holograms_are_saved_enabled() {
        let dir = scratch("worldoff");
        let p = FilePersist::new(&dir, Arc::new(InlineExecutor), sink().0);
        let mut h = holo("a", "x");
        h.enabled = false;
        p.mark_world_disabled("a");
        p.save(&h).unwrap();
        let v =
            yaml::parse_text(&fs::read_to_string(dir.join("holograms/a.yml")).unwrap()).unwrap();
        assert_eq!(v["enabled"].as_bool(), Some(true));
        assert!(p.clear_world_disabled("a"));
        p.save(&h).unwrap();
        let v =
            yaml::parse_text(&fs::read_to_string(dir.join("holograms/a.yml")).unwrap()).unwrap();
        assert_eq!(v["enabled"].as_bool(), Some(false));
    }

    #[test]
    fn a_failing_executor_falls_back_to_saving_now() {
        let dir = scratch("failexec");
        let (log, logged) = sink();
        let p = FilePersist::new(&dir, Arc::new(Failing), log);
        p.save(&holo("a", "x")).unwrap();
        assert!(dir.join("holograms/a.yml").exists());
        assert_eq!(lock(&logged).len(), 1);
    }

    #[test]
    fn write_errors_are_logged_not_raised() {
        let dir = scratch("ioerr");
        // A file where the folder should be.
        fs::remove_dir_all(dir.join("holograms")).unwrap();
        fs::write(dir.join("holograms"), "x").unwrap();
        let (log, logged) = sink();
        let p = FilePersist::new(&dir, Arc::new(InlineExecutor), log);
        assert!(p.save(&holo("a", "x")).is_ok());
        assert!(lock(&logged)[0].contains("could not write the hologram `a`"));
    }

    #[test]
    fn concurrent_saves_never_tear_the_file() {
        let dir = scratch("concurrent");
        let p = FilePersist::new(&dir, Arc::new(InlineExecutor), sink().0);
        let path = dir.join("holograms/a.yml");
        p.save(&holo("a", "seed")).unwrap();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let reader = {
            let (path, stop) = (path.clone(), Arc::clone(&stop));
            std::thread::spawn(move || {
                let mut reads = 0;
                while !stop.load(Ordering::SeqCst) {
                    if let Ok(t) = fs::read_to_string(&path) {
                        let (h, _) = yaml::parse_hologram("a", &t, &Defaults::default())
                            .expect("a torn file does not parse");
                        assert!(h.pages[0].lines[0].content.starts_with(['s', 't']));
                        reads += 1;
                    }
                }
                reads
            })
        };
        let writers: Vec<_> = (0..4)
            .map(|t| {
                let p = Arc::clone(&p);
                std::thread::spawn(move || {
                    for i in 0..60 {
                        p.save(&holo("a", &format!("t{t}-{i}-{}", "x".repeat(2000))))
                            .unwrap();
                    }
                })
            })
            .collect();
        for w in writers {
            w.join().unwrap();
        }
        stop.store(true, Ordering::SeqCst);
        assert!(reader.join().unwrap() > 0);
        let leftovers: Vec<_> = fs::read_dir(dir.join("holograms"))
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(leftovers, vec!["a.yml".to_owned()], "no temp files left");
    }

    #[test]
    fn utf8_content_with_special_characters_round_trips() {
        let dir = scratch("utf8");
        let p = FilePersist::new(&dir, Arc::new(InlineExecutor), sink().0);
        let samples = [
            "&aHello: world # not a comment",
            "#ICON: STONE",
            "█▌░▒▓ \u{1f600} ünï",
            "123",
            "true",
            "'quoted' \"double\" \\ back",
            "multi\nline",
            "  padded  ",
            "<#ff0000>grad</#00ff00> {player} %papi_x%",
            "- dash",
            "",
        ];
        for (i, s) in samples.iter().enumerate() {
            p.save(&holo(&format!("h{i}"), s)).unwrap();
            let t = fs::read_to_string(dir.join(format!("holograms/h{i}.yml"))).unwrap();
            let (h, _) = yaml::parse_hologram(&format!("h{i}"), &t, &Defaults::default())
                .unwrap_or_else(|e| panic!("{s:?}: {e}\n{t}"));
            assert_eq!(h.pages[0].lines[0].content, *s, "{t}");
        }
    }
}
