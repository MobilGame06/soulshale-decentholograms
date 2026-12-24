//! Edge cases of the display file store (audit A).

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use super::super::{DisplayHologram, DisplayKind};
use super::*;
use crate::model::Location;

type Job = Box<dyn FnOnce() + Send>;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dh-edgea-disp-{}-{tag}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("displays")).unwrap();
    dir
}

fn block(name: &str) -> DisplayHologram {
    let mut d = DisplayHologram::new(name, DisplayKind::Block, Location::new("w", 0.0, 1.0, 2.0));
    d.block = Some("minecraft:stone".into());
    d
}

const GOOD: &str = "type: BLOCK\nlocation: {world: w, x: 0, y: 0, z: 0}\nblock: minecraft:dirt\n";

#[test]
fn a_display_in_a_sub_folder_is_saved_and_deleted_in_place() {
    let dir = scratch("sub");
    fs::create_dir_all(dir.join("displays/sub")).unwrap();
    fs::write(dir.join("displays/sub/x.yml"), GOOD).unwrap();
    let store = FileDisplayStore::new(&dir, inline_spawner());
    let mut d = scan(&dir).displays.remove(0);
    d.block = Some("minecraft:stone".into());
    store.save(&d).unwrap();
    assert!(!dir.join("displays/x.yml").exists(), "no second copy");
    let s = scan(&dir);
    assert_eq!(s.displays.len(), 1);
    assert_eq!(s.displays[0].block.as_deref(), Some("minecraft:stone"));
    assert!(store.delete("x").unwrap());
    assert!(scan(&dir).displays.is_empty(), "the file is really gone");
}

#[test]
fn unreadable_or_looping_sub_folders_do_not_hide_the_rest() {
    let dir = scratch("loop");
    let d = dir.join("displays");
    fs::write(d.join("ok.yml"), GOOD).unwrap();
    // A folder deeper than the limit.
    let mut p = d.clone();
    for i in 0..30 {
        p = p.join(format!("d{i}"));
    }
    fs::create_dir_all(&p).unwrap();
    fs::write(p.join("far.yml"), GOOD).unwrap();
    #[cfg(unix)]
    let _ = std::os::unix::fs::symlink(&d, d.join("loop"));
    #[cfg(windows)]
    let _ = std::os::windows::fs::symlink_dir(&d, d.join("loop"));
    let s = scan(&dir);
    assert!(s.displays.iter().any(|x| x.name == "ok"));
    assert!(s.displays.iter().all(|x| x.name != "far"));
}

#[test]
fn hostile_files_are_warnings() {
    let dir = scratch("hostile");
    let d = dir.join("displays");
    fs::write(d.join("bom.yml"), format!("\u{feff}{GOOD}")).unwrap();
    fs::write(d.join("crlf.yml"), GOOD.replace('\n', "\r\n")).unwrap();
    fs::write(d.join("bin.yml"), [0xffu8, 0xfe, 0x00]).unwrap();
    fs::write(d.join("zero.yml"), b"").unwrap();
    fs::write(d.join("tab.yml"), "type: BLOCK\n\tx: y\n").unwrap();
    fs::write(d.join("dup.yml"), format!("{GOOD}block: minecraft:stone\n")).unwrap();
    fs::write(
        d.join("nan.yml"),
        "type: BLOCK\nlocation: {world: w, x: .nan, y: 0, z: 0}\nblock: minecraft:dirt\n",
    )
    .unwrap();
    fs::write(
        d.join("inf.yml"),
        "type: BLOCK\nlocation: {world: w, x: .inf, y: 0, z: 0}\nblock: minecraft:dirt\n",
    )
    .unwrap();
    fs::write(d.join("big.yml"), vec![b'#'; 5 * 1024 * 1024]).unwrap();
    fs::create_dir_all(d.join("folder.yml")).unwrap();
    let s = scan(&dir);
    let names: Vec<_> = s.displays.iter().map(|x| x.name.as_str()).collect();
    assert!(
        names.contains(&"bom") && names.contains(&"crlf"),
        "{names:?} {:?}",
        s.warnings
    );
    for d in &s.displays {
        assert!(d.location.x.is_finite() && d.location.y.is_finite() && d.location.z.is_finite());
    }
    assert!(!names.contains(&"bin") && !names.contains(&"zero") && !names.contains(&"big"));
    assert!(
        !names.contains(&"nan") && !names.contains(&"inf"),
        "{names:?}"
    );
}

#[test]
fn names_that_must_not_reach_the_disk() {
    let dir = scratch("names");
    let store = FileDisplayStore::new(&dir, inline_spawner());
    for n in [
        "", "a/b", "a\\b", "..", ".", "a.b", "a:b", "CON", "nul", "Aux", "com1", "LPT1", "a b",
        "\u{e9}", "a\0",
    ] {
        assert!(store.save(&block(n)).is_err(), "{n:?}");
        assert_eq!(store.delete(n), Ok(false), "{n:?}");
    }
    assert!(fs::read_dir(dir.join("displays")).unwrap().next().is_none());
    assert!(store.save(&block("console")).is_ok());
}

#[test]
fn a_stale_write_cannot_land_after_a_newer_one_even_across_threads() {
    let dir = scratch("threads");
    let store = Arc::new(FileDisplayStore::new(&dir, inline_spawner()));
    let handles: Vec<_> = (0..4)
        .map(|t| {
            let store = store.clone();
            std::thread::spawn(move || {
                for i in 0..30 {
                    let mut d = block("x");
                    d.settings.update_interval = 1 + t * 100 + i;
                    store.save(&d).unwrap();
                    if i % 9 == 0 {
                        let _ = store.delete("x");
                    }
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    for e in fs::read_dir(dir.join("displays")).unwrap() {
        let p = e.unwrap().path();
        assert!(p.extension().is_some_and(|e| e == "yml"), "leftover {p:?}");
    }
    let s = scan(&dir);
    assert!(s.warnings.is_empty(), "{:?}", s.warnings);
}

#[test]
fn save_delete_save_queued_out_of_order_ends_with_the_file() {
    let dir = scratch("order");
    let queue: Arc<Mutex<Vec<Job>>> = Arc::default();
    let q = queue.clone();
    let spawner: Spawner = Arc::new(move |job| q.lock().unwrap().push(job));
    let store = FileDisplayStore::new(&dir, spawner);
    store.save(&block("x")).unwrap();
    let _ = store.delete("x");
    store.save(&block("x")).unwrap();
    let jobs: Vec<_> = queue.lock().unwrap().drain(..).collect();
    for job in jobs.into_iter().rev() {
        job();
    }
    assert_eq!(scan(&dir).displays.len(), 1);
}

#[test]
fn a_failing_write_is_not_a_panic() {
    let dir = scratch("fail");
    fs::create_dir_all(dir.join("displays/x.yml")).unwrap(); // a folder in the way
    let store = FileDisplayStore::new(&dir, inline_spawner());
    assert!(store.save(&block("y")).is_ok());
    assert!(dir.join("displays/y.yml").exists());
}

#[test]
fn defaults_file_edge_cases() {
    let dir = scratch("defaults");
    // Missing: written.
    let (_, w) = load_defaults(&dir);
    assert!(w.is_empty());
    let path = dir.join(defaults::FILE_NAME);
    assert!(path.exists());
    // BOM, empty, binary, oversized, a folder: never a panic, always usable defaults.
    let default_text = fs::read(&path).unwrap();
    let mut bom = b"\xef\xbb\xbf".to_vec();
    bom.extend_from_slice(&default_text);
    for bytes in [
        bom,
        Vec::new(),
        vec![0xff, 0xfe],
        vec![b'#'; 5 * 1024 * 1024],
    ] {
        fs::write(&path, &bytes).unwrap();
        let (_, _) = load_defaults(&dir);
    }
    fs::remove_file(&path).unwrap();
    fs::create_dir_all(&path).unwrap();
    let (_, w) = load_defaults(&dir);
    assert!(!w.is_empty());
}
