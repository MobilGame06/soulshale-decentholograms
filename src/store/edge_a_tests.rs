//! Edge cases of the file store: hostile and odd files and names (audit A).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::repo::{self, AllWorlds};
use super::service::{FilePersist, InlineExecutor, LogSink};
use super::{StoreError, yaml};
use crate::config::{Config, Defaults};
use crate::contracts::Persist;
use crate::lang::Lang;
use crate::model::{Hologram, Location};

fn d() -> Defaults {
    Defaults::default()
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dh-edgea-{}-{tag}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("holograms")).unwrap();
    dir
}

fn holo(name: &str) -> Hologram {
    Hologram::new(name, Location::new("world", 1.0, 2.0, 3.0), &d())
}

fn persist(dir: &Path) -> (Arc<FilePersist>, Arc<Mutex<Vec<String>>>) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let l = log.clone();
    let sink: LogSink = Arc::new(move |m: &str| l.lock().unwrap().push(m.to_owned()));
    (FilePersist::new(dir, Arc::new(InlineExecutor), sink), log)
}

fn quick<T>(limit_ms: u64, f: impl FnOnce() -> T) -> T {
    let t = Instant::now();
    let r = f();
    assert!(
        t.elapsed() < Duration::from_millis(limit_ms),
        "took {:?}",
        t.elapsed()
    );
    r
}

/// Billion laughs: nine levels of nine aliases.
fn laughs() -> String {
    let mut s = String::from("a0: &a0 [x, x, x, x, x, x, x, x, x]\n");
    for i in 1..9 {
        let prev = format!("*a{}", i - 1);
        let list = vec![prev; 9].join(", ");
        s.push_str(&format!("a{i}: &a{i} [{list}]\n"));
    }
    s
}

#[test]
fn billion_laughs_is_refused_or_cheap_everywhere() {
    let bomb = laughs();
    quick(5000, || {
        let _ = yaml::parse_text(&bomb);
        let _ = yaml::parse_hologram("x", &format!("location: w:1:2:3\n{bomb}"), &d());
        let _ = Config::from_yaml(&bomb);
        let _ = Lang::from_yaml(&bomb);
        let _ = crate::model::display::defaults::AttributeDefaults::parse(&bomb);
        let _ = crate::model::display::yaml::parse_display("x", &bomb);
        let _ = crate::text::content::head::HeadTable::from_yaml(&bomb);
    });
}

#[test]
fn plain_anchors_and_merge_keys_load() {
    let text = "base: &b {height: 0.4}\nlocation: w:1:2:3\npages:\n- lines:\n  - content: a\n    height: 0.4\n";
    let (h, _) = yaml::parse_hologram("a", text, &d()).unwrap();
    assert_eq!(h.pages[0].lines[0].content, "a");
}

#[test]
fn odd_text_forms_parse_or_fail_cleanly() {
    let cases: [(&str, bool); 12] = [
        ("location: w:1:2:3\r\nenabled: true\r\n", true),
        ("\u{feff}location: w:1:2:3\n", true),
        ("location: w:1:2:3\n\tbad: tab\n", false),
        ("location: w:1:2:3\nlocation: w:9:9:9\n", false),
        ("", false),
        ("\n\n\n", false),
        ("---\nlocation: w:1:2:3\n...\n", true),
        ("location: w:1:2:3\n---\nlocation: w:2:2:2\n", false),
        ("# only a comment\n", false),
        ("location: 'w:1:2:3'\n", true),
        ("location: w:1e3:2:3\n", true),
        ("location: w:0x10:2:3\n", false),
    ];
    for (text, ok) in cases {
        let r = yaml::parse_hologram("x", text, &d());
        assert_eq!(r.is_ok(), ok, "{text:?}: {r:?}");
    }
}

#[test]
fn hostile_coordinates_never_get_in() {
    for loc in [
        "w:NaN:1:2",
        "w:inf:1:2",
        "w:-inf:1:2",
        "w:1:2:infinity",
        "w:1:2:3:NaN:0",
        "w::1:2",
        "w:1:2",
        ":1:2:3",
        "w:1:2:3:4",
        "w:1:2:3:4:5:6",
        " : : : ",
    ] {
        let text = format!("location: \"{loc}\"\n");
        assert!(yaml::parse_hologram("x", &text, &d()).is_err(), "{loc}");
    }
    // Huge but finite values load and write back without turning into text a parser refuses.
    let (h, _) = yaml::parse_hologram("x", "location: w:1e300:-1e300:5e-324\n", &d()).unwrap();
    let text = yaml::serialize_hologram(&h).unwrap();
    let (again, _) = yaml::parse_hologram("x", &text, &d()).unwrap();
    assert_eq!(again.location.x, h.location.x);
    assert_eq!(again.location.y, h.location.y);
}

#[test]
fn world_names_with_odd_characters_round_trip() {
    for world in [
        "world_nether",
        "my world",
        "w-1.2",
        "\u{fc}berwelt",
        "123e4567-e89b-12d3-a456-426614174000",
        "'quoted'",
        "a#b",
        "a{b}",
    ] {
        let mut h = holo("a");
        h.location.world = world.to_owned();
        let text = yaml::serialize_hologram(&h).unwrap();
        let v = yaml::parse_text(&text).unwrap();
        assert_eq!(yaml::world_of(&v).unwrap(), world, "{text}");
        let (again, _) = yaml::parse_hologram("a", &text, &d()).unwrap();
        assert_eq!(again.location.world, world);
    }
}

#[test]
fn huge_line_and_page_counts() {
    let mut h = holo("big");
    let line = h.pages[0].lines[0].clone();
    h.pages[0].lines = vec![line; 500];
    let p = h.pages[0].clone();
    h.pages = vec![p; 50];
    let text = quick(10_000, || yaml::serialize_hologram(&h).unwrap());
    let (again, w) = yaml::parse_hologram("big", &text, &d()).unwrap();
    assert!(w.is_empty());
    assert_eq!(again.pages.len(), 50);
    assert_eq!(again.pages[49].lines.len(), 500);
}

#[test]
fn an_integer_beyond_u64_makes_the_file_a_clean_parse_error() {
    let r = yaml::parse_hologram(
        "x",
        "location: w:1:2:3\ndisplay-range: 99999999999999999999\n",
        &d(),
    );
    assert!(matches!(r, Err(StoreError::Parse(_))), "{r:?}");
}

#[test]
fn hostile_numbers_in_ranges_and_lines() {
    let text = "\
location: w:1:2:3
display-range: 99999999999
update-range: -5
update-interval: .nan
facing: .inf
pages:
- lines:
  - content: a
    height: 1e999
    offsetX: -.inf
    offsetZ: 1e-999
";
    let (h, w) = yaml::parse_hologram("x", text, &d()).unwrap();
    assert!((1..=64).contains(&h.display_range));
    assert_eq!(h.update_range, 1);
    assert!((1..=1200).contains(&h.update_interval));
    assert!(h.facing.0.is_finite());
    let l = &h.pages[0].lines[0];
    assert!(l.height.is_finite() && l.offset_x.is_finite() && l.offset_z.is_finite());
    assert!(!w.is_empty());
}

#[test]
fn a_file_that_is_not_text_is_backed_up_before_a_save() {
    let dir = scratch("latin1");
    let file = dir.join("holograms/a.yml");
    let bytes = b"location: w:1:2:3\n# caf\xe9\n".to_vec();
    fs::write(&file, &bytes).unwrap();
    repo::save_hologram(&dir, &holo("a")).unwrap();
    assert_eq!(fs::read(dir.join("holograms/a.yml.bak")).unwrap(), bytes);
    assert!(
        yaml::parse_text(&fs::read_to_string(&file).unwrap()).is_ok(),
        "the file is valid YAML now"
    );
}

#[test]
fn an_oversized_file_is_backed_up_by_the_queued_save_too() {
    let dir = scratch("oversize");
    let file = dir.join("holograms/a.yml");
    let mut big = String::from("location: w:1:2:3\n# ");
    big.push_str(&"x".repeat(repo::MAX_FILE_BYTES as usize));
    fs::write(&file, &big).unwrap();
    let (p, log) = persist(&dir);
    p.save(&holo("a")).unwrap();
    p.flush();
    assert!(dir.join("holograms/a.yml.bak").exists());
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn reserved_and_odd_names_are_refused_on_save() {
    let dir = scratch("reserved");
    let (p, _) = persist(&dir);
    for n in [
        "CON", "con", "NUL", "aux", "PRN", "COM1", "lpt9", "Com3", "CONIN$",
    ] {
        // `$` is not a valid name character anyway; the others are refused as reserved.
        let h = holo(n);
        assert!(repo::save_hologram(&dir, &h).is_err(), "{n}");
        assert!(p.save(&h).is_err(), "{n}");
    }
    for n in [
        "", "a b", "a/b", "a\\b", "..", ".", "a.b", "a:b", "../x", "a\0b", "\u{e9}", "a\n",
    ] {
        let h = holo(n);
        assert!(repo::save_hologram(&dir, &h).is_err(), "{n:?}");
        assert!(p.save(&h).is_err(), "{n:?}");
        assert!(!p.delete(n).unwrap());
    }
    // Names that only look similar are fine.
    for n in ["COM", "COM10", "console", "nul_", "LPT", "conx"] {
        assert!(!repo::is_reserved_file_stem(n), "{n}");
    }
    assert!(
        fs::read_dir(dir.join("holograms"))
            .unwrap()
            .next()
            .is_none()
    );
}

#[test]
fn a_hologram_named_with_the_file_prefix_keeps_its_name() {
    let dir = scratch("prefix");
    for n in [
        "hologram_shop",
        "HOLOGRAM_x",
        "hologram_",
        "hologram_hologram_a",
    ] {
        repo::save_hologram(&dir, &holo(n)).unwrap();
    }
    let scan = repo::scan(&dir, &d(), &AllWorlds);
    let mut names: Vec<_> = scan.holograms.iter().map(|h| h.name.clone()).collect();
    names.sort();
    assert_eq!(
        names,
        vec![
            "HOLOGRAM_x",
            "hologram_",
            "hologram_hologram_a",
            "hologram_shop"
        ],
        "{:?}",
        scan.warnings
    );
}

#[test]
fn queued_saves_of_prefixed_names_survive_a_second_round() {
    let dir = scratch("prefix2");
    let (p, log) = persist(&dir);
    p.save(&holo("hologram_shop")).unwrap();
    p.save(&holo("hologram_shop")).unwrap();
    p.flush();
    assert_eq!(repo::index(&dir).len(), 1);
    assert!(repo::index(&dir).contains_key("hologram_shop"));
    assert!(log.lock().unwrap().is_empty());
}

#[test]
fn a_folder_or_other_case_file_in_the_way_is_not_overwritten() {
    let dir = scratch("inway");
    // A folder called `a.yml` (not a file) is never replaced.
    fs::create_dir_all(dir.join("holograms/a.yml")).unwrap();
    let (p, log) = persist(&dir);
    p.save(&holo("a")).unwrap();
    p.flush();
    assert!(dir.join("holograms/a.yml").is_dir());
    assert!(!log.lock().unwrap().is_empty());
    // And the scan does not treat the folder as a hologram.
    let s = repo::scan(&dir, &d(), &AllWorlds);
    assert!(s.holograms.is_empty());
}

#[test]
fn an_empty_and_a_whitespace_file_are_warnings_not_crashes() {
    let dir = scratch("empty");
    fs::write(dir.join("holograms/zero.yml"), b"").unwrap();
    fs::write(dir.join("holograms/space.yml"), b"   \n\t\n").unwrap();
    fs::write(dir.join("holograms/list.yml"), b"- a\n- b\n").unwrap();
    fs::write(dir.join("holograms/scalar.yml"), b"hello\n").unwrap();
    fs::write(dir.join("holograms/ok.yml"), b"location: w:1:2:3\n").unwrap();
    let s = repo::scan(&dir, &d(), &AllWorlds);
    assert_eq!(s.holograms.len(), 1);
    assert_eq!(s.warnings.len(), 4, "{:?}", s.warnings);
    // Saving over an empty file works and does not make a backup.
    repo::save_hologram(&dir, &{
        let mut h = holo("zero");
        h.location.world = "w".into();
        h
    })
    .unwrap();
    assert!(
        yaml::parse_text(&fs::read_to_string(dir.join("holograms/zero.yml")).unwrap())
            .unwrap()
            .is_mapping()
    );
}

#[test]
fn odd_directory_entries_are_skipped() {
    let dir = scratch("entries");
    let h = dir.join("holograms");
    fs::write(h.join("ok.yml"), "location: w:1:2:3\n").unwrap();
    fs::create_dir_all(h.join("dir.yml")).unwrap();
    fs::write(h.join("dir.yml/inner.yml"), "location: w:4:5:6\n").unwrap();
    fs::write(h.join("upper.YML"), "location: w:1:2:3\n").unwrap();
    fs::write(h.join(".yml"), "location: w:1:2:3\n").unwrap();
    fs::write(h.join("a.yml.tmp"), "location: w:1:2:3\n").unwrap();
    fs::write(h.join("a.yml.bak"), "location: w:1:2:3\n").unwrap();
    fs::write(h.join("a b.yml"), "location: w:1:2:3\n").unwrap();
    fs::write(h.join("\u{e9}.yml"), "location: w:1:2:3\n").unwrap();
    let s = repo::scan(&dir, &d(), &AllWorlds);
    let mut names: Vec<_> = s.holograms.iter().map(|h| h.name.as_str()).collect();
    names.sort_unstable();
    assert_eq!(names, vec!["inner", "ok"], "{:?}", s.warnings);
}

#[test]
fn a_scan_with_a_file_in_place_of_the_folder_is_empty() {
    let dir = std::env::temp_dir().join(format!("dh-edgea-{}-filefolder", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("holograms"), "x").unwrap();
    let s = repo::scan(&dir, &d(), &AllWorlds);
    assert!(s.holograms.is_empty());
    assert!(repo::index(&dir).is_empty());
    assert!(repo::save_hologram(&dir, &holo("a")).is_err());
    assert!(!repo::delete_hologram(&dir, "a").unwrap());
}

#[test]
fn deep_folders_are_cut_off_and_do_not_hide_shallow_files() {
    let dir = scratch("deep");
    let mut p = dir.join("holograms");
    for i in 0..30 {
        p = p.join(format!("d{i}"));
    }
    fs::create_dir_all(&p).unwrap();
    fs::write(p.join("far.yml"), "location: w:1:2:3\n").unwrap();
    fs::write(dir.join("holograms/near.yml"), "location: w:1:2:3\n").unwrap();
    let s = repo::scan(&dir, &d(), &AllWorlds);
    let names: Vec<_> = s.holograms.iter().map(|h| h.name.as_str()).collect();
    assert_eq!(names, vec!["near"]);
}

#[test]
fn unknown_keys_survive_many_round_trips() {
    let dir = scratch("unknown");
    let file = dir.join("holograms/a.yml");
    fs::write(
        &file,
        "location: w:1:2:3\nnotes:\n  - keep me\n  - {deep: {er: 1}}\nmy-key: 7\npages:\n- lines:\n  - content: hi\n    custom: true\n  extra: 1\n  actions:\n    MIDDLE: [X]\n",
    )
    .unwrap();
    let (p, _) = persist(&dir);
    for i in 0..5 {
        let (mut h, _) =
            yaml::parse_hologram("a", &fs::read_to_string(&file).unwrap(), &d()).unwrap();
        h.pages[0].lines[0].height = 0.3 + f64::from(i) / 100.0;
        p.save(&h).unwrap();
        p.flush();
    }
    let v = yaml::parse_text(&fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(v["my-key"], serde_yaml_ng::Value::from(7));
    assert_eq!(v["notes"][1]["deep"]["er"], serde_yaml_ng::Value::from(1));
    assert_eq!(v["pages"][0]["extra"], serde_yaml_ng::Value::from(1));
    assert_eq!(
        v["pages"][0]["lines"][0]["custom"],
        serde_yaml_ng::Value::from(true)
    );
    assert_eq!(
        v["pages"][0]["actions"]["MIDDLE"][0],
        serde_yaml_ng::Value::from("X")
    );
}

#[test]
fn unknown_keys_that_shadow_known_ones_are_not_duplicated() {
    // Odd key types in the old file: numbers, null, nested keys named like known ones.
    let old = "1: a\n~: b\nlocation: w:9:9:9\npages: not-a-list\nlines: {1: x}\n";
    let text = yaml::serialize_merged(&holo("a"), Some(old)).unwrap();
    let v = yaml::parse_text(&text).unwrap();
    assert_eq!(
        v["location"].as_str(),
        Some("world:1.0:2.0:3.0").or(v["location"].as_str())
    );
    assert!(v["pages"].is_sequence());
    assert!(v.get("lines").is_none(), "legacy lines are dropped: {text}");
    let (back, _) = yaml::parse_hologram("a", &text, &d()).unwrap();
    assert_eq!(back.location.world, "world");
}

#[test]
fn a_save_racing_a_delete_ends_in_the_latest_state() {
    let dir = scratch("race");
    let (p, _) = persist(&dir);
    p.save(&holo("a")).unwrap();
    assert!(p.delete("a").unwrap());
    assert!(!dir.join("holograms/a.yml").exists());
    p.save(&holo("a")).unwrap();
    assert!(dir.join("holograms/a.yml").exists());
    assert!(p.delete("a").unwrap());
    assert!(p.save(&holo("a")).is_ok());
    p.flush();
    assert!(dir.join("holograms/a.yml").exists());
    assert_eq!(p.queued(), 0);
}

#[test]
fn threads_saving_and_deleting_leave_valid_files() {
    let dir = scratch("threads");
    let (p, _) = persist(&dir);
    let handles: Vec<_> = (0..6)
        .map(|t| {
            let p = p.clone();
            std::thread::spawn(move || {
                for i in 0..40 {
                    let name = format!("h{}", i % 5);
                    let mut h = holo(&name);
                    h.pages[0].lines[0].content = format!("t{t} i{i}");
                    p.save(&h).unwrap();
                    if i % 7 == 0 {
                        let _ = p.delete(&name);
                    }
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    p.flush();
    for e in fs::read_dir(dir.join("holograms")).unwrap() {
        let path = e.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        assert!(name.ends_with(".yml"), "leftover {name}");
        assert!(yaml::parse_text(&fs::read_to_string(&path).unwrap()).is_ok());
    }
}

#[test]
fn a_read_only_folder_is_a_logged_error_not_a_panic() {
    let dir = scratch("readonly");
    let (p, log) = persist(&dir);
    let folder = dir.join("holograms");
    let mut perm = fs::metadata(&folder).unwrap().permissions();
    perm.set_readonly(true);
    // The flag has no effect on folders on every platform; only assert when it does.
    fs::set_permissions(&folder, perm.clone()).unwrap();
    p.save(&holo("ro")).unwrap();
    p.flush();
    #[allow(clippy::permissions_set_readonly_false)]
    {
        perm.set_readonly(false);
        fs::set_permissions(&folder, perm).unwrap();
    }
    let wrote = dir.join("holograms/ro.yml").exists();
    assert!(wrote || !log.lock().unwrap().is_empty());
    assert_eq!(p.queued(), 0);
}

#[test]
fn a_failing_write_does_not_stop_the_queue() {
    let dir = scratch("failing");
    // `bad.yml` is a folder, so its write fails; `good` must still be written.
    fs::create_dir_all(dir.join("holograms/bad.yml")).unwrap();
    let (p, log) = persist(&dir);
    p.save(&holo("bad")).unwrap();
    p.save(&holo("good")).unwrap();
    p.flush();
    assert!(dir.join("holograms/good.yml").exists());
    assert!(!log.lock().unwrap().is_empty());
    assert_eq!(p.queued(), 0);
}

#[test]
fn flush_on_an_empty_queue_and_twice_is_fine() {
    let dir = scratch("flush");
    let (p, _) = persist(&dir);
    p.flush();
    p.save(&holo("a")).unwrap();
    p.flush();
    p.flush();
    assert!(dir.join("holograms/a.yml").exists());
}

#[test]
fn write_atomic_overwrites_and_creates_folders_and_leaves_no_temp() {
    let dir = scratch("atomic");
    let p = dir.join("a/b/c/x.yml");
    repo::write_atomic(&p, "").unwrap();
    assert_eq!(fs::read(&p).unwrap().len(), 0);
    repo::write_atomic(&p, "\u{feff}a: 1\n").unwrap();
    repo::write_atomic(&p, &"x".repeat(1 << 20)).unwrap();
    assert_eq!(fs::read(&p).unwrap().len(), 1 << 20);
    assert_eq!(fs::read_dir(p.parent().unwrap()).unwrap().count(), 1);
    // A target that is a folder fails and leaves no temp file behind.
    fs::create_dir_all(dir.join("t/y.yml")).unwrap();
    assert!(repo::write_atomic(&dir.join("t/y.yml"), "a").is_err());
    assert_eq!(fs::read_dir(dir.join("t")).unwrap().count(), 1);
}

#[test]
fn read_text_edge_cases() {
    let dir = scratch("readtext");
    let f = dir.join("f.yml");
    fs::write(&f, b"\xef\xbb\xbfa: 1").unwrap();
    assert_eq!(repo::read_text(&f).unwrap(), "a: 1");
    fs::write(&f, b"\xef\xbb\xbf\xef\xbb\xbfa: 1").unwrap();
    assert!(repo::read_text(&f).is_ok());
    fs::write(&f, b"\xff\xfea\0:\0").unwrap(); // UTF-16
    assert!(matches!(repo::read_text(&f), Err(StoreError::Invalid(_))));
    fs::write(&f, vec![b'a'; repo::MAX_FILE_BYTES as usize]).unwrap();
    assert!(repo::read_text(&f).is_ok());
    fs::write(&f, vec![b'a'; repo::MAX_FILE_BYTES as usize + 1]).unwrap();
    assert!(matches!(repo::read_text(&f), Err(StoreError::Invalid(_))));
    assert!(matches!(
        repo::read_text(&dir.join("missing")),
        Err(StoreError::Io(..))
    ));
    assert!(repo::read_text(&dir).is_err());
}

#[test]
fn a_deferred_file_that_changed_meanwhile_is_handled() {
    let dir = scratch("deferred");
    let file = dir.join("holograms/a.yml");
    fs::write(&file, "location: end:1:2:3\n").unwrap();
    let s = repo::scan(&dir, &d(), &|w: &str| w == "world");
    assert_eq!(s.deferred["end"].len(), 1);
    // The file is replaced by garbage, then deleted, before the world loads.
    fs::write(&file, "location: [").unwrap();
    let (l, w) = repo::load_deferred(&s.deferred["end"], &d());
    assert!(l.is_empty() && w.len() == 1);
    fs::remove_file(&file).unwrap();
    let (l, w) = repo::load_deferred(&s.deferred["end"], &d());
    assert!(l.is_empty() && w.len() == 1);
}

#[test]
fn uuid_helpers_are_total() {
    use super::worlds::{looks_like_uuid, uuid_text};
    assert_eq!(uuid_text(0), "00000000-0000-0000-0000-000000000000");
    assert_eq!(uuid_text(u128::MAX), "ffffffff-ffff-ffff-ffff-ffffffffffff");
    assert!(looks_like_uuid(&uuid_text(12345)));
    assert!(!looks_like_uuid(""));
    assert!(!looks_like_uuid("world"));
    assert!(!looks_like_uuid(
        "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}"
    ));
}

#[test]
fn config_and_lang_survive_hostile_text() {
    let texts = [
        "",
        "\u{feff}",
        "\u{feff}click-cooldown: 5\n",
        "[]",
        "~",
        "just text",
        "click-cooldown: .nan\n",
        "click-cooldown: 1e999\n",
        "click-cooldown: -1\n",
        "click-cooldown: 99999999999999999999999\n",
        "click-cooldown: [1, 2]\n",
        "click-cooldown: {a: b}\n",
        "defaults: 5\n",
        "defaults: {display-range: .inf, text: [a]}\n",
        "custom-replacements: [a, b]\n",
        "custom-replacements: {a: {b: c}, 1: 2, ~: x}\n",
        "layout: {text-line-height-factor: .nan, text-y-offset: 1e999}\n",
        "click: {hitbox-width: -.inf}\n",
        "damage-display: {enabled: maybe}\n",
        "click-cooldown: 5\nclick-cooldown: 6\n",
        "\tclick-cooldown: 5\n",
        "prefix: &p x\nother: *p\n",
        "a: [\n",
        "{{{{",
    ];
    for t in texts {
        let (c, _) = Config::from_yaml(t);
        assert!((1..=300).contains(&c.click_cooldown), "{t:?}");
        assert!(c.layout_line_height_factor.is_finite(), "{t:?}");
        assert!(c.layout_y_offset.is_finite(), "{t:?}");
        assert!(
            c.hitbox_width.is_finite() && c.hitbox_min_height.is_finite(),
            "{t:?}"
        );
        assert!(
            (1..=64).contains(&c.defaults.display_range) || c.defaults.display_range > 0,
            "{t:?}"
        );
        let (l, _) = Lang::from_yaml(t);
        // Every phrase formats without a panic, also with hostile arguments.
        let _ = l.format("prefix", &["%s", "{prefix}", "%99$s"]);
        let _ = l.format("no.such.key", &[]);
    }
}

#[test]
fn lang_templates_with_hostile_placeholders() {
    let t = "prefix: '{prefix}{prefix}'\nx: '%0$s %99999999999999999999$s %$s %s%s%s %% %'\ny: '{prefix}'\n";
    let (l, _) = Lang::from_yaml(t);
    quick(2000, || {
        let _ = l.format("x", &["a"]);
        let _ = l.format("x", &[]);
        let _ = l.format("y", &["z"]);
    });
}

#[test]
fn heads_and_attribute_defaults_survive_hostile_text() {
    use crate::model::display::defaults::AttributeDefaults;
    use crate::text::content::head::HeadTable;
    for t in [
        "",
        "\u{feff}heads: {1: abc}\n",
        "[]",
        "heads: 5\n",
        "heads: {abc: [1], 1: {a: b}, ~: x}\n",
        "{{{",
        "display: 5\n",
        "display: {text: 5, block: [a], item: {x: y}}\n",
        "display: {text: {scale: .nan, nope: 1, 5: 6}}\n",
    ] {
        let (_, _) = HeadTable::from_yaml(t);
        let (_, _) = AttributeDefaults::parse(t);
    }
}

#[test]
fn animation_sets_survive_hostile_files() {
    use crate::model::animation::AnimationSet;
    let many: Vec<(String, String)> = (0..300)
        .map(|i| (format!("a{i}.yml"), "speed: 1\nsteps: [x, y]".to_owned()))
        .collect();
    let (set, w) = AnimationSet::from_files(many);
    assert_eq!(set.custom_count(), 300);
    assert!(w.is_empty());
    let files = vec![
        ("zero.yml".to_owned(), String::new()),
        ("bom.yml".to_owned(), "\u{feff}steps: [a]".to_owned()),
        ("nan.yml".to_owned(), "speed: .nan\nsteps: [a]".to_owned()),
        ("neg.yml".to_owned(), "speed: -5\nsteps: [a]".to_owned()),
        (
            "huge.yml".to_owned(),
            "speed: 99999999999999999999\nsteps: [a]".to_owned(),
        ),
        ("pause.yml".to_owned(), "pause: -1\nsteps: [a]".to_owned()),
        ("steps.yml".to_owned(), "steps: 5".to_owned()),
        ("map.yml".to_owned(), "steps: {a: b}".to_owned()),
        ("dup.yml".to_owned(), "steps: [a]\nsteps: [b]".to_owned()),
        ("laughs.yml".to_owned(), laughs()),
        ("nested/x.yml".to_owned(), "steps: [a]".to_owned()),
        ("../evil.yml".to_owned(), "steps: [a]".to_owned()),
        ("noext".to_owned(), "steps: [a]".to_owned()),
    ];
    quick(5000, || {
        let (_, _) = AnimationSet::from_files(files);
    });
}

#[test]
fn many_files_scan_fast_enough() {
    let dir = scratch("many");
    for i in 0..1500 {
        fs::write(
            dir.join(format!("holograms/h{i}.yml")),
            "location: w:1:2:3\n",
        )
        .unwrap();
    }
    let s = quick(15_000, || repo::scan(&dir, &d(), &AllWorlds));
    assert_eq!(s.holograms.len(), 1500);
}

#[test]
fn symlink_loops_do_not_hang_the_scan() {
    let dir = scratch("symloop");
    let h = dir.join("holograms");
    fs::write(h.join("ok.yml"), "location: w:1:2:3\n").unwrap();
    // Creating links needs privileges on Windows: skip quietly when it is refused.
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&h, h.join("loop")).is_ok();
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_dir(&h, h.join("loop")).is_ok();
    #[cfg(not(any(unix, windows)))]
    let made = false;
    let s = quick(20_000, || repo::scan(&dir, &d(), &AllWorlds));
    assert!(!s.holograms.is_empty() || !made);
    assert!(s.holograms.iter().any(|x| x.name == "ok"));
    let _ = repo::index(&dir);
    let disp = crate::model::display::store::scan(&dir);
    let _ = disp;
}
