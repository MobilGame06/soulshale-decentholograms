//! `/dh features ...` and `/dh profiler ...` (work package WP10). The spec tables are owned
//! here; the dispatcher calls [`run`] and [`run_profiler`] with the words after the group word.

use super::Env;
use super::spec::{ArgKind, CommandSpec, Group, arg};
use crate::features::profiler::{self, Profiler};
use crate::features::{self, Feature, FeatureSet};

const FEATURE: crate::commands::spec::ArgSpec = arg(
    "feature",
    ArgKind::Choice(&["damage_display", "healing_display"]),
    false,
);

/// The features group.
pub static SPECS: &[CommandSpec] = &[
    CommandSpec {
        group: Group::Features,
        name: "list",
        aliases: &[],
        args: &[],
        node: "list",
        player_only: false,
        summary: "Lists the features.",
    },
    CommandSpec {
        group: Group::Features,
        name: "info",
        aliases: &[],
        args: &[FEATURE],
        node: "info",
        player_only: false,
        summary: "Shows a feature.",
    },
    CommandSpec {
        group: Group::Features,
        name: "enable",
        aliases: &["on"],
        args: &[FEATURE],
        node: "enable",
        player_only: false,
        summary: "Enables a feature.",
    },
    CommandSpec {
        group: Group::Features,
        name: "disable",
        aliases: &["off"],
        args: &[FEATURE],
        node: "disable",
        player_only: false,
        summary: "Disables a feature.",
    },
    CommandSpec {
        group: Group::Features,
        name: "reload",
        aliases: &[],
        args: &[FEATURE],
        node: "reload",
        player_only: false,
        summary: "Reloads a feature's settings.",
    },
    CommandSpec {
        group: Group::Features,
        name: "help",
        aliases: &["?"],
        args: &[],
        node: "help",
        player_only: false,
        summary: "Lists the feature commands.",
    },
];

/// The profiler group (`/dh profiler`).
pub static PROFILER_SPECS: &[CommandSpec] = &[
    CommandSpec {
        group: Group::Profiler,
        name: "help",
        aliases: &["?"],
        args: &[],
        node: "help",
        player_only: false,
        summary: "Lists the profiler commands.",
    },
    CommandSpec {
        group: Group::Profiler,
        name: "start",
        aliases: &[],
        args: &[],
        node: "start",
        player_only: false,
        summary: "Starts the profiler.",
    },
    CommandSpec {
        group: Group::Profiler,
        name: "stop",
        aliases: &[],
        args: &[],
        node: "stop",
        player_only: false,
        summary: "Stops the profiler.",
    },
    CommandSpec {
        group: Group::Profiler,
        name: "reset",
        aliases: &[],
        args: &[arg("timer", ArgKind::Word, true)],
        node: "reset",
        player_only: false,
        summary: "Resets all profiler data or one timer.",
    },
    CommandSpec {
        group: Group::Profiler,
        name: "stats",
        aliases: &[],
        args: &[arg("timer", ArgKind::Word, true)],
        node: "stats",
        player_only: false,
        summary: "Shows the statistics of all timers or one timer.",
    },
];

/// A phrase from `lang.yml` when the server has one for `key`, else `default`; `{prefix}` and
/// `%1$s` style arguments are filled in. The keys of the original that `lang.rs` does not have
/// yet (`feature.reloaded`, `profiler.*`, `convert.*`) work this way, so a server can still
/// translate them in `lang.yml`.
pub(crate) fn msg(env: &Env<'_>, key: &str, default: &str, args: &[&str]) -> String {
    let raw = env.lang.raw(key).unwrap_or(default);
    crate::lang::fill(&raw.replace("{prefix}", env.lang.prefix()), args)
}

fn usage(env: &Env<'_>, spec: &CommandSpec) -> Vec<String> {
    vec![env.lang.format("command.usage", &[&spec.usage()])]
}

fn status(on: bool) -> &'static str {
    if on { "&aON" } else { "&cOFF" }
}

/// Runs one features sub command (`spec` is already permission checked).
#[must_use]
pub fn run(env: &Env<'_>, spec: &CommandSpec, args: &[&str]) -> Vec<String> {
    run_with(env, spec, args, features::global())
}

/// [`run`] against an explicit feature set.
#[must_use]
pub fn run_with(env: &Env<'_>, spec: &CommandSpec, args: &[&str], set: &FeatureSet) -> Vec<String> {
    match spec.name {
        "list" => {
            let mut out = vec![
                " &3&lFEATURES LIST".to_owned(),
                " List of all features.".to_owned(),
                String::new(),
            ];
            for f in set.all() {
                out.push(format!(" &8- &b{} &8- {}", f.name(), status(f.enabled())));
            }
            out
        }
        "help" => help(env, Group::Features, "FEATURES"),
        _ => {
            let Some(word) = args.first() else {
                return usage(env, spec);
            };
            let Some(feature) = set.get(word) else {
                return vec![env.lang.format("feature.does_not_exist", &[word])];
            };
            run_one(env, spec, feature)
        }
    }
}

fn run_one(env: &Env<'_>, spec: &CommandSpec, f: &dyn Feature) -> Vec<String> {
    let name = f.name();
    match spec.name {
        "info" => vec![
            " &3&lFEATURE INFO".to_owned(),
            String::new(),
            format!(" &8- &7Name: &b{name}"),
            format!(" &8- &7Description: &b{}", f.description()),
            format!(" &8- &7Status: &b{}", status(f.enabled())),
        ],
        "enable" => {
            if f.set_enabled(true) {
                vec![env.lang.format("feature.already_enabled", &[name])]
            } else {
                vec![env.lang.format("feature.enabled", &[name])]
            }
        }
        "disable" => {
            if f.set_enabled(false) {
                vec![env.lang.format("feature.disabled", &[name])]
            } else {
                vec![env.lang.format("feature.already_disabled", &[name])]
            }
        }
        "reload" => {
            f.reload(&features::read_config_file(env.config));
            vec![msg(
                env,
                "feature.reloaded",
                "{prefix}Feature &b\"%1$s\"&7 has been reloaded!",
                &[name],
            )]
        }
        _ => usage(env, spec),
    }
}

fn help(env: &Env<'_>, group: Group, title: &str) -> Vec<String> {
    let mut out = vec![format!(" &3&lDECENT HOLOGRAMS HELP ({title})")];
    let table = if group == Group::Profiler {
        PROFILER_SPECS
    } else {
        SPECS
    };
    out.extend(table.iter().filter(|s| env.allowed(s)).map(|s| {
        env.lang
            .format("command.help_line", &[&s.usage(), s.summary])
    }));
    out
}

/// Runs one profiler sub command (`spec` is already permission checked).
#[must_use]
pub fn run_profiler(env: &Env<'_>, spec: &CommandSpec, args: &[&str]) -> Vec<String> {
    run_profiler_with(env, spec, args, profiler::global())
}

/// [`run_profiler`] against an explicit profiler.
#[must_use]
pub fn run_profiler_with(
    env: &Env<'_>,
    spec: &CommandSpec,
    args: &[&str],
    p: &Profiler,
) -> Vec<String> {
    match spec.name {
        "help" => help(env, Group::Profiler, "PROFILER"),
        "start" => {
            if p.is_enabled() {
                vec![msg(
                    env,
                    "profiler.already_running",
                    "{prefix}&cProfiler is already running!",
                    &[],
                )]
            } else {
                p.start();
                vec![env.lang.format("profiler.started", &[])]
            }
        }
        "stop" => {
            if p.is_enabled() {
                p.stop();
                vec![env.lang.format("profiler.stopped", &[])]
            } else {
                vec![msg(
                    env,
                    "profiler.not_running",
                    "{prefix}&cProfiler is not running!",
                    &[],
                )]
            }
        }
        "reset" => match args.first() {
            None => {
                p.reset();
                vec![env.lang.format("profiler.reset", &[])]
            }
            Some(id) => match p.timer(id) {
                None => vec![not_found(env, id)],
                Some(t) => {
                    t.reset();
                    vec![msg(
                        env,
                        "profiler.timer_reset",
                        "{prefix}Timer &b'%1$s'&7 has been reset!",
                        &[id],
                    )]
                }
            },
        },
        "stats" => {
            let body = match args.first() {
                None => p.stats_lines(),
                Some(id) => match p.timer(id) {
                    None => return vec![not_found(env, id)],
                    Some(t) => t.detail_lines(),
                },
            };
            let mut out = vec![msg(
                env,
                "profiler.stats_header",
                "{prefix}Profiler stats:",
                &[],
            )];
            out.extend(body.into_iter().map(|l| format!("&f{l}")));
            out
        }
        _ => usage(env, spec),
    }
}

fn not_found(env: &Env<'_>, id: &str) -> String {
    msg(
        env,
        "profiler.timer_not_found",
        "{prefix}Timer with id &b'%1$s'&7 not found!",
        &[id],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::Sender;
    use crate::config::Config;
    use crate::contracts::{IdleEngine, MemoryRegistry, NoPersist, NoPlayers};
    use crate::lang::Lang;
    use crate::model::PlayerId;

    fn with_env<R>(has: &dyn Fn(&str) -> bool, f: impl FnOnce(&Env<'_>) -> R) -> R {
        let (lang, config, registry) = (
            Lang::default(),
            Config::default(),
            MemoryRegistry::default(),
        );
        let env = Env {
            lang: &lang,
            config: &config,
            plugin_name: "DecentHolograms",
            version: "0.1.0",
            has_node: has,
            sender: Sender::Player(PlayerId(1)),
            registry: &registry,
            persist: &NoPersist,
            engine: &IdleEngine,
            players: &NoPlayers,
            host: &crate::commands::NoHost,
            displays: &crate::model::display::hub::DisplayHub::new(),
            editor: &crate::editor::NoEditor,
        };
        f(&env)
    }

    fn feat(env: &Env<'_>, set: &FeatureSet, line: &str) -> Vec<String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let spec = super::super::find(Group::Features, words[0]).expect("spec");
        run_with(env, spec, &words[1..], set)
    }

    fn prof(env: &Env<'_>, p: &Profiler, line: &str) -> Vec<String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let spec = super::super::find(Group::Profiler, words[0]).expect("spec");
        run_profiler_with(env, spec, &words[1..], p)
    }

    #[test]
    fn list_and_info() {
        with_env(&|_| true, |env| {
            let set = FeatureSet::new(&Config::default());
            let out = feat(env, &set, "list");
            assert!(
                out.iter()
                    .any(|l| l.contains("damage_display") && l.contains("OFF"))
            );
            assert!(out.iter().any(|l| l.contains("healing_display")));
            set.damage.set_enabled(true);
            assert!(
                feat(env, &set, "list")
                    .iter()
                    .any(|l| l.contains("damage_display") && l.contains("ON"))
            );
            let info = feat(env, &set, "info HEALING_display");
            assert!(
                info.iter()
                    .any(|l| l.contains("Name") && l.contains("healing_display"))
            );
            assert!(
                info.iter()
                    .any(|l| l.contains("temporary hologram displaying heals"))
            );
            assert!(info.iter().any(|l| l.contains("OFF")));
            assert!(feat(env, &set, "info nope")[0].contains("does not exist"));
            assert!(feat(env, &set, "info")[0].contains("/dh features info <feature>"));
        });
    }

    #[test]
    fn enable_disable_toggle_the_runtime_state() {
        with_env(&|_| true, |env| {
            let set = FeatureSet::new(&Config::default());
            assert!(feat(env, &set, "enable damage_display")[0].contains("Enabled feature"));
            assert!(set.damage.enabled());
            assert!(feat(env, &set, "on damage_display")[0].contains("already enabled"));
            assert!(feat(env, &set, "disable damage_display")[0].contains("Disabled feature"));
            assert!(!set.damage.enabled());
            assert!(feat(env, &set, "off damage_display")[0].contains("already disabled"));
            assert!(feat(env, &set, "enable bogus")[0].contains("does not exist"));
            assert!(feat(env, &set, "enable")[0].contains("Usage"));
            assert!(!set.healing.enabled());
        });
    }

    #[test]
    fn reload_without_a_data_folder_uses_the_loaded_config() {
        with_env(&|_| true, |env| {
            let set = FeatureSet::new(&Config::default());
            set.damage.set_enabled(true);
            let out = feat(env, &set, "reload damage_display");
            assert!(out[0].contains("reloaded"), "{out:?}");
            assert!(out[0].contains("damage_display"));
            if features::data_dir().is_none() {
                assert!(!set.damage.enabled());
            }
            assert!(feat(env, &set, "reload bogus")[0].contains("does not exist"));
        });
    }

    #[test]
    fn a_lang_override_wins_for_the_extra_phrases() {
        let (lang, _) = Lang::from_yaml("feature.reloaded: '{prefix}Custom reloaded text: %1$s'\n");
        let config = Config::default();
        let registry = MemoryRegistry::default();
        let allow = |_: &str| true;
        let env = Env {
            lang: &lang,
            config: &config,
            plugin_name: "x",
            version: "0",
            has_node: &allow,
            sender: Sender::Console,
            registry: &registry,
            persist: &NoPersist,
            engine: &IdleEngine,
            players: &NoPlayers,
            host: &crate::commands::NoHost,
            displays: &crate::model::display::hub::DisplayHub::new(),
            editor: &crate::editor::NoEditor,
        };
        let set = FeatureSet::new(&config);
        let out = feat(&env, &set, "reload healing_display");
        assert!(
            out[0].contains("Custom reloaded text: healing_display"),
            "{out:?}"
        );
    }

    #[test]
    fn help_lists_only_allowed_commands() {
        with_env(&|n| n == "dh.command.features.list", |env| {
            let set = FeatureSet::new(&Config::default());
            let out = feat(env, &set, "help");
            assert_eq!(out.len(), 2);
            assert!(out[1].contains("/dh features list"));
        });
        with_env(&|n| n == "dh.admin", |env| {
            let set = FeatureSet::new(&Config::default());
            assert_eq!(feat(env, &set, "?").len(), 1 + SPECS.len());
        });
    }

    #[test]
    fn profiler_start_stop_reset_stats() {
        with_env(&|_| true, |env| {
            let p = Profiler::default();
            assert!(prof(env, &p, "stop")[0].contains("not running"));
            assert!(prof(env, &p, "start")[0].contains("started"));
            assert!(p.is_enabled());
            assert!(prof(env, &p, "start")[0].contains("already running"));
            drop(p.start_timer(profiler::metrics::RENDER_DIFF));
            p.increment("cache.hit");
            let stats = prof(env, &p, "stats");
            assert!(stats[0].contains("Profiler stats"));
            assert!(stats.iter().any(|l| l.contains("render.diff:")));
            assert!(stats.iter().all(|l| !l.contains('\n')));
            let one = prof(env, &p, "stats cache.hit");
            assert!(one.iter().any(|l| l.contains("Count: 1")));
            assert!(prof(env, &p, "stats nope")[0].contains("not found"));
            assert!(prof(env, &p, "reset nope")[0].contains("not found"));
            assert!(prof(env, &p, "reset cache.hit")[0].contains("has been reset"));
            assert_eq!(p.timer("cache.hit").map(|t| t.count()), Some(0));
            assert!(prof(env, &p, "reset")[0].contains("Profiler reset"));
            assert_eq!(
                p.timer(profiler::metrics::RENDER_DIFF).map(|t| t.count()),
                Some(0)
            );
            assert!(prof(env, &p, "stop")[0].contains("stopped"));
            assert!(!p.is_enabled());
        });
    }

    #[test]
    fn profiler_help() {
        with_env(&|_| true, |env| {
            let p = Profiler::default();
            let out = prof(env, &p, "help");
            assert_eq!(out.len(), 1 + PROFILER_SPECS.len());
            assert!(out.iter().any(|l| l.contains("/dh profiler reset [timer]")));
        });
    }

    #[test]
    fn tables_are_consistent() {
        for s in SPECS.iter().chain(PROFILER_SPECS) {
            assert!(
                s.full_node().starts_with("dh.command."),
                "{}",
                s.full_node()
            );
            assert!(!s.player_only);
        }
        assert_eq!(SPECS.len(), 6);
        assert_eq!(PROFILER_SPECS.len(), 5);
    }
}
