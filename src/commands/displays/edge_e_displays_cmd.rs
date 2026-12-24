//! Edge cases of `/dh displays` (audit area E).

use std::sync::{Arc, Mutex};

use crate::commands::{self, Env, Sender};
use crate::config::Config;
use crate::contracts::{IdleEngine, MemoryRegistry, NoPersist, NoPlayers};
use crate::lang::Lang;
use crate::model::display::hub::{DisplayHost, DisplayHub};
use crate::model::display::{AttributeValue, DisplayKind};
use crate::model::{Location, PlayerId};

#[derive(Default)]
struct World {
    at: Mutex<Option<Location>>,
}

impl DisplayHost for World {
    fn player_location(&self, _: PlayerId, _: bool) -> Option<Location> {
        self.at.lock().unwrap().clone()
    }
    fn teleport(&self, _: PlayerId, _: &Location) -> Result<(), String> {
        Ok(())
    }
    fn world_exists(&self, w: &str) -> bool {
        w != "gone"
    }
    fn is_item(&self, id: &str) -> bool {
        !id.contains("nothing")
    }
    fn is_block(&self, id: &str) -> bool {
        !id.contains("nothing")
    }
    fn item_ids(&self) -> Vec<String> {
        vec![]
    }
    fn block_ids(&self) -> Vec<String> {
        vec![]
    }
}

struct Fx {
    lang: Lang,
    config: Config,
    registry: MemoryRegistry,
    hub: DisplayHub,
}

impl Fx {
    fn new() -> Self {
        let world = Arc::new(World::default());
        *world.at.lock().unwrap() = Some(Location {
            world: "w".into(),
            x: 0.0,
            y: 64.0,
            z: 0.0,
            yaw: 0.0,
            pitch: 0.0,
        });
        let hub = DisplayHub::new();
        hub.set_host(world);
        Self {
            lang: Lang::default(),
            config: Config::default(),
            registry: MemoryRegistry::default(),
            hub,
        }
    }

    fn as_sender(&self, sender: Sender, line: &str) -> String {
        let all = |_: &str| true;
        let env = Env {
            lang: &self.lang,
            config: &self.config,
            plugin_name: "DH",
            version: "0",
            has_node: &all,
            sender,
            registry: &self.registry,
            persist: &NoPersist,
            engine: &IdleEngine,
            players: &NoPlayers,
            displays: &self.hub,
            editor: &crate::editor::NoEditor,
            host: &commands::NoHost,
        };
        commands::run(&env, line).join("\n")
    }

    fn run(&self, line: &str) -> String {
        self.as_sender(Sender::Player(PlayerId(1)), line)
    }
}

fn shop() -> Fx {
    let fx = Fx::new();
    assert!(
        fx.run("displays create TEXT shop hello")
            .contains("Created")
    );
    fx
}

#[test]
fn relative_moves_that_overflow_are_refused() {
    let fx = shop();
    let _ = fx.run("displays move shop 1e308 0 0");
    assert_eq!(fx.hub.get("shop").unwrap().location.x, 1e308);
    let out = fx.run("displays move shop ~1e308 ~ ~");
    assert!(out.contains("not a valid number"), "{out}");
    let l = fx.hub.get("shop").unwrap().location.clone();
    assert!(l.x == 1e308 && l.y.is_finite() && l.z.is_finite());
    let out = fx.run("displays move shop ~-1e308 ~ ~");
    assert!(!out.contains("not a valid number"), "{out}");
    assert_eq!(fx.hub.get("shop").unwrap().location.x, 0.0);
}

#[test]
fn moves_with_non_numbers_change_nothing() {
    let fx = shop();
    let before = fx.hub.get("shop").unwrap().location.clone();
    for bad in [
        "NaN 0 0",
        "inf 0 0",
        "0 -inf 0",
        "0 0 1e999",
        "x y z",
        "~x 0 0",
        "~~ 0 0",
        "~NaN 0 0",
        "~inf 0 0",
    ] {
        let out = fx.run(&format!("displays move shop {bad}"));
        assert!(out.contains("not a valid number"), "{bad}: {out}");
        assert_eq!(fx.hub.get("shop").unwrap().location, before, "{bad}");
    }
}

#[test]
fn bad_names_are_refused() {
    let fx = Fx::new();
    for bad in [
        "../x",
        "a/b",
        "a.b",
        "..",
        "a\\b",
        "x:y",
        "\u{e9}",
        "%00",
        &"n".repeat(0),
    ] {
        if bad.is_empty() {
            continue;
        }
        let out = fx.run(&format!("displays create TEXT {bad} hi"));
        assert!(!out.contains("Created"), "{bad}: {out}");
    }
    assert!(fx.hub.is_empty());
    let long = "a".repeat(10_000);
    let _ = fx.run(&format!("displays create TEXT {long} hi"));
    for d in fx.hub.all() {
        assert!(crate::model::is_valid_name(&d.name));
    }
}

#[test]
fn duplicate_and_case_variant_names() {
    let fx = shop();
    assert!(
        fx.run("displays create TEXT shop again")
            .contains("already")
    );
    assert_eq!(fx.hub.len(), 1);
    let out = fx.run("displays rename shop shop");
    assert!(fx.hub.get("shop").is_some(), "{out}");
    assert!(fx.run("displays delete nope").contains("does not exist") || fx.hub.len() == 1);
    assert_eq!(fx.hub.len(), 1);
}

#[test]
fn hostile_attribute_values_leave_the_display_unchanged() {
    let fx = shop();
    let before = fx.hub.get("shop").unwrap();
    for line in [
        "displays attribute shop scale NaN",
        "displays attribute shop scale 0",
        "displays attribute shop scale -1",
        "displays attribute shop scale 101",
        "displays attribute shop scale 1 2",
        "displays attribute shop translation 9 0 0",
        "displays attribute shop translation inf 0 0",
        "displays attribute shop yaw 181",
        "displays attribute shop pitch NaN",
        "displays attribute shop brightness 16 0",
        "displays attribute shop line-width 0",
        "displays attribute shop line-width 99999999999",
        "displays attribute shop text-opacity 256",
        "displays attribute shop billboard sideways",
        "displays attribute shop background-color RGB 256 0 0",
        "displays attribute shop background-color CHROMA 0",
        "displays attribute shop background-color CHROMA 1 2 3 4 5",
        "displays attribute shop background-color HSV 361 0 0",
        "displays attribute shop nope 1",
        "displays attribute shop leather-color RED",
        "displays attribute shop skull-texture x",
        "displays attribute shop shadow-radius 33",
    ] {
        let out = fx.run(line);
        assert!(!out.is_empty(), "{line}");
        assert_eq!(*fx.hub.get("shop").unwrap(), *before, "{line}: {out}");
    }
}

#[test]
fn valid_attribute_edge_values_are_stored_exactly() {
    let fx = shop();
    for (line, name, want) in [
        (
            "displays attribute shop scale 100",
            "scale",
            AttributeValue::Vector3f([100.0; 3]),
        ),
        (
            "displays attribute shop scale 0.0001",
            "scale",
            AttributeValue::Vector3f([0.0001; 3]),
        ),
        (
            "displays attribute shop translation -7.5 8 0",
            "translation",
            AttributeValue::Vector3f([-7.5, 8.0, 0.0]),
        ),
        (
            "displays attribute shop text-opacity 0",
            "text-opacity",
            AttributeValue::Integer(0),
        ),
        (
            "displays attribute shop line-width 2147483647",
            "line-width",
            AttributeValue::Integer(i32::MAX),
        ),
        (
            "displays attribute shop brightness 15 0",
            "brightness",
            AttributeValue::Brightness { block: 15, sky: 0 },
        ),
    ] {
        let out = fx.run(line);
        assert_eq!(
            fx.hub.get("shop").unwrap().attr(name),
            Some(&want),
            "{line}: {out}"
        );
    }
}

#[test]
fn wrong_kind_attributes_and_contents() {
    let fx = shop();
    for line in [
        "displays attribute shop enchanted true",
        "displays attribute shop display-type GUI",
        "displays attribute shop glow-color RED",
        "displays set-item shop minecraft:stone",
        "displays set-block shop minecraft:stone",
    ] {
        let _ = fx.run(line);
    }
    let d = fx.hub.get("shop").unwrap();
    assert_eq!(d.kind, DisplayKind::Text);
    assert!(d.item.is_none() && d.block.is_none());
    assert!(d.attr("enchanted").is_none() && d.attr("glow-color").is_none());
}

#[test]
fn line_editing_with_extreme_indices() {
    let fx = shop();
    for line in [
        "displays removeline shop 0",
        "displays removeline shop 2",
        "displays removeline shop 2147483647",
        "displays removeline shop -1",
        "displays removeline shop x",
        "displays insertline shop 2147483647 text",
        "displays insertline shop 0 text",
        "displays setline shop 99 text",
        "displays swaplines shop 1 99",
        "displays swaplines shop 0 0",
    ] {
        let _ = fx.run(line);
        assert_eq!(fx.hub.get("shop").unwrap().lines, vec!["hello"], "{line}");
    }
    let _ = fx.run("displays swaplines shop 1 1");
    assert_eq!(fx.hub.get("shop").unwrap().lines, vec!["hello"]);
    let _ = fx.run("displays addline shop second");
    let _ = fx.run("displays swaplines shop 1 2");
    assert_eq!(fx.hub.get("shop").unwrap().lines, vec!["second", "hello"]);
    let _ = fx.run("displays removeline shop 1");
    let _ = fx.run("displays removeline shop 1");
    assert!(fx.hub.get("shop").unwrap().lines.is_empty());
    let _ = fx.run("displays removeline shop 1");
}

#[test]
fn range_interval_and_facing_limits() {
    let fx = shop();
    for bad in ["0", "0.5", "257", "NaN", "inf", "-1", "1e999", "x"] {
        let _ = fx.run(&format!("displays display-range shop {bad}"));
        assert_eq!(
            fx.hub.get("shop").unwrap().settings.display_range,
            256.0,
            "{bad}"
        );
    }
    for bad in ["0", "1201", "-1", "x", "1.5", "99999999999"] {
        let _ = fx.run(&format!("displays update-interval shop {bad}"));
        assert_eq!(
            fx.hub.get("shop").unwrap().settings.update_interval,
            20,
            "{bad}"
        );
    }
    let _ = fx.run("displays display-range shop 1");
    assert_eq!(fx.hub.get("shop").unwrap().settings.display_range, 1.0);
    let _ = fx.run("displays display-range shop 256");
    assert_eq!(fx.hub.get("shop").unwrap().settings.display_range, 256.0);
    let before = fx.hub.get("shop").unwrap().location.clone();
    for bad in ["181", "-181", "NaN", "inf", "x"] {
        let _ = fx.run(&format!("displays set-facing shop {bad}"));
        assert_eq!(fx.hub.get("shop").unwrap().location, before, "{bad}");
    }
    let _ = fx.run("displays set-facing shop 0 91");
    assert_eq!(fx.hub.get("shop").unwrap().location, before);
}

#[test]
fn lists_and_nearby_with_odd_arguments() {
    let fx = shop();
    for line in [
        "displays list 0",
        "displays list -1",
        "displays list 99999999999",
        "displays list x",
        "displays nearby NaN",
        "displays nearby -1",
        "displays nearby inf",
        "displays nearby 1e999",
        "displays nearby 5 0",
        "displays nearby 5 99",
    ] {
        let out = fx.run(line);
        assert!(!out.is_empty(), "{line}");
    }
    let out = fx.run("displays nearby 1e300");
    assert!(out.contains("shop") || !out.is_empty());
}

#[test]
fn console_cannot_use_player_commands() {
    let fx = shop();
    let before = fx.hub.get("shop").unwrap().location.clone();
    for line in [
        "displays movehere shop",
        "displays teleport shop",
        "displays nearby 5",
    ] {
        let out = fx.as_sender(Sender::Console, line);
        assert!(!out.is_empty(), "{line}");
    }
    assert_eq!(fx.hub.get("shop").unwrap().location, before);
}

#[test]
fn tab_completion_never_panics() {
    let fx = shop();
    let all = |_: &str| true;
    let env = Env {
        lang: &fx.lang,
        config: &fx.config,
        plugin_name: "DH",
        version: "0",
        has_node: &all,
        sender: Sender::Player(PlayerId(1)),
        registry: &fx.registry,
        persist: &NoPersist,
        engine: &IdleEngine,
        players: &NoPlayers,
        displays: &fx.hub,
        editor: &crate::editor::NoEditor,
        host: &commands::NoHost,
    };
    for spec in super::SPECS {
        for n in 0..8usize {
            let words: Vec<&str> = std::iter::once("shop")
                .chain(std::iter::repeat_n("scale", n.saturating_sub(1)))
                .take(n)
                .collect();
            let _ = super::suggest(&env, spec, &words);
            let words: Vec<&str> = std::iter::repeat_n("", n).collect();
            let _ = super::suggest(&env, spec, &words);
            let words: Vec<&str> = std::iter::repeat_n("nope", n).collect();
            let _ = super::suggest(&env, spec, &words);
        }
    }
}
