//! `/dh convert <plugin> [file]` (work package WP10).
//!
//! Reads the other plugin's data file (the default place under the server's `plugins` folder, or
//! the path given), converts it with the matching [`Converter`](crate::convert::Converter), adds
//! the holograms to the registry, saves them and prints the counters.

use std::path::{Path, PathBuf};
use std::time::Instant;

use super::Env;
use super::features::msg;
use super::spec::{ArgKind, CommandSpec, Group, arg};
use crate::contracts::EditError;
use crate::convert::{self, Converter, Report};
use crate::features;

/// The convert command.
pub static SPECS: &[CommandSpec] = &[CommandSpec {
    group: Group::General,
    name: "convert",
    aliases: &[],
    args: &[
        arg(
            "plugin",
            ArgKind::Choice(&[
                "CMI",
                "FutureHolograms",
                "GHolo",
                "Holograms",
                "HolographicDisplays",
            ]),
            false,
        ),
        arg("file", ArgKind::Text, true),
    ],
    node: "convert",
    player_only: false,
    summary: "Converts holograms of another plugin.",
}];

/// The biggest source file the command reads (a hologram file is a few kilobytes; this stops a
/// wrong path from loading something huge).
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// How the converted holograms ended up.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// The final counters.
    pub report: Report,
    /// Notes (converter notes and registry problems).
    pub notes: Vec<String>,
}

/// Reads a source file: it must exist, be a regular file with the expected name and not be huge.
///
/// # Errors
/// A message for the sender.
pub fn read_source(path: &Path, expected_name: &str) -> Result<String, String> {
    let meta = std::fs::metadata(path).map_err(|_| "the file does not exist".to_owned())?;
    if !meta.is_file() {
        return Err("the path is not a file".to_owned());
    }
    if path.file_name().and_then(|n| n.to_str()) != Some(expected_name) {
        return Err(format!("the file must be named '{expected_name}'"));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err("the file is too large".to_owned());
    }
    std::fs::read(path)
        .map_err(|e| format!("the file cannot be read: {e}"))
        .and_then(|bytes| {
            String::from_utf8(bytes).map_err(|_| "the file is not valid UTF-8 text".to_owned())
        })
}

/// The file to read when the sender gave no path: the converter's default place under the
/// `plugins` folder, or its fallback place when only that exists.
#[must_use]
pub fn default_path(c: &dyn Converter, plugins: &Path) -> PathBuf {
    let main = plugins.join(c.default_file());
    match c.fallback_file() {
        Some(fallback) if !main.is_file() && plugins.join(fallback).is_file() => {
            plugins.join(fallback)
        }
        _ => main,
    }
}

/// Registers, saves and shows the converted holograms; holograms whose name exists are skipped.
pub fn apply(env: &Env<'_>, converted: convert::Converted) -> Applied {
    let mut report = converted.report;
    let mut notes = converted.notes;
    // The converter already limited its own notes; the registry problems found here get the same
    // limit so that a big file of names that exist cannot flood the sender's chat.
    let mut room = convert::MAX_NOTES;
    let mut dropped = 0usize;
    let mut note = |notes: &mut Vec<String>, text: String| {
        if room > 0 {
            room -= 1;
            notes.push(text);
        } else {
            dropped += 1;
        }
    };
    // File systems that ignore case would let `Shop.yml` overwrite `shop.yml`, so a name that
    // differs only by case counts as taken.
    let mut taken: std::collections::HashSet<String> = env
        .registry
        .names()
        .iter()
        .map(|n| n.to_ascii_lowercase())
        .collect();
    for h in converted.holograms {
        let name = h.name.clone();
        let inserted = if taken.contains(&name.to_ascii_lowercase()) {
            Err(EditError::AlreadyExists(name.clone()))
        } else {
            env.registry.insert(h)
        };
        match inserted {
            Ok(stored) => {
                taken.insert(name.to_ascii_lowercase());
                if let Err(e) = env.persist.save(&stored) {
                    note(&mut notes, format!("Could not save '{name}': {e}"));
                }
                env.engine.refresh(&name);
            }
            Err(EditError::AlreadyExists(_)) => {
                report.successful = report.successful.saturating_sub(1);
                report.skipped += 1;
                note(
                    &mut notes,
                    format!("A hologram with name '{name}' already exists, skipping..."),
                );
            }
            Err(e) => {
                report.successful = report.successful.saturating_sub(1);
                report.failed += 1;
                note(&mut notes, format!("Cannot convert '{name}': {e}"));
            }
        }
    }
    report.total = report.successful + report.skipped + report.failed;
    if dropped > 0 {
        notes.push(format!("... and {dropped} more notes"));
    }
    Applied { report, notes }
}

fn result_lines(env: &Env<'_>, report: &Report, ms: u128) -> Vec<String> {
    let (ms, total) = (ms.to_string(), report.total.to_string());
    let (ok, skipped, failed) = (
        report.successful.to_string(),
        report.skipped.to_string(),
        report.failed.to_string(),
    );
    vec![
        msg(
            env,
            "convert.result",
            "{prefix}Converted %1$s hologram(s) in %2$s ms!",
            &[&total, &ms],
        ),
        msg(
            env,
            "convert.successful",
            "{prefix}- &a%1$s successful",
            &[&ok],
        ),
        msg(
            env,
            "convert.skipped",
            "{prefix}- &e%1$s skipped",
            &[&skipped],
        ),
        msg(env, "convert.failed", "{prefix}- &c%1$s failed", &[&failed]),
    ]
}

/// Runs the command (`spec` is already permission checked).
#[must_use]
pub fn run(env: &Env<'_>, spec: &CommandSpec, args: &[&str]) -> Vec<String> {
    let Some(plugin) = args.first() else {
        return vec![env.lang.format("command.usage", &[&spec.usage()])];
    };
    let Some(converter) = convert::converter_for(plugin) else {
        return vec![msg(
            env,
            "convert.unknown_plugin",
            "{prefix}&cCannot convert Holograms! Unknown plugin '%1$s' provided",
            &[plugin],
        )];
    };
    let started = Instant::now();
    let name = converter.plugin();
    let mut out = vec![msg(
        env,
        "convert.start",
        "{prefix}Converting holograms from %1$s...",
        &[name],
    )];
    if converter.limited() {
        out.push(msg(
            env,
            "convert.limited",
            "{prefix}&6NOTE: %1$s support is limited!",
            &[name],
        ));
    }
    let path = if args.len() > 1 {
        PathBuf::from(args[1..].join(" "))
    } else {
        match features::plugins_dir() {
            Some(plugins) => default_path(converter, plugins),
            None => {
                out.push(invalid_file(
                    env,
                    converter,
                    "the plugins folder is not known",
                ));
                out.extend(result_lines(
                    env,
                    &Report::default(),
                    started.elapsed().as_millis(),
                ));
                return out;
            }
        }
    };
    let text = match read_source(&path, converter.file_name()) {
        Ok(t) => t,
        Err(why) => {
            out.push(invalid_file(env, converter, &why));
            out.extend(result_lines(
                env,
                &Report::default(),
                started.elapsed().as_millis(),
            ));
            return out;
        }
    };
    let converted = match converter.convert(&text, &env.config.defaults) {
        Ok(c) => c,
        Err(e) => {
            out.push(invalid_file(env, converter, &e.to_string()));
            out.extend(result_lines(
                env,
                &Report::default(),
                started.elapsed().as_millis(),
            ));
            return out;
        }
    };
    let applied = apply(env, converted);
    out.extend(
        applied
            .notes
            .iter()
            .map(|n| format!("{}&e{n}", env.lang.prefix())),
    );
    out.extend(result_lines(
        env,
        &applied.report,
        started.elapsed().as_millis(),
    ));
    out
}

fn invalid_file(env: &Env<'_>, c: &dyn Converter, why: &str) -> String {
    msg(
        env,
        "convert.invalid_file",
        "{prefix}&cInvalid file! Need '%1$s': %2$s",
        &[c.file_name(), why],
    )
}

#[cfg(test)]
mod edge_e_convert_cmd;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Sender;
    use crate::config::Config;
    use crate::contracts::{
        HologramEdit, HologramView, IdleEngine, MemoryRegistry, NoPlayers, Persist,
    };
    use crate::lang::Lang;
    use crate::model::{Hologram, Location, PlayerId};
    use crate::store::StoreError;
    use std::sync::Mutex;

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

    struct FailingPersist;

    impl Persist for FailingPersist {
        fn save(&self, _: &Hologram) -> Result<(), StoreError> {
            Err(StoreError::Invalid("disk full".into()))
        }
        fn delete(&self, _: &str) -> Result<bool, StoreError> {
            Ok(false)
        }
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dh-conv-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn exec<R>(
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

    fn command(registry: &MemoryRegistry, persist: &dyn Persist, line: &str) -> Vec<String> {
        exec(registry, persist, |env| {
            let words: Vec<&str> = line.split_whitespace().collect();
            run(env, &SPECS[0], &words)
        })
    }

    const HD_FILE: &str = "\
shop:
  location: world, 1, 64, 2
  lines: ['Welcome', 'ICON: DIAMOND']
spawn:
  location: world, 0, 70, 0
  lines: ['Hello']
bad:
  lines: ['x']
";

    #[test]
    fn full_run_with_a_file_path() {
        let dir = scratch("full");
        let file = dir.join("database.yml");
        std::fs::write(&file, HD_FILE).unwrap();
        let registry = MemoryRegistry::default();
        let saved = Saved::default();
        let out = command(
            &registry,
            &saved,
            &format!("HolographicDisplays {}", file.display()),
        );
        assert!(
            out[0].contains("Converting holograms from HolographicDisplays"),
            "{out:?}"
        );
        assert!(out.iter().any(|l| l.contains("Cannot convert 'bad'")));
        assert!(out.iter().any(|l| l.contains("Converted 3 hologram(s)")));
        assert!(out.iter().any(|l| l.contains("2 successful")));
        assert!(out.iter().any(|l| l.contains("0 skipped")));
        assert!(out.iter().any(|l| l.contains("1 failed")));
        assert!(!out.iter().any(|l| l.contains("support is limited")));
        assert_eq!(registry.names(), vec!["shop", "spawn"]);
        assert_eq!(*saved.0.lock().unwrap(), vec!["shop", "spawn"]);
        assert_eq!(
            registry.get("shop").unwrap().pages[0].lines[1].content,
            "#ICON: DIAMOND"
        );

        // The second run skips what exists.
        let out = command(&registry, &saved, &format!("hd {}", file.display()));
        assert!(out.iter().any(|l| l.contains("already exists, skipping")));
        assert!(out.iter().any(|l| l.contains("0 successful")));
        assert!(out.iter().any(|l| l.contains("2 skipped")));
        assert_eq!(saved.0.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_path_with_spaces_is_joined() {
        let dir = scratch("spaces dir");
        let file = dir.join("database.yml");
        std::fs::write(&file, HD_FILE).unwrap();
        let registry = MemoryRegistry::default();
        let out = command(
            &registry,
            &Saved::default(),
            &format!("HolographicDisplays {}", file.display()),
        );
        assert!(out.iter().any(|l| l.contains("2 successful")), "{out:?}");
    }

    #[test]
    fn limited_converters_say_so() {
        let dir = scratch("limited");
        let file = dir.join("holograms.yml");
        std::fs::write(
            &file,
            "holograms:\n  a:\n    location: w;1;2;3\n    lines: [x]\n",
        )
        .unwrap();
        let registry = MemoryRegistry::default();
        let out = command(
            &registry,
            &Saved::default(),
            &format!("Holograms {}", file.display()),
        );
        assert!(
            out.iter()
                .any(|l| l.contains("NOTE: Holograms support is limited"))
        );
        assert!(registry.get("a").is_some());
    }

    #[test]
    fn errors() {
        let registry = MemoryRegistry::default();
        let saved = Saved::default();
        assert!(command(&registry, &saved, "")[0].contains("Usage"));
        assert!(command(&registry, &saved, "nope")[0].contains("Unknown plugin 'nope'"));
        let dir = scratch("errors");
        let wrong = dir.join("other.yml");
        std::fs::write(&wrong, "a: 1").unwrap();
        for line in [
            format!("cmi {}", dir.join("missing.yml").display()),
            format!("cmi {}", wrong.display()),
            format!("cmi {}", dir.display()),
        ] {
            let out = command(&registry, &saved, &line);
            assert!(
                out.iter()
                    .any(|l| l.contains("Invalid file! Need 'holograms.yml'")),
                "{out:?}"
            );
            assert!(out.iter().any(|l| l.contains("Converted 0 hologram(s)")));
        }
        let broken = dir.join("database.yml");
        std::fs::write(&broken, "a: [").unwrap();
        let out = command(&registry, &saved, &format!("hd {}", broken.display()));
        assert!(out.iter().any(|l| l.contains("not valid YAML")), "{out:?}");
        let binary = dir.join("h.data");
        std::fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
        let out = command(&registry, &saved, &format!("gholo {}", binary.display()));
        assert!(out.iter().any(|l| l.contains("UTF-8")), "{out:?}");
        assert!(registry.is_empty());
    }

    #[test]
    fn without_a_known_plugins_folder() {
        if features::plugins_dir().is_none() {
            let out = command(&MemoryRegistry::default(), &Saved::default(), "cmi");
            assert!(
                out.iter()
                    .any(|l| l.contains("plugins folder is not known"))
            );
        }
    }

    #[test]
    fn save_errors_are_reported_but_do_not_stop() {
        let dir = scratch("save");
        let file = dir.join("database.yml");
        std::fs::write(&file, HD_FILE).unwrap();
        let registry = MemoryRegistry::default();
        let out = command(
            &registry,
            &FailingPersist,
            &format!("hd {}", file.display()),
        );
        assert!(
            out.iter()
                .any(|l| l.contains("Could not save 'shop': disk full")),
            "{out:?}"
        );
        assert_eq!(registry.len(), 2);
    }

    #[test]
    fn apply_counts_existing_and_invalid_names() {
        let registry = MemoryRegistry::default();
        registry
            .insert(Hologram::new(
                "old",
                Location::new("w", 0.0, 0.0, 0.0),
                &Config::default().defaults,
            ))
            .unwrap();
        let d = Config::default().defaults;
        let mk = |n: &str| Hologram::new(n, Location::new("w", 0.0, 0.0, 0.0), &d);
        let converted = convert::Converted {
            holograms: vec![mk("old"), mk("new"), mk("bad name")],
            report: Report::of(3, 1, 0),
            notes: vec!["n".into()],
        };
        let applied = exec(&registry, &Saved::default(), |env| apply(env, converted));
        assert_eq!(applied.report, Report::of(1, 2, 1));
        assert_eq!(applied.notes.len(), 3);
        assert_eq!(registry.names(), vec!["new", "old"]);
    }

    #[test]
    fn default_path_prefers_the_main_file_then_the_fallback() {
        let dir = scratch("default");
        let cmi = convert::converter_for("CMI").unwrap();
        assert_eq!(default_path(cmi, &dir), dir.join("CMI/Saves/holograms.yml"));
        std::fs::create_dir_all(dir.join("CMI")).unwrap();
        std::fs::write(dir.join("CMI/holograms.yml"), "a: 1").unwrap();
        assert_eq!(default_path(cmi, &dir), dir.join("CMI/holograms.yml"));
        std::fs::create_dir_all(dir.join("CMI/Saves")).unwrap();
        std::fs::write(dir.join("CMI/Saves/holograms.yml"), "a: 1").unwrap();
        assert_eq!(default_path(cmi, &dir), dir.join("CMI/Saves/holograms.yml"));
        let gh = convert::converter_for("GHolo").unwrap();
        assert_eq!(default_path(gh, &dir), dir.join("GHolo/data/h.data"));
    }

    #[test]
    fn read_source_rules() {
        let dir = scratch("read");
        let ok = dir.join("holograms.yml");
        std::fs::write(&ok, "a: 1").unwrap();
        assert_eq!(read_source(&ok, "holograms.yml").unwrap(), "a: 1");
        assert!(read_source(&ok, "database.yml").is_err());
        assert!(read_source(&dir, "holograms.yml").is_err());
        assert!(read_source(&dir.join("nope.yml"), "nope.yml").is_err());
    }

    #[test]
    fn table_matches_the_plugin_list() {
        assert_eq!(SPECS[0].usage(), "/dh convert <plugin> [file]");
        if let ArgKind::Choice(c) = SPECS[0].args[0].kind {
            assert_eq!(c, convert::PLUGINS);
        } else {
            panic!("plugin is a choice");
        }
    }
}
