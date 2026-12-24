//! `config.yml`: typed settings, defaults and clamps (FEATURES section 3).
//!
//! The file is read leniently: a missing key keeps its default, a value of the wrong type is
//! reported as a warning and keeps the default, a number out of range is clamped (and reported).

use serde_yaml_ng::Value;

/// The `config.yml` written on the first start (comments included).
pub const DEFAULT_CONFIG_YAML: &str = "\
# soulshale-decentholograms: config.yml (the keys of DecentHolograms)
defaults:
  text: 'Blank Line'
  display-range: 48       # 1..48
  update-range: 48        # 1..48
  update-interval: 20     # ticks, 1..1200
  lru-cache-size: 500     # 5..10000
  height:
    text: 0.3             # 0..2.5
    icon: 0.6
    head: 0.75
    smallhead: 0.6
  down-origin: false
update-checker: false      # opt in: asks GitHub for the latest release once at start
click-cooldown: 1         # ticks, 1..300
allow-placeholders-inside-animations: false
update-visibility-on-teleport: false
holograms-eye-level-positioning: true
displays-eye-level-positioning: false
player-skin-connection-timeout: 5   # seconds, 1..60
layout:                   # calibration of the rendering (this plugin only)
  text-line-height-factor: 1.0   # 0.1..5, multiplies the height of text lines (pitch)
  text-y-offset: 0.0             # -5..5 blocks, shifts text entities up or down
  teleport-duration: 0           # ticks 0..59, smooth movement of moved entities (0 jumps)
click:
  hitbox-width: 1.2              # 0.1..64 blocks, width of the click box
  hitbox-min-height: 0.3         # 0..64 blocks, minimum height of the click box
damage-display:
  enabled: false
  players: true
  mobs: true
  zero-damage: false
  duration: 40
  appearance: '&c{damage}'
  critical-appearance: '&4&lCrit!&4 {damage}'
  height: 0
healing-display:
  enabled: false
  players: true
  mobs: true
  duration: 40
  appearance: '&a+ {heal}'
  height: 0
editor:                   # the web editor, see docs/CONFIG.md
  enabled: true
  bind: '0.0.0.0'         # address of the listener
  port: 8765              # 1..65535
  public-url: ''          # e.g. https://holo.example.org (empty: http://<bind or localhost>:<port>)
  session-minutes: 30     # idle time until a session ends, 1..1440
  max-sessions: 8         # 1..64
  allow-delete: true      # the editor may delete holograms
  assets: true            # download the Minecraft client assets from Mojang for the preview
  client-jar: ''          # path of a client jar you placed by hand (used instead of downloading)
  assets-cache: 'cache'   # folder for the downloaded jar and skins (relative: inside the plugin folder)
custom-replacements:
  '[x]': '\u{2588}'
  '[X]': '\u{2588}'
  '[/]': '\u{258c}'
  '[,]': '\u{2591}'
  '[,,]': '\u{2592}'
  '[,,,]': '\u{2593}'
  '[p]': '\u{2022}'
  '[P]': '\u{2022}'
  '[|]': '\u{23b9}'
";

/// Defaults for new holograms (`defaults.*`).
#[derive(Debug, Clone, PartialEq)]
pub struct Defaults {
    /// Text of a new line without content.
    pub text: String,
    /// Display range, 1..=48.
    pub display_range: u32,
    /// Update range, 1..=48.
    pub update_range: u32,
    /// Update interval in ticks, 1..=1200.
    pub update_interval: u32,
    /// Size of the colour cache, 5..=10000.
    pub lru_cache_size: u32,
    /// Height of a text line.
    pub height_text: f64,
    /// Height of an icon line.
    pub height_icon: f64,
    /// Height of a head line.
    pub height_head: f64,
    /// Height of a small head line.
    pub height_smallhead: f64,
    /// Whether new holograms anchor at the bottom.
    pub down_origin: bool,
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            text: "Blank Line".to_owned(),
            display_range: 48,
            update_range: 48,
            update_interval: 20,
            lru_cache_size: 500,
            height_text: 0.3,
            height_icon: 0.6,
            height_head: 0.75,
            height_smallhead: 0.6,
            down_origin: false,
        }
    }
}

/// `damage-display` and `healing-display` (the healing section has no critical text).
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayFeature {
    /// Feature switch.
    pub enabled: bool,
    /// Show for players.
    pub players: bool,
    /// Show for mobs.
    pub mobs: bool,
    /// Show zero or negative damage (damage only).
    pub zero_damage: bool,
    /// Lifetime in ticks.
    pub duration: u32,
    /// Text with `{damage}` or `{heal}`.
    pub appearance: String,
    /// Critical hit text (damage only).
    pub critical_appearance: String,
    /// Extra Y offset.
    pub height: f64,
}

/// The `editor:` section: the web editor opened with `/dh editor`.
#[derive(Debug, Clone, PartialEq)]
pub struct EditorConfig {
    /// Whether `/dh editor` works at all.
    pub enabled: bool,
    /// Address the listener binds to.
    pub bind: String,
    /// TCP port, 1..=65535.
    pub port: u16,
    /// Base URL in the link (empty: built from `bind` and `port`), without a trailing slash.
    pub public_url: String,
    /// Idle minutes until a session ends, 1..=1440.
    pub session_minutes: u32,
    /// Most sessions at once, 1..=64.
    pub max_sessions: u32,
    /// Whether the editor may delete holograms.
    pub allow_delete: bool,
    /// Whether the editor downloads and serves the Minecraft client assets for its preview.
    pub assets: bool,
    /// Path of a client jar placed by hand (empty: download it).
    pub client_jar: String,
    /// Cache folder of the downloaded jar and skins (relative: inside the plugin folder).
    pub assets_cache: String,
}

impl Default for EditorConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            bind: "0.0.0.0".to_owned(),
            port: 8765,
            public_url: String::new(),
            session_minutes: 30,
            max_sessions: 8,
            allow_delete: true,
            assets: true,
            client_jar: String::new(),
            assets_cache: "cache".to_owned(),
        }
    }
}

/// The whole `config.yml`.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// `editor.*`.
    pub editor: EditorConfig,
    /// `defaults.*`.
    pub defaults: Defaults,
    /// `update-checker`.
    pub update_checker: bool,
    /// `click-cooldown` in ticks, 1..=300.
    pub click_cooldown: u32,
    /// `allow-placeholders-inside-animations`.
    pub allow_placeholders_inside_animations: bool,
    /// `update-visibility-on-teleport`.
    pub update_visibility_on_teleport: bool,
    /// `holograms-eye-level-positioning`.
    pub holograms_eye_level: bool,
    /// `displays-eye-level-positioning`.
    pub displays_eye_level: bool,
    /// `player-skin-connection-timeout` in seconds, 1..=60.
    pub skin_timeout_secs: u32,
    /// `damage-display`.
    pub damage_display: DisplayFeature,
    /// `healing-display`.
    pub healing_display: DisplayFeature,
    /// `custom-replacements`, in file order.
    pub replacements: Vec<(String, String)>,
    /// `layout.text-line-height-factor`, 0.1..=5.
    pub layout_line_height_factor: f64,
    /// `layout.text-y-offset`, -5..=5 blocks.
    pub layout_y_offset: f64,
    /// `layout.teleport-duration`, 0..=59 ticks.
    pub layout_teleport_duration: u32,
    /// `click.hitbox-width`, 0.1..=64 blocks.
    pub hitbox_width: f64,
    /// `click.hitbox-min-height`, 0..=64 blocks.
    pub hitbox_min_height: f64,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            editor: EditorConfig::default(),
            defaults: Defaults::default(),
            update_checker: false,
            click_cooldown: 1,
            allow_placeholders_inside_animations: false,
            update_visibility_on_teleport: false,
            holograms_eye_level: true,
            displays_eye_level: false,
            skin_timeout_secs: 5,
            damage_display: DisplayFeature {
                enabled: false,
                players: true,
                mobs: true,
                zero_damage: false,
                duration: 40,
                appearance: "&c{damage}".to_owned(),
                critical_appearance: "&4&lCrit!&4 {damage}".to_owned(),
                height: 0.0,
            },
            healing_display: DisplayFeature {
                enabled: false,
                players: true,
                mobs: true,
                zero_damage: false,
                duration: 40,
                appearance: "&a+ {heal}".to_owned(),
                critical_appearance: String::new(),
                height: 0.0,
            },
            replacements: default_replacements(),
            layout_line_height_factor: 1.0,
            layout_y_offset: 0.0,
            layout_teleport_duration: 0,
            hitbox_width: 1.2,
            hitbox_min_height: 0.3,
        }
    }
}

fn default_replacements() -> Vec<(String, String)> {
    [
        ("[x]", "\u{2588}"),
        ("[X]", "\u{2588}"),
        ("[/]", "\u{258c}"),
        ("[,]", "\u{2591}"),
        ("[,,]", "\u{2592}"),
        ("[,,,]", "\u{2593}"),
        ("[p]", "\u{2022}"),
        ("[P]", "\u{2022}"),
        ("[|]", "\u{23b9}"),
    ]
    .into_iter()
    .map(|(a, b)| (a.to_owned(), b.to_owned()))
    .collect()
}

/// Walks a path of keys.
fn at<'a>(root: &'a Value, path: &[&str]) -> Option<&'a Value> {
    path.iter().try_fold(root, |v, k| v.get(*k))
}

struct Reader<'a> {
    root: &'a Value,
    warnings: Vec<String>,
}

impl Reader<'_> {
    fn path(path: &[&str]) -> String {
        path.join(".")
    }

    fn uint(&mut self, path: &[&str], min: u32, max: u32, default: u32) -> u32 {
        let Some(v) = at(self.root, path) else {
            return default;
        };
        let n = v
            .as_i64()
            .or_else(|| v.as_f64().filter(|f| f.is_finite()).map(|f| f as i64));
        let Some(n) = n else {
            self.warnings.push(format!(
                "{}: expected a number, using {default}",
                Self::path(path)
            ));
            return default;
        };
        let clamped = n.clamp(i64::from(min), i64::from(max));
        if clamped != n {
            self.warnings.push(format!(
                "{}: {n} is outside {min}..{max}, using {clamped}",
                Self::path(path)
            ));
        }
        u32::try_from(clamped).unwrap_or(default)
    }

    fn float(&mut self, path: &[&str], min: f64, max: f64, default: f64) -> f64 {
        let Some(v) = at(self.root, path) else {
            return default;
        };
        let Some(n) = v.as_f64().filter(|f| f.is_finite()) else {
            self.warnings.push(format!(
                "{}: expected a number, using {default}",
                Self::path(path)
            ));
            return default;
        };
        let clamped = n.clamp(min, max);
        if (clamped - n).abs() > f64::EPSILON {
            self.warnings.push(format!(
                "{}: {n} is outside {min}..{max}, using {clamped}",
                Self::path(path)
            ));
        }
        clamped
    }

    fn boolean(&mut self, path: &[&str], default: bool) -> bool {
        match at(self.root, path) {
            None => default,
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                self.warnings.push(format!(
                    "{}: expected true or false, using {default}",
                    Self::path(path)
                ));
                default
            }
        }
    }

    fn string(&mut self, path: &[&str], default: &str) -> String {
        match at(self.root, path) {
            None => default.to_owned(),
            Some(Value::String(s)) => s.clone(),
            Some(Value::Number(n)) => n.to_string(),
            Some(_) => {
                self.warnings.push(format!(
                    "{}: expected text, using the default",
                    Self::path(path)
                ));
                default.to_owned()
            }
        }
    }

    fn editor(&mut self, d: &EditorConfig) -> EditorConfig {
        let p = |k: &'static str| ["editor", k];
        let mut bind = self.string(&p("bind"), &d.bind).trim().to_owned();
        if bind.parse::<std::net::IpAddr>().is_err() {
            self.warnings.push(format!(
                "editor.bind: `{bind}` is not an IP address, using {}",
                d.bind
            ));
            bind.clone_from(&d.bind);
        }
        let mut public_url = self.string(&p("public-url"), &d.public_url);
        public_url = public_url.trim().trim_end_matches('/').to_owned();
        if !public_url.is_empty()
            && !(public_url.starts_with("http://") || public_url.starts_with("https://"))
        {
            self.warnings.push(
                "editor.public-url: must start with http:// or https://, using the default"
                    .to_owned(),
            );
            public_url.clear();
        }
        let client_jar = self
            .string(&p("client-jar"), &d.client_jar)
            .trim()
            .to_owned();
        let mut assets_cache = self
            .string(&p("assets-cache"), &d.assets_cache)
            .trim()
            .to_owned();
        if assets_cache.is_empty()
            || assets_cache.contains('\0')
            || assets_cache.split(['/', '\\']).any(|part| part == "..")
        {
            self.warnings.push(
                "editor.assets-cache: must be a folder name without `..`, using the default"
                    .to_owned(),
            );
            assets_cache.clone_from(&d.assets_cache);
        }
        EditorConfig {
            enabled: self.boolean(&p("enabled"), d.enabled),
            bind,
            port: u16::try_from(self.uint(&p("port"), 1, 65_535, u32::from(d.port)))
                .unwrap_or(d.port),
            public_url,
            session_minutes: self.uint(&p("session-minutes"), 1, 1440, d.session_minutes),
            max_sessions: self.uint(&p("max-sessions"), 1, 64, d.max_sessions),
            allow_delete: self.boolean(&p("allow-delete"), d.allow_delete),
            assets: self.boolean(&p("assets"), d.assets),
            client_jar,
            assets_cache,
        }
    }

    fn feature(&mut self, section: &'static str, d: &DisplayFeature) -> DisplayFeature {
        let p = |k: &'static str| [section, k];
        DisplayFeature {
            enabled: self.boolean(&p("enabled"), d.enabled),
            players: self.boolean(&p("players"), d.players),
            mobs: self.boolean(&p("mobs"), d.mobs),
            zero_damage: self.boolean(&p("zero-damage"), d.zero_damage),
            duration: self.uint(&p("duration"), 1, 72_000, d.duration),
            appearance: self.string(&p("appearance"), &d.appearance),
            critical_appearance: self.string(&p("critical-appearance"), &d.critical_appearance),
            height: self.float(&p("height"), -64.0, 64.0, d.height),
        }
    }
}

impl Config {
    /// Reads a `config.yml` text. Returns the config and one warning per problem; a text that is
    /// not YAML at all gives the defaults and one warning.
    #[must_use]
    pub fn from_yaml(text: &str) -> (Config, Vec<String>) {
        let root: Value = match serde_yaml_ng::from_str(text) {
            Ok(v) => v,
            Err(e) => {
                return (
                    Config::default(),
                    vec![format!(
                        "config.yml is not valid YAML ({e}); using the defaults"
                    )],
                );
            }
        };
        if root.is_null() {
            return (Config::default(), Vec::new());
        }
        if !root.is_mapping() {
            return (
                Config::default(),
                vec!["config.yml is not a mapping; using the defaults".to_owned()],
            );
        }
        let base = Config::default();
        let d = &base.defaults;
        let mut r = Reader {
            root: &root,
            warnings: Vec::new(),
        };
        let defaults = Defaults {
            text: r.string(&["defaults", "text"], &d.text),
            display_range: r.uint(&["defaults", "display-range"], 1, 48, d.display_range),
            update_range: r.uint(&["defaults", "update-range"], 1, 48, d.update_range),
            update_interval: r.uint(&["defaults", "update-interval"], 1, 1200, d.update_interval),
            lru_cache_size: r.uint(&["defaults", "lru-cache-size"], 5, 10_000, d.lru_cache_size),
            height_text: r.float(&["defaults", "height", "text"], 0.0, 2.5, d.height_text),
            height_icon: r.float(&["defaults", "height", "icon"], 0.0, 2.5, d.height_icon),
            height_head: r.float(&["defaults", "height", "head"], 0.0, 2.5, d.height_head),
            height_smallhead: r.float(
                &["defaults", "height", "smallhead"],
                0.0,
                2.5,
                d.height_smallhead,
            ),
            down_origin: r.boolean(&["defaults", "down-origin"], d.down_origin),
        };
        let editor = r.editor(&base.editor);
        let damage_display = r.feature("damage-display", &base.damage_display);
        let healing_display = r.feature("healing-display", &base.healing_display);
        let replacements = match at(&root, &["custom-replacements"]) {
            None => base.replacements.clone(),
            Some(Value::Mapping(m)) => m
                .iter()
                .filter_map(|(k, v)| match (k.as_str(), v) {
                    (Some(k), Value::String(v)) if !k.is_empty() => Some((k.to_owned(), v.clone())),
                    _ => None,
                })
                .collect(),
            Some(_) => {
                r.warnings
                    .push("custom-replacements: expected a mapping, using the defaults".to_owned());
                base.replacements.clone()
            }
        };
        let config = Config {
            editor,
            defaults,
            update_checker: r.boolean(&["update-checker"], base.update_checker),
            click_cooldown: r.uint(&["click-cooldown"], 1, 300, base.click_cooldown),
            allow_placeholders_inside_animations: r.boolean(
                &["allow-placeholders-inside-animations"],
                base.allow_placeholders_inside_animations,
            ),
            update_visibility_on_teleport: r.boolean(
                &["update-visibility-on-teleport"],
                base.update_visibility_on_teleport,
            ),
            holograms_eye_level: r.boolean(&["holograms-eye-level-positioning"], true),
            displays_eye_level: r.boolean(&["displays-eye-level-positioning"], false),
            skin_timeout_secs: r.uint(
                &["player-skin-connection-timeout"],
                1,
                60,
                base.skin_timeout_secs,
            ),
            damage_display,
            healing_display,
            replacements,
            layout_line_height_factor: r.float(
                &["layout", "text-line-height-factor"],
                0.1,
                5.0,
                base.layout_line_height_factor,
            ),
            layout_y_offset: r.float(
                &["layout", "text-y-offset"],
                -5.0,
                5.0,
                base.layout_y_offset,
            ),
            layout_teleport_duration: r.uint(
                &["layout", "teleport-duration"],
                0,
                59,
                base.layout_teleport_duration,
            ),
            hitbox_width: r.float(&["click", "hitbox-width"], 0.1, 64.0, base.hitbox_width),
            hitbox_min_height: r.float(
                &["click", "hitbox-min-height"],
                0.0,
                64.0,
                base.hitbox_min_height,
            ),
        };
        (config, r.warnings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shipped_default_file_equals_the_defaults() {
        let (c, w) = Config::from_yaml(DEFAULT_CONFIG_YAML);
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(c, Config::default());
    }

    #[test]
    fn empty_and_broken_files_give_defaults() {
        assert_eq!(Config::from_yaml("").0, Config::default());
        let (c, w) = Config::from_yaml("a: [");
        assert_eq!(c, Config::default());
        assert_eq!(w.len(), 1);
        let (c, w) = Config::from_yaml("- 1\n- 2");
        assert_eq!(c, Config::default());
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn numbers_are_clamped() {
        let (c, w) = Config::from_yaml(
            "defaults:\n  display-range: 500\n  update-range: 0\n  update-interval: 99999\n  lru-cache-size: 1\n  height:\n    text: 9.0\n    icon: -1\nclick-cooldown: 0\nplayer-skin-connection-timeout: 100\n",
        );
        assert_eq!(c.defaults.display_range, 48);
        assert_eq!(c.defaults.update_range, 1);
        assert_eq!(c.defaults.update_interval, 1200);
        assert_eq!(c.defaults.lru_cache_size, 5);
        assert!((c.defaults.height_text - 2.5).abs() < 1e-9);
        assert!(c.defaults.height_icon.abs() < 1e-9);
        assert_eq!(c.click_cooldown, 1);
        assert_eq!(c.skin_timeout_secs, 60);
        assert_eq!(w.len(), 8, "{w:?}");
    }

    #[test]
    fn wrong_types_warn_and_keep_defaults() {
        let (c, w) = Config::from_yaml("update-checker: maybe\nclick-cooldown: soon\n");
        assert!(!c.update_checker);
        assert_eq!(c.click_cooldown, 1);
        assert_eq!(w.len(), 2);
    }

    #[test]
    fn replacements_keep_file_order_and_skip_non_strings() {
        let (c, _) = Config::from_yaml("custom-replacements:\n  b: '2'\n  a: '1'\n  n: 5\n");
        assert_eq!(
            c.replacements,
            vec![
                ("b".to_owned(), "2".to_owned()),
                ("a".to_owned(), "1".to_owned())
            ]
        );
    }

    #[test]
    fn layout_and_click_keys_are_read_and_clamped() {
        let (c, w) = Config::from_yaml(
            "layout:\n  text-line-height-factor: 0.9\n  text-y-offset: 50\n  teleport-duration: 3\nclick:\n  hitbox-width: 2\n",
        );
        assert!((c.layout_line_height_factor - 0.9).abs() < 1e-9);
        assert!((c.layout_y_offset - 5.0).abs() < 1e-9);
        assert_eq!(c.layout_teleport_duration, 3);
        assert!((c.hitbox_width - 2.0).abs() < 1e-9);
        assert!((c.hitbox_min_height - 0.3).abs() < 1e-9);
        assert_eq!(w.len(), 1, "{w:?}");
    }

    #[test]
    fn editor_section_is_read_and_clamped() {
        let (c, w) = Config::from_yaml(
            "editor:\n  enabled: false\n  bind: '127.0.0.1'\n  port: 70000\n  public-url: 'https://h.example.org/'\n  session-minutes: 0\n  max-sessions: 100\n  allow-delete: false\n",
        );
        assert!(!c.editor.enabled && !c.editor.allow_delete);
        assert_eq!(c.editor.bind, "127.0.0.1");
        assert_eq!(c.editor.port, 65_535);
        assert_eq!(c.editor.public_url, "https://h.example.org");
        assert_eq!((c.editor.session_minutes, c.editor.max_sessions), (1, 64));
        assert_eq!(w.len(), 3, "{w:?}");
    }

    #[test]
    fn editor_assets_keys_are_read_and_validated() {
        let (c, w) = Config::from_yaml(
            "editor:\n  assets: false\n  client-jar: ' mc/client.jar '\n  assets-cache: 'dh/cache'\n",
        );
        assert!(!c.editor.assets);
        assert_eq!(c.editor.client_jar, "mc/client.jar");
        assert_eq!(c.editor.assets_cache, "dh/cache");
        assert!(w.is_empty(), "{w:?}");
        let (c, w) = Config::from_yaml("editor:\n  assets-cache: '../x'\n");
        assert_eq!(c.editor.assets_cache, "cache");
        assert_eq!(w.len(), 1, "{w:?}");
        let (c, _) = Config::from_yaml("editor:\n  assets-cache: ''\n");
        assert_eq!(c.editor.assets_cache, "cache");
        let (c, _) = Config::from_yaml("");
        assert!(c.editor.assets && c.editor.client_jar.is_empty());
    }

    #[test]
    fn editor_bad_values_keep_the_defaults() {
        let (c, w) = Config::from_yaml("editor:\n  bind: 'not an ip'\n  public-url: 'ftp://x'\n");
        assert_eq!(c.editor, EditorConfig::default());
        assert_eq!(w.len(), 2, "{w:?}");
    }

    #[test]
    fn features_are_read() {
        let (c, _) = Config::from_yaml(
            "damage-display:\n  enabled: true\n  duration: 10\n  appearance: 'x {damage}'\n",
        );
        assert!(c.damage_display.enabled);
        assert_eq!(c.damage_display.duration, 10);
        assert_eq!(c.damage_display.appearance, "x {damage}");
        assert!(!c.healing_display.enabled);
    }
}
