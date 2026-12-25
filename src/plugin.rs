//! The plugin's pure state: configuration, phrases and the loaded holograms. Built from a data
//! folder without any SDK call, so it is unit tested; `lib.rs` wraps it for the host.

use std::fs;
use std::path::Path;

use crate::config::{Config, DEFAULT_CONFIG_YAML};
use crate::lang::Lang;
use crate::model::Hologram;
use crate::store::StoreError;
use crate::store::repo::{self, Deferred, WorldProbe};

/// Name shown in messages.
/// The plugin id (`plugin.toml`): what `/web disconnect` and Soul2Web call this plugin.
pub const PLUGIN_ID: &str = "soulshale-decentholograms";

/// The name in messages.
pub const DISPLAY_NAME: &str = "DecentHolograms";
/// The plugin version (from `Cargo.toml`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// State shared by all handlers (immutable after load; reload builds a new one).
#[derive(Debug)]
pub struct Core {
    /// `config.yml`.
    pub config: Config,
    /// `lang.yml`.
    pub lang: Lang,
    /// Holograms that loaded from `holograms/`.
    pub holograms: Vec<Hologram>,
    /// Files waiting for their world, by world name.
    pub deferred: std::collections::BTreeMap<String, Vec<Deferred>>,
    /// Everything worth logging that went wrong while loading.
    pub warnings: Vec<String>,
}

impl Core {
    /// The built-in defaults, with no data folder (nothing is read or written).
    #[must_use]
    pub fn in_memory() -> Core {
        Core {
            config: Config::default(),
            lang: Lang::default(),
            holograms: Vec::new(),
            deferred: std::collections::BTreeMap::new(),
            warnings: vec!["no data folder: nothing is read or saved".to_owned()],
        }
    }

    /// Loads (and on the first start writes) `config.yml` and `lang.yml`, creates the sub
    /// folders and scans `holograms/`.
    #[must_use]
    pub fn load(dir: &Path, worlds: &dyn WorldProbe) -> Core {
        let mut warnings = Vec::new();
        let config_text =
            read_or_write(&dir.join("config.yml"), DEFAULT_CONFIG_YAML, &mut warnings);
        let (config, w) = Config::from_yaml(&config_text);
        warnings.extend(w);
        let lang_text = read_or_write(&dir.join("lang.yml"), &Lang::default_yaml(), &mut warnings);
        let (lang, w) = Lang::from_yaml(&lang_text);
        warnings.extend(w);
        for sub in [
            repo::HOLOGRAMS_DIR,
            repo::DISPLAYS_DIR,
            repo::ANIMATIONS_DIR,
        ] {
            if let Err(e) = fs::create_dir_all(dir.join(sub)) {
                warnings.push(format!("could not create {sub}/: {e}"));
            }
        }
        let scan = repo::scan(dir, &config.defaults, worlds);
        warnings.extend(scan.warnings);
        Core {
            config,
            lang,
            holograms: scan.holograms,
            deferred: scan.deferred,
            warnings,
        }
    }

    /// Reads `config.yml` and `lang.yml` again (for `/dh reload`) without scanning the holograms;
    /// the result has no holograms. A missing file is written with its defaults.
    #[must_use]
    pub fn load_settings(dir: &Path) -> Core {
        let mut warnings = Vec::new();
        let config_text =
            read_or_write(&dir.join("config.yml"), DEFAULT_CONFIG_YAML, &mut warnings);
        let (config, w) = Config::from_yaml(&config_text);
        warnings.extend(w);
        let lang_text = read_or_write(&dir.join("lang.yml"), &Lang::default_yaml(), &mut warnings);
        let (lang, w) = Lang::from_yaml(&lang_text);
        warnings.extend(w);
        Core {
            config,
            lang,
            holograms: Vec::new(),
            deferred: std::collections::BTreeMap::new(),
            warnings,
        }
    }

    /// The line logged when the plugin is ready.
    #[must_use]
    pub fn startup_line(&self, permissions: usize) -> String {
        let deferred: usize = self.deferred.values().map(Vec::len).sum();
        format!(
            "{DISPLAY_NAME} {VERSION} loaded: {} holograms ({deferred} waiting for their world), {permissions} permissions",
            self.holograms.len()
        )
    }
}

fn read_or_write(path: &Path, default: &str, warnings: &mut Vec<String>) -> String {
    match crate::store::repo::read_text(path) {
        Ok(t) => t,
        Err(StoreError::Io(_, e)) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Err(e) = crate::store::repo::write_atomic(path, default) {
                warnings.push(format!(
                    "could not write the default {}: {e}",
                    path.display()
                ));
            }
            default.to_owned()
        }
        Err(e) => {
            warnings.push(format!(
                "could not read {}: {e}; using the defaults",
                path.display()
            ));
            default.to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::repo::AllWorlds;

    fn scratch(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("dh-core-{}-{tag}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn first_start_writes_the_defaults_and_second_start_reads_them() {
        let dir = scratch("first");
        let core = Core::load(&dir, &AllWorlds);
        assert!(core.warnings.is_empty(), "{:?}", core.warnings);
        assert!(dir.join("config.yml").exists() && dir.join("lang.yml").exists());
        assert!(dir.join("holograms").is_dir() && dir.join("animations").is_dir());
        assert_eq!(core.config, Config::default());
        let again = Core::load(&dir, &AllWorlds);
        assert_eq!(again.config, core.config);
        assert_eq!(again.lang, core.lang);
    }

    #[test]
    fn existing_files_are_not_overwritten() {
        let dir = scratch("keep");
        fs::write(dir.join("config.yml"), "click-cooldown: 7\n").unwrap();
        let core = Core::load(&dir, &AllWorlds);
        assert_eq!(core.config.click_cooldown, 7);
        assert_eq!(
            fs::read_to_string(dir.join("config.yml")).unwrap(),
            "click-cooldown: 7\n"
        );
    }

    #[test]
    fn holograms_are_loaded_and_counted() {
        let dir = scratch("holo");
        fs::create_dir_all(dir.join("holograms")).unwrap();
        fs::write(
            dir.join("holograms/a.yml"),
            "location: w:1:2:3\npages:\n- lines:\n  - content: hi\n",
        )
        .unwrap();
        fs::write(dir.join("holograms/b.yml"), "location: far:1:2:3\n").unwrap();
        let core = Core::load(&dir, &|w: &str| w == "w");
        assert_eq!(core.holograms.len(), 1);
        assert!(core.startup_line(100).contains("1 holograms (1 waiting"));
    }

    #[test]
    fn settings_reload_reads_the_files_and_skips_the_holograms() {
        let dir = scratch("settings");
        fs::write(dir.join("config.yml"), "click-cooldown: 9\n").unwrap();
        fs::create_dir_all(dir.join("holograms")).unwrap();
        fs::write(dir.join("holograms/a.yml"), "location: w:1:2:3\n").unwrap();
        let core = Core::load_settings(&dir);
        assert_eq!(core.config.click_cooldown, 9);
        assert!(core.holograms.is_empty() && core.deferred.is_empty());
        assert!(dir.join("lang.yml").exists());
    }

    #[test]
    fn in_memory_core_has_defaults() {
        let c = Core::in_memory();
        assert_eq!(c.config, Config::default());
        assert!(c.startup_line(0).contains(VERSION));
    }
}
