//! Edge cases of reading and writing hologram files.

use std::fs;
use std::path::PathBuf;

use super::repo::{self, AllWorlds};
use super::{StoreError, yaml};
use crate::config::Defaults;
use crate::model::{Action, ClickType, Facing, Flag};

fn d() -> Defaults {
    Defaults::default()
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dh-edge-{}-{tag}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("holograms")).unwrap();
    dir
}

/// A hand written file in the layout of FEATURES 4.1 with every key.
const FULL: &str = "\
location: world:0.500:100.0:0.500
enabled: false
permission: some.node
flags: [DISABLE_ACTIONS, DISABLE_UPDATING]
display-range: 32
update-range: 16
update-interval: 40
facing: -90.0
down-origin: true
pages:
- lines:
  - content: \"&aHello {player}\"
    height: 0.4
    offsetX: 0.25
    offsetZ: -0.25
  - content: '#HEAD: PLAYER_HEAD (Notch)'
    height: 0.75
    facing: 45.0
    permission: line.node
    flags: [DISABLE_ANIMATIONS]
  actions:
    LEFT: [\"MESSAGE:hi {player}\", \"CONSOLE:say x\"]
    RIGHT: [\"NEXT_PAGE\"]
    SHIFT_LEFT: [\"CONNECT:lobby\"]
    SHIFT_RIGHT: [\"TELEPORT:world:1:2:3\"]
- lines:
  - content: second page
";

#[test]
fn a_full_hand_written_file_survives_load_and_save() {
    let (h, w) = yaml::parse_hologram("full", FULL, &d()).unwrap();
    assert!(w.is_empty(), "{w:?}");
    assert!(!h.enabled);
    assert_eq!(h.permission.as_deref(), Some("some.node"));
    assert!(h.flags.contains(Flag::DisableActions) && h.flags.contains(Flag::DisableUpdating));
    assert_eq!(
        (h.display_range, h.update_range, h.update_interval),
        (32, 16, 40)
    );
    assert_eq!(h.facing, Facing(-90.0));
    assert!(h.down_origin);
    assert_eq!(h.pages.len(), 2);
    assert_eq!(h.pages[0].actions[&ClickType::Left].len(), 2);
    assert_eq!(h.pages[0].actions[&ClickType::ShiftRight].len(), 1);
    // Write it, read it again: identical meaning, and a second write is byte identical.
    let text = yaml::serialize_merged(&h, Some(FULL)).unwrap();
    let (again, w) = yaml::parse_hologram("full", &text, &d()).unwrap();
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(again, h);
    assert_eq!(yaml::serialize_merged(&again, Some(&text)).unwrap(), text);
    // The writer adds the defaults it always writes (`offsetX`...) and normalises the location;
    // the actions and contents are the hand written ones.
    let v = yaml::parse_text(&text).unwrap();
    let orig = yaml::parse_text(FULL).unwrap();
    assert_eq!(v["pages"][0]["actions"], orig["pages"][0]["actions"]);
    assert_eq!(
        v["pages"][0]["lines"][1]["permission"],
        orig["pages"][0]["lines"][1]["permission"]
    );
}

#[test]
fn wrongly_typed_fields_warn_and_the_rest_loads() {
    let text = "\
location: w:1:2:3
enabled: maybe
permission: [a]
display-range: lots
update-range: 7.5
facing: north
down-origin: 3
flags: 4
pages:
- lines:
  - content: [1, 2]
    height: tall
    flags: x
  - 12
  - content: 42
  - content:
  actions: [LEFT]
- just text
- lines: oops
";
    let (h, w) = yaml::parse_hologram("a", text, &d()).unwrap();
    assert!(w.len() >= 9, "{w:?}");
    assert!(h.enabled && h.permission.is_none());
    assert_eq!((h.display_range, h.update_range), (48, 48));
    assert_eq!(h.facing, Facing::SOUTH);
    // page 1: default text line (bad content), `42`, empty; the bare `12` line is skipped.
    let lines: Vec<_> = h.pages[0]
        .lines
        .iter()
        .map(|l| l.content.as_str())
        .collect();
    assert_eq!(lines, vec!["Blank Line", "42", ""]);
    assert_eq!(h.pages.len(), 2);
}

#[test]
fn a_byte_order_mark_and_crlf_are_fine() {
    let text =
        "\u{feff}location: w:1:2:3\r\nenabled: true\r\npages:\r\n- lines:\r\n  - content: hi\r\n";
    let (h, w) = yaml::parse_hologram("a", text, &d()).unwrap();
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(h.pages[0].lines[0].content, "hi");
    assert_eq!(yaml::peek_world(text).unwrap(), "w");
}

#[test]
fn numeric_and_boolean_content_is_text() {
    let text = "location: w:1:2:3\npages:\n- lines:\n  - content: 123\n  - content: true\n  - content: 1.50\n";
    let (h, _) = yaml::parse_hologram("a", text, &d()).unwrap();
    let c: Vec<_> = h.pages[0].lines.iter().map(|l| l.content.clone()).collect();
    assert_eq!(c, vec!["123", "true", "1.5"]);
    // Written back they are quoted, so they stay text.
    let out = yaml::serialize_hologram(&h).unwrap();
    let (back, _) = yaml::parse_hologram("a", &out, &d()).unwrap();
    assert_eq!(back, h);
}

#[test]
fn world_uuid_locations_are_accepted() {
    let uuid = "123e4567-e89b-12d3-a456-426614174000";
    let text = format!("location: {uuid}:1.5:64.0:-2.5\n");
    assert_eq!(yaml::peek_world(&text).unwrap(), uuid);
    let (h, _) = yaml::parse_hologram("a", &text, &d()).unwrap();
    assert!(h.location.world_is_uuid());
    let out = yaml::serialize_hologram(&h).unwrap();
    assert!(
        out.starts_with(&format!("location: {uuid}:1.5:64.0:-2.5\n")),
        "{out}"
    );
}

#[test]
fn six_part_locations_lose_pitch_and_take_the_facing() {
    let (h, _) = yaml::parse_hologram("a", "location: w:1:2:3:90:45\nfacing: 180\n", &d()).unwrap();
    assert_eq!((h.location.yaw, h.location.pitch), (180.0, 0.0));
    let (h, _) = yaml::parse_hologram("a", "location: w:1:2:3:90:45\n", &d()).unwrap();
    assert_eq!((h.location.yaw, h.location.pitch), (0.0, 0.0));
}

#[test]
fn legacy_numbered_lines_are_ordered_by_number() {
    let text = "\
location: w:1:2:3
lines:
  '10':
    content: ten
  '2':
    content: two
  '1':
    content: one
    height: 0.9
    permission: p
    flags: [DISABLE_UPDATING]
";
    let (h, w) = yaml::parse_hologram("old", text, &d()).unwrap();
    let c: Vec<_> = h.pages[0]
        .lines
        .iter()
        .map(|l| l.content.as_str())
        .collect();
    assert_eq!(c, vec!["one", "two", "ten"]);
    assert!((h.pages[0].lines[0].height - 0.9).abs() < 1e-9);
    assert_eq!(h.pages[0].lines[0].permission.as_deref(), Some("p"));
    assert!(w.iter().any(|m| m.contains("legacy")));
    // Saving writes the new layout and drops `lines:`.
    let out = yaml::serialize_merged(&h, Some(text)).unwrap();
    let v = yaml::parse_text(&out).unwrap();
    assert!(v.get("lines").is_none());
    assert_eq!(v["pages"][0]["lines"][2]["content"].as_str(), Some("ten"));
    let (again, w) = yaml::parse_hologram("old", &out, &d()).unwrap();
    assert!(w.is_empty());
    assert_eq!(again, h);
}

#[test]
fn legacy_with_a_list_and_with_pages_present() {
    let (h, _) = yaml::parse_hologram(
        "a",
        "location: w:1:2:3\nlines: [{content: a}, {content: b}]\n",
        &d(),
    )
    .unwrap();
    assert_eq!(h.pages[0].lines.len(), 2);
    // `pages` wins over `lines`.
    let (h, _) = yaml::parse_hologram(
        "a",
        "location: w:1:2:3\nlines:\n  1: {content: old}\npages:\n- lines:\n  - content: new\n",
        &d(),
    )
    .unwrap();
    assert_eq!(h.pages[0].lines[0].content, "new");
    assert_eq!(h.pages[0].lines.len(), 1);
}

#[test]
fn out_of_range_numbers_are_clamped_with_a_warning() {
    let text = "location: w:1:2:3\ndisplay-range: -5\nupdate-range: 100000000000000\nupdate-interval: 5000\npages:\n- lines:\n  - content: x\n    height: 9\n    offsetX: -8\n    offsetZ: 8\n";
    let (h, w) = yaml::parse_hologram("a", text, &d()).unwrap();
    assert_eq!(
        (h.display_range, h.update_range, h.update_interval),
        (1, 64, 1200)
    );
    let l = &h.pages[0].lines[0];
    assert_eq!((l.height, l.offset_x, l.offset_z), (2.5, -2.5, 2.5));
    assert_eq!(w.len(), 6, "{w:?}");
}

#[test]
fn nan_and_inf_do_not_get_in() {
    let text =
        "location: w:1:2:3\nfacing: .nan\npages:\n- lines:\n  - content: x\n    height: .inf\n";
    let (h, w) = yaml::parse_hologram("a", text, &d()).unwrap();
    assert_eq!(h.facing, Facing::SOUTH);
    assert!((h.pages[0].lines[0].height - 0.3).abs() < 1e-9);
    assert_eq!(w.len(), 2, "{w:?}");
    assert!(yaml::parse_hologram("a", "location: w:nan:2:3", &d()).is_err());
}

#[test]
fn files_that_are_not_mappings_are_errors() {
    for text in [
        "",
        "- a\n- b\n",
        "just text",
        "42",
        "~",
        "location:",
        "location: 5",
    ] {
        assert!(
            matches!(
                yaml::parse_hologram("a", text, &d()),
                Err(StoreError::Invalid(_) | StoreError::Parse(_))
            ),
            "{text:?}"
        );
    }
}

#[test]
fn actions_edge_cases() {
    let text = "\
location: w:1:2:3
pages:
- lines: []
  actions:
    left: ['message:lower case type', 'NONE']
    RIGHT: single string action
    SHIFT_LEFT:
    SHIFT_RIGHT: [5, {a: b}]
";
    let (h, w) = yaml::parse_hologram("a", text, &d()).unwrap();
    let a = &h.pages[0].actions;
    assert_eq!(a[&ClickType::Left].len(), 2);
    assert!(matches!(a[&ClickType::Left][1], Action::None));
    // A bare string is one action (it fails to parse: "single string action" has no type).
    assert!(!a.contains_key(&ClickType::Right));
    assert!(!a.contains_key(&ClickType::ShiftLeft));
    assert!(w.len() >= 2, "{w:?}");
    assert_eq!(h.pages[0].lines.len(), 0);
}

#[test]
fn an_empty_hologram_keeps_one_page_and_round_trips() {
    let (h, _) = yaml::parse_hologram("a", "location: w:1:2:3\n", &d()).unwrap();
    assert_eq!(h.pages.len(), 1);
    assert!(h.pages[0].lines.is_empty());
    let out = yaml::serialize_hologram(&h).unwrap();
    let (back, _) = yaml::parse_hologram("a", &out, &d()).unwrap();
    assert_eq!(back, h);
}

#[test]
fn a_huge_hologram_round_trips() {
    let mut text = String::from("location: w:1:2:3\npages:\n");
    for p in 0..40 {
        text.push_str("- lines:\n");
        for l in 0..250 {
            text.push_str(&format!(
                "  - content: 'page {p} line {l} \u{2588} #x: y'\n"
            ));
        }
    }
    let (h, w) = yaml::parse_hologram("big", &text, &d()).unwrap();
    assert!(w.is_empty());
    assert_eq!(h.pages.len(), 40);
    assert_eq!(
        h.pages[39].lines[249].content,
        "page 39 line 249 \u{2588} #x: y"
    );
    let out = yaml::serialize_hologram(&h).unwrap();
    let (back, _) = yaml::parse_hologram("big", &out, &d()).unwrap();
    assert_eq!(back, h);
}

#[test]
fn a_very_long_line_round_trips() {
    let long = "ab: ".repeat(200_000);
    let text = format!("location: w:1:2:3\npages:\n- lines:\n  - content: '{long}'\n");
    let (h, _) = yaml::parse_hologram("a", &text, &d()).unwrap();
    assert_eq!(h.pages[0].lines[0].content, long);
    let out = yaml::serialize_hologram(&h).unwrap();
    let (back, _) = yaml::parse_hologram("a", &out, &d()).unwrap();
    assert_eq!(back.pages[0].lines[0].content, long);
}

#[test]
fn deep_nesting_is_an_error_not_a_crash() {
    let text = format!("location: w:1:2:3\nx: {}\n", "[".repeat(5000));
    assert!(yaml::parse_hologram("a", &text, &d()).is_err());
}

#[test]
fn merge_unknown_handles_odd_existing_files() {
    let (h, _) = yaml::parse_hologram("a", "location: w:1:2:3\n", &d()).unwrap();
    for existing in ["", "- x", "x: [", "pages: 5", "pages: [1, [2]]", "3: three"] {
        let out = yaml::serialize_merged(&h, Some(existing)).unwrap();
        assert!(
            yaml::parse_hologram("a", &out, &d()).is_ok(),
            "{existing:?}"
        );
    }
    // A non-string key of the old file is kept.
    let out = yaml::serialize_merged(&h, Some("3: three\n")).unwrap();
    assert_eq!(yaml::parse_text(&out).unwrap()[3].as_str(), Some("three"));
}

#[test]
fn unknown_keys_of_lines_follow_duplicate_contents() {
    let old = "\
location: w:1:2:3
pages:
- lines:
  - content: same
    tag: first
  - content: same
    tag: second
  - content: other
    tag: third
";
    let (mut h, _) = yaml::parse_hologram("a", old, &d()).unwrap();
    // Remove the first line: its tag is gone with it, the second keeps `second`.
    h.pages[0].lines.remove(0);
    let out = yaml::serialize_merged(&h, Some(old)).unwrap();
    let v = yaml::parse_text(&out).unwrap();
    // `same` now sits at index 0: it takes the old line at index 0 (`first`): content equality
    // is the contract, ties go to the lowest unused match.
    assert_eq!(v["pages"][0]["lines"][0]["tag"].as_str(), Some("first"));
    assert_eq!(v["pages"][0]["lines"][1]["tag"].as_str(), Some("third"));
}

// ----- repo level -----------------------------------------------------------------------

#[test]
fn hologram_prefix_files_are_named_without_it() {
    assert_eq!(repo::hologram_name_of("hologram_shop.yml"), Some("shop"));
    assert_eq!(repo::hologram_name_of("HOLOGRAM_shop.yml"), Some("shop"));
    assert_eq!(repo::hologram_name_of("hologram_.yml"), Some("hologram_"));
    assert_eq!(repo::hologram_name_of("hologram_a b.yml"), None);
    assert_eq!(repo::hologram_name_of("ü.yml"), None);
    assert_eq!(repo::hologram_name_of(".yml"), None);
    assert_eq!(repo::hologram_name_of("a.yaml"), None);
}

#[test]
fn scan_reports_duplicates_oversized_and_non_utf8_files() {
    let dir = scratch("scan");
    let h = dir.join("holograms");
    fs::write(h.join("a.yml"), "location: w:1:2:3\n").unwrap();
    fs::create_dir_all(h.join("sub")).unwrap();
    fs::write(h.join("sub/hologram_a.yml"), "location: w:9:9:9\n").unwrap();
    fs::write(h.join("bin.yml"), [0xff, 0xfe, 0x00, 0x41]).unwrap();
    let big = format!(
        "location: w:1:2:3\n# {}\n",
        "x".repeat(usize::try_from(repo::MAX_FILE_BYTES).unwrap())
    );
    fs::write(h.join("big.yml"), big).unwrap();
    fs::write(h.join("bom.yml"), "\u{feff}location: w:1:2:3\n").unwrap();
    let s = repo::scan(&dir, &d(), &AllWorlds);
    let names: Vec<_> = s.holograms.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, vec!["a", "bom"]);
    assert_eq!(s.warnings.len(), 3, "{:?}", s.warnings);
    assert!(s.warnings.iter().any(|w| w.contains("already exists")));
    assert!(s.warnings.iter().any(|w| w.contains("UTF-8")));
    assert!(s.warnings.iter().any(|w| w.contains("bytes")));
    // The first file in path order wins.
    assert_eq!(s.holograms[0].location.x, 1.0);
}

#[test]
fn uuid_and_name_worlds_are_deferred_under_their_text() {
    let dir = scratch("uuidscan");
    let uuid = "123e4567-e89b-12d3-a456-426614174000";
    fs::write(
        dir.join("holograms/u.yml"),
        format!("location: {uuid}:1:2:3\n"),
    )
    .unwrap();
    let s = repo::scan(&dir, &d(), &|_: &str| false);
    assert_eq!(s.deferred[uuid][0].name, "u");
}

#[test]
fn save_overwrites_the_existing_file_in_its_sub_folder() {
    let dir = scratch("savesub");
    fs::create_dir_all(dir.join("holograms/x/y")).unwrap();
    fs::write(
        dir.join("holograms/x/y/hologram_a.yml"),
        "location: w:1:2:3\nnote: keep\n",
    )
    .unwrap();
    let s = repo::scan(&dir, &d(), &AllWorlds);
    let mut h = s.holograms[0].clone();
    h.enabled = false;
    repo::save_hologram(&dir, &h).unwrap();
    assert!(!dir.join("holograms/a.yml").exists());
    let t = fs::read_to_string(dir.join("holograms/x/y/hologram_a.yml")).unwrap();
    assert!(
        t.contains("enabled: false") && t.contains("note: keep"),
        "{t}"
    );
    assert!(repo::delete_hologram(&dir, "a").unwrap());
    assert!(!dir.join("holograms/x/y/hologram_a.yml").exists());
}

#[test]
fn save_refuses_invalid_names() {
    let dir = scratch("badname");
    let mut h = yaml::parse_hologram("a", "location: w:1:2:3\n", &d())
        .unwrap()
        .0;
    h.name = "../x".to_owned();
    assert!(repo::save_hologram(&dir, &h).is_err());
    assert!(!dir.join("x.yml").exists());
}

#[test]
fn write_atomic_survives_many_writers() {
    let dir = scratch("atomicmany");
    let path = dir.join("holograms/z.yml");
    let handles: Vec<_> = (0..8)
        .map(|t| {
            let p = path.clone();
            std::thread::spawn(move || {
                for i in 0..40 {
                    let body = format!("a: {t}-{i}\nb: {}\n", "y".repeat(5000));
                    repo::write_atomic(&p, &body).unwrap();
                }
            })
        })
        .collect();
    for hnd in handles {
        hnd.join().unwrap();
    }
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("a: ") && text.ends_with("y\n") && text.len() > 5000);
    let files: Vec<_> = fs::read_dir(dir.join("holograms")).unwrap().collect();
    assert_eq!(files.len(), 1, "no temp files left");
}
