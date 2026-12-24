//! Edge cases of `/dh convert` (audit area E).

use std::path::PathBuf;
use std::sync::Mutex;

use super::*;
use crate::commands::Sender;
use crate::config::{Config, Defaults};
use crate::contracts::{
    HologramEdit, HologramView, IdleEngine, MemoryRegistry, NoPlayers, Persist,
};
use crate::convert::{Converted, MAX_NOTES};
use crate::lang::Lang;
use crate::model::{Hologram, Location, PlayerId};
use crate::store::StoreError;

#[derive(Default)]
struct Saved(Mutex<Vec<String>>);

impl Persist for Saved {
    fn save(&self, h: &Hologram) -> Result<(), StoreError> {
        self.0.lock().unwrap().push(h.name.clone());
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<bool, StoreError> {
        Ok(false)
    }
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dh-edge-e-conv-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn holo(name: &str) -> Hologram {
    Hologram::new(
        name,
        Location::new("w", 0.0, 0.0, 0.0),
        &Defaults::default(),
    )
}

fn with_env<R>(
    registry: &MemoryRegistry,
    persist: &dyn Persist,
    f: impl FnOnce(&Env<'_>) -> R,
) -> R {
    let (lang, config) = (Lang::default(), Config::default());
    let allow = |_: &str| true;
    let env = Env {
        lang: &lang,
        config: &config,
        plugin_name: "DecentHolograms",
        version: "0.1.0",
        has_node: &allow,
        sender: Sender::Player(PlayerId(1)),
        registry,
        persist,
        engine: &IdleEngine,
        players: &NoPlayers,
        host: &crate::commands::NoHost,
        displays: &crate::model::display::hub::DisplayHub::new(),
        editor: &crate::editor::NoEditor,
    };
    f(&env)
}

fn converted(names: &[&str]) -> Converted {
    let holograms: Vec<Hologram> = names.iter().map(|n| holo(n)).collect();
    Converted {
        report: Report::of(holograms.len(), 0, 0),
        holograms,
        notes: Vec::new(),
    }
}

#[test]
fn a_name_that_differs_only_by_case_counts_as_taken() {
    let registry = MemoryRegistry::default();
    registry.insert(holo("shop")).unwrap();
    let saved = Saved::default();
    let applied = with_env(&registry, &saved, |env| {
        apply(env, converted(&["Shop", "SHOP", "new", "NEW"]))
    });
    assert_eq!(applied.report, Report::of(1, 3, 0));
    assert_eq!(registry.names(), vec!["new", "shop"]);
    assert_eq!(*saved.0.lock().unwrap(), vec!["new"]);
}

#[test]
fn many_taken_names_produce_a_bounded_number_of_notes() {
    let registry = MemoryRegistry::default();
    let names: Vec<String> = (0..2_000).map(|i| format!("h{i}")).collect();
    for n in &names {
        registry.insert(holo(n)).unwrap();
    }
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let applied = with_env(&registry, &Saved::default(), |env| {
        apply(env, converted(&refs))
    });
    assert_eq!(applied.report, Report::of(0, 2_000, 0));
    assert!(
        applied.notes.len() <= MAX_NOTES + 1,
        "{}",
        applied.notes.len()
    );
    assert!(applied.notes.last().unwrap().contains("more notes"));
}

#[test]
fn an_invalid_name_from_a_converter_fails_instead_of_being_registered() {
    let registry = MemoryRegistry::default();
    let applied = with_env(&registry, &Saved::default(), |env| {
        apply(env, converted(&["../x", "ok"]))
    });
    assert_eq!(applied.report, Report::of(1, 0, 1));
    assert_eq!(registry.names(), vec!["ok"]);
}

#[test]
fn an_empty_conversion_is_all_zero() {
    let registry = MemoryRegistry::default();
    let applied = with_env(&registry, &Saved::default(), |env| {
        apply(env, converted(&[]))
    });
    assert_eq!(applied, Applied::default());
}

#[test]
fn read_source_rejects_everything_odd() {
    let dir = scratch("src");
    let f = dir.join("holograms.yml");
    assert!(
        read_source(&f, "holograms.yml")
            .unwrap_err()
            .contains("does not exist")
    );
    std::fs::create_dir_all(dir.join("holograms.yml")).unwrap();
    assert!(
        read_source(&f, "holograms.yml")
            .unwrap_err()
            .contains("not a file")
    );
    std::fs::remove_dir_all(&f).unwrap();

    std::fs::write(&f, [0xff, 0xfe, 0x00, 0xd8]).unwrap();
    assert!(
        read_source(&f, "holograms.yml")
            .unwrap_err()
            .contains("UTF-8")
    );

    std::fs::write(&f, "a: 1\n").unwrap();
    assert!(
        read_source(&f, "other.yml")
            .unwrap_err()
            .contains("must be named")
    );
    assert!(read_source(&f, "HOLOGRAMS.YML").is_err());
    assert_eq!(read_source(&f, "holograms.yml").unwrap(), "a: 1\n");

    let big = dir.join("big.yml");
    let file = std::fs::File::create(&big).unwrap();
    file.set_len(MAX_FILE_BYTES + 1).unwrap();
    assert!(
        read_source(&big, "big.yml")
            .unwrap_err()
            .contains("too large")
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn run_reports_unknown_plugins_and_missing_arguments() {
    let registry = MemoryRegistry::default();
    let saved = Saved::default();
    let out = with_env(&registry, &saved, |env| run(env, &SPECS[0], &[]));
    assert_eq!(out.len(), 1);
    for p in ["", "x", "CMI\0", "../CMI", "cmi/"] {
        let out = with_env(&registry, &saved, |env| run(env, &SPECS[0], &[p]));
        assert!(
            out.iter().any(|l| l.contains("Unknown plugin")),
            "{p:?} {out:?}"
        );
    }
    assert!(registry.is_empty());
}

#[test]
fn a_directory_or_missing_path_never_converts_anything() {
    let dir = scratch("paths");
    let registry = MemoryRegistry::default();
    let saved = Saved::default();
    for arg in [
        dir.display().to_string(),
        dir.join("database.yml").display().to_string(),
        dir.join("..").join("database.yml").display().to_string(),
        "\u{0}".to_owned(),
        String::new(),
    ] {
        let words: Vec<&str> = if arg.is_empty() {
            vec!["hd"]
        } else {
            vec!["hd", &arg]
        };
        let out = with_env(&registry, &saved, |env| run(env, &SPECS[0], &words));
        assert!(
            out.iter().any(|l| l.contains("0 successful")),
            "{arg:?} {out:?}"
        );
    }
    assert!(registry.is_empty());
    assert!(saved.0.lock().unwrap().is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_garbage_file_reports_an_invalid_file() {
    let dir = scratch("garbage");
    let f = dir.join("database.yml");
    std::fs::write(&f, "a: [unterminated\n  - :").unwrap();
    let registry = MemoryRegistry::default();
    let out = with_env(&registry, &Saved::default(), |env| {
        run(
            env,
            &SPECS[0],
            &["HolographicDisplays", &f.display().to_string()],
        )
    });
    assert!(out.iter().any(|l| l.contains("Invalid file")), "{out:?}");
    assert!(out.iter().any(|l| l.contains("0 successful")));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn default_path_prefers_the_main_file_and_falls_back() {
    let dir = scratch("default");
    let c = crate::convert::converter_for("CMI").unwrap();
    assert_eq!(default_path(c, &dir), dir.join("CMI/Saves/holograms.yml"));
    std::fs::create_dir_all(dir.join("CMI")).unwrap();
    std::fs::write(dir.join("CMI/holograms.yml"), "a: 1").unwrap();
    assert_eq!(default_path(c, &dir), dir.join("CMI/holograms.yml"));
    std::fs::create_dir_all(dir.join("CMI/Saves")).unwrap();
    std::fs::write(dir.join("CMI/Saves/holograms.yml"), "a: 1").unwrap();
    assert_eq!(default_path(c, &dir), dir.join("CMI/Saves/holograms.yml"));
    std::fs::remove_dir_all(&dir).unwrap();
}
