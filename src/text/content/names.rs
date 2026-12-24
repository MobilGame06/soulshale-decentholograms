//! Material and entity names: Bukkit/legacy names to vanilla ids, and the lists for tab
//! completion.
//!
//! `items.txt` and `entities.txt` are the registries of Minecraft 26.4.1, one name per line
//! (generated from the SDK's key list). Lookup ignores case, a `minecraft:` prefix and the
//! characters space, `_` and `-` (like the original's name matching), so `PLAYER_HEAD`,
//! `player head` and `minecraft:player_head` are the same material.

use std::collections::HashMap;
use std::sync::OnceLock;

const ITEMS_TXT: &str = include_str!("items.txt");
const ENTITIES_TXT: &str = include_str!("entities.txt");

/// Lower-case, without `minecraft:`, without space, `_` and `-`.
#[must_use]
pub fn normalize(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    let body = lower.strip_prefix("minecraft:").unwrap_or(&lower);
    body.chars()
        .filter(|c| !matches!(c, ' ' | '_' | '-'))
        .collect()
}

/// All vanilla item names (without namespace), registry order.
#[must_use]
pub fn item_ids() -> Vec<&'static str> {
    ITEMS_TXT.lines().filter(|l| !l.is_empty()).collect()
}

/// All vanilla entity type names (without namespace), registry order.
#[must_use]
pub fn entity_ids() -> Vec<&'static str> {
    ENTITIES_TXT.lines().filter(|l| !l.is_empty()).collect()
}

fn item_map() -> &'static HashMap<String, &'static str> {
    static MAP: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut m = HashMap::new();
        for id in item_ids() {
            m.entry(normalize(id)).or_insert(id);
        }
        m
    })
}

fn entity_map() -> &'static HashMap<String, &'static str> {
    static MAP: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut m = HashMap::new();
        for id in entity_ids() {
            m.entry(normalize(id)).or_insert(id);
        }
        m
    })
}

/// Legacy and Bukkit item names that differ from the vanilla id (normalised form on the left).
const ITEM_ALIASES: &[(&str, &str)] = &[
    ("skullitem", "player_head"),
    ("skull", "player_head"),
    ("grass", "grass_block"),
    ("workbench", "crafting_table"),
    ("sulphur", "gunpowder"),
    ("watch", "clock"),
    ("inksack", "ink_sac"),
    ("sign", "oak_sign"),
    ("log", "oak_log"),
    ("leaves", "oak_leaves"),
    ("wood", "oak_planks"),
    ("woodstep", "oak_slab"),
    ("thinglass", "glass_pane"),
    ("ironfence", "iron_bars"),
    ("redstonetorchon", "redstone_torch"),
    ("bed", "red_bed"),
    ("bedblock", "red_bed"),
    ("pigzombiespawnegg", "zombified_piglin_spawn_egg"),
    ("mushroomcowspawnegg", "mooshroom_spawn_egg"),
    ("snow", "snow_block"),
    ("monsteregg", "infested_stone"),
    ("bookandquill", "writable_book"),
    ("cookedfish", "cooked_cod"),
    ("rawfish", "cod"),
    ("rawbeef", "beef"),
    ("rawchicken", "chicken"),
    ("grilledpork", "cooked_porkchop"),
    ("pork", "porkchop"),
    ("woodplate", "oak_pressure_plate"),
    ("firecharge", "fire_charge"),
    ("expbottle", "experience_bottle"),
    ("eyeofender", "ender_eye"),
    ("endereye", "ender_eye"),
    ("carrotitem", "carrot"),
    ("potatoitem", "potato"),
    ("reddye", "red_dye"),
];

const COLORS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// Legacy block names that carry the colour in the data value (`WOOL:14`).
const COLORED: &[(&str, &str)] = &[
    ("wool", "wool"),
    ("stainedglass", "stained_glass"),
    ("stainedglasspane", "stained_glass_pane"),
    ("stainedclay", "terracotta"),
    ("carpet", "carpet"),
];

/// The vanilla item id (`player_head`) of a material name, with the legacy data value
/// (`WOOL:14`) as the colour where one applies. `None` for an unknown name.
#[must_use]
pub fn item_id(name: &str, data: Option<&str>) -> Option<String> {
    let n = normalize(name);
    if n.is_empty() {
        return None;
    }
    if let Some(&(_, base)) = COLORED.iter().find(|(k, _)| *k == n) {
        let idx: usize = data.and_then(|d| d.trim().parse().ok()).unwrap_or(0);
        let color = COLORS[idx.min(15)];
        return Some(format!("{color}_{base}"));
    }
    if let Some(id) = item_map().get(&n) {
        return Some((*id).to_owned());
    }
    if let Some((_, id)) = ITEM_ALIASES.iter().find(|(k, _)| *k == n)
        && let Some(found) = item_map().get(&normalize(id))
    {
        return Some((*found).to_owned());
    }
    // Pre-1.13 tool names: WOOD_SWORD, GOLD_PICKAXE, IRON_SPADE.
    for (old, new) in [("wood", "wooden"), ("gold", "golden")] {
        if let Some(rest) = n.strip_prefix(old) {
            let rest = if rest == "spade" { "shovel" } else { rest };
            let candidate = normalize(&format!("{new}_{rest}"));
            if let Some(id) = item_map().get(&candidate) {
                return Some((*id).to_owned());
            }
        }
    }
    if let Some(rest) = n.strip_suffix("spade")
        && let Some(id) = item_map().get(&format!("{rest}shovel"))
    {
        return Some((*id).to_owned());
    }
    // A namespaced id of a data pack or another plugin is passed on as written.
    custom_namespaced(name)
}

/// `namespace:path` of another namespace than `minecraft`, in a valid resource-location shape.
fn custom_namespaced(name: &str) -> Option<String> {
    let t = name.trim().to_ascii_lowercase();
    let (ns, path) = t.split_once(':')?;
    let ok = |s: &str, extra: &[char]| {
        !s.is_empty()
            && s.chars().all(|c| {
                c.is_ascii_lowercase()
                    || c.is_ascii_digit()
                    || matches!(c, '_' | '-' | '.')
                    || extra.contains(&c)
            })
    };
    (ns != "minecraft" && ok(ns, &[]) && ok(path, &['/'])).then_some(t)
}

/// Legacy and Bukkit entity names that differ from the vanilla id (normalised form).
const ENTITY_ALIASES: &[(&str, &str)] = &[
    ("mushroomcow", "mooshroom"),
    ("snowman", "snow_golem"),
    ("pigzombie", "zombified_piglin"),
    ("endercrystal", "end_crystal"),
    ("thrownexpbottle", "experience_bottle"),
    ("endersignal", "eye_of_ender"),
    ("primedtnt", "tnt"),
    ("droppeditem", "item"),
    ("lightning", "lightning_bolt"),
    ("lightningstrike", "lightning_bolt"),
    ("leashhitch", "leash_knot"),
    ("fishinghook", "fishing_bobber"),
    ("firework", "firework_rocket"),
    ("minecartchest", "chest_minecart"),
    ("minecartcommand", "command_block_minecart"),
    ("minecartfurnace", "furnace_minecart"),
    ("minecarthopper", "hopper_minecart"),
    ("minecartmobspawner", "spawner_minecart"),
    ("minecarttnt", "tnt_minecart"),
    ("minecartrideable", "minecart"),
    ("largefireball", "fireball"),
    ("witherskeleton", "wither_skeleton"),
    ("villagergolem", "iron_golem"),
    ("complexpart", "ender_dragon"),
];

/// The vanilla entity type id of a name (Bukkit names, aliases, `minecraft:` ids); `None` when
/// unknown. Blacklisted types are still resolved (see [`super::is_blacklisted_entity`]).
#[must_use]
pub fn entity_id(name: &str) -> Option<String> {
    let n = normalize(name);
    if n.is_empty() {
        return None;
    }
    if let Some(id) = entity_map().get(&n) {
        return Some((*id).to_owned());
    }
    ENTITY_ALIASES
        .iter()
        .find(|(k, _)| *k == n)
        .and_then(|(_, id)| entity_map().get(&normalize(id)))
        .map(|id| (*id).to_owned())
}

/// Width and height of an entity type (blocks).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EntitySize {
    /// Hitbox width.
    pub width: f32,
    /// Hitbox height.
    pub height: f32,
}

/// Used for an entity type that neither the table nor the host knows.
pub const FALLBACK_SIZE: EntitySize = EntitySize {
    width: 0.6,
    height: 1.0,
};

/// Vanilla dimensions of the entity types a hologram can show (the host's values win when the
/// adapter installed them).
const SIZES: &[(&str, f32, f32)] = &[
    ("allay", 0.35, 0.6),
    ("armadillo", 0.7, 0.65),
    ("armor_stand", 0.5, 1.975),
    ("arrow", 0.5, 0.5),
    ("axolotl", 0.75, 0.42),
    ("bat", 0.5, 0.9),
    ("bee", 0.7, 0.6),
    ("blaze", 0.6, 1.8),
    ("bogged", 0.6, 1.99),
    ("breeze", 0.6, 1.77),
    ("breeze_wind_charge", 0.3125, 0.3125),
    ("camel", 1.7, 2.375),
    ("camel_husk", 1.7, 2.375),
    ("cat", 0.6, 0.7),
    ("cave_spider", 0.7, 0.5),
    ("chicken", 0.4, 0.7),
    ("cod", 0.5, 0.3),
    ("copper_golem", 0.49, 0.98),
    ("cow", 0.9, 1.4),
    ("creaking", 0.9, 2.7),
    ("creeper", 0.6, 1.7),
    ("dolphin", 0.9, 0.6),
    ("donkey", 1.396_484, 1.5),
    ("drowned", 0.6, 1.95),
    ("egg", 0.25, 0.25),
    ("elder_guardian", 1.997_5, 1.997_5),
    ("end_crystal", 2.0, 2.0),
    ("ender_dragon", 16.0, 8.0),
    ("ender_pearl", 0.25, 0.25),
    ("enderman", 0.6, 2.9),
    ("endermite", 0.4, 0.3),
    ("evoker", 0.6, 1.95),
    ("experience_bottle", 0.25, 0.25),
    ("eye_of_ender", 0.25, 0.25),
    ("fox", 0.6, 0.7),
    ("frog", 0.5, 0.5),
    ("ghast", 4.0, 4.0),
    ("giant", 3.6, 12.0),
    ("glow_squid", 0.8, 0.8),
    ("goat", 0.9, 1.3),
    ("guardian", 0.85, 0.85),
    ("happy_ghast", 4.0, 4.0),
    ("hoglin", 1.396_484, 1.4),
    ("horse", 1.396_484, 1.6),
    ("husk", 0.6, 1.95),
    ("illusioner", 0.6, 1.95),
    ("iron_golem", 1.4, 2.7),
    ("lingering_potion", 0.25, 0.25),
    ("llama", 0.9, 1.87),
    ("llama_spit", 0.25, 0.25),
    ("magma_cube", 0.52, 0.52),
    ("mooshroom", 0.9, 1.4),
    ("mule", 1.396_484, 1.6),
    ("nautilus", 0.875, 0.95),
    ("ocelot", 0.6, 0.7),
    ("ominous_item_spawner", 0.25, 0.25),
    ("panda", 1.3, 1.25),
    ("parched", 0.6, 1.99),
    ("parrot", 0.5, 0.9),
    ("phantom", 0.9, 0.5),
    ("pig", 0.9, 0.9),
    ("piglin", 0.6, 1.95),
    ("piglin_brute", 0.6, 1.95),
    ("pillager", 0.6, 1.95),
    ("polar_bear", 1.4, 1.4),
    ("pufferfish", 0.7, 0.7),
    ("rabbit", 0.4, 0.5),
    ("ravager", 1.95, 2.2),
    ("salmon", 0.7, 0.4),
    ("sheep", 0.9, 1.3),
    ("shulker", 1.0, 1.0),
    ("shulker_bullet", 0.3125, 0.3125),
    ("silverfish", 0.4, 0.3),
    ("skeleton", 0.6, 1.99),
    ("skeleton_horse", 1.396_484, 1.6),
    ("slime", 0.52, 0.52),
    ("sniffer", 1.9, 1.75),
    ("snow_golem", 0.7, 1.9),
    ("snowball", 0.25, 0.25),
    ("spectral_arrow", 0.5, 0.5),
    ("spider", 1.4, 0.9),
    ("splash_potion", 0.25, 0.25),
    ("squid", 0.8, 0.8),
    ("stray", 0.6, 1.99),
    ("strider", 0.9, 1.7),
    ("tadpole", 0.4, 0.3),
    ("trader_llama", 0.9, 1.87),
    ("trident", 0.5, 0.5),
    ("tropical_fish", 0.5, 0.4),
    ("turtle", 1.2, 0.4),
    ("vex", 0.4, 0.8),
    ("villager", 0.6, 1.95),
    ("vindicator", 0.6, 1.95),
    ("wandering_trader", 0.6, 1.95),
    ("warden", 0.9, 2.9),
    ("wind_charge", 0.3125, 0.3125),
    ("witch", 0.6, 1.95),
    ("wither", 0.9, 3.5),
    ("wither_skeleton", 0.7, 2.4),
    ("wolf", 0.6, 0.85),
    ("zoglin", 1.396_484, 1.4),
    ("zombie", 0.6, 1.95),
    ("zombie_horse", 1.396_484, 1.6),
    ("zombie_nautilus", 0.875, 0.95),
    ("zombie_villager", 0.6, 1.95),
    ("zombified_piglin", 0.6, 1.95),
];

type SizeMap = std::sync::RwLock<HashMap<String, EntitySize>>;

fn host_sizes() -> &'static SizeMap {
    static HOST: OnceLock<SizeMap> = OnceLock::new();
    HOST.get_or_init(|| std::sync::RwLock::new(HashMap::new()))
}

/// Installs the sizes the host reports (`entity_type` facts) by vanilla id; they win over the
/// built-in table. Non-finite or non-positive sizes are ignored.
pub fn install_host_sizes(sizes: impl IntoIterator<Item = (String, EntitySize)>) {
    let mut guard = host_sizes()
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    for (id, s) in sizes {
        if s.width.is_finite() && s.height.is_finite() && s.width > 0.0 && s.height > 0.0 {
            guard.insert(id, s);
        }
    }
}

/// The size of an entity type by vanilla id (host value, else the table, else the fallback).
#[must_use]
pub fn entity_size(id: &str) -> EntitySize {
    let id = id.strip_prefix("minecraft:").unwrap_or(id);
    if let Some(s) = host_sizes()
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(id)
    {
        return *s;
    }
    SIZES
        .iter()
        .find(|(k, _, _)| *k == id)
        .map_or(FALLBACK_SIZE, |&(_, width, height)| EntitySize {
            width,
            height,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registries_are_loaded() {
        assert!(item_ids().len() > 1000);
        assert!(item_ids().contains(&"player_head"));
        assert!(entity_ids().contains(&"cow"));
        assert!(
            !item_ids()
                .iter()
                .any(|i| i.is_empty() || i.contains(char::is_whitespace))
        );
    }

    #[test]
    fn normalisation() {
        assert_eq!(normalize(" Minecraft:Player_Head "), "playerhead");
        assert_eq!(normalize("GRASS-BLOCK"), "grassblock");
        assert_eq!(normalize(""), "");
    }

    #[test]
    fn item_names_table() {
        let cases = [
            ("PLAYER_HEAD", None, Some("player_head")),
            ("player head", None, Some("player_head")),
            ("minecraft:stone", None, Some("stone")),
            ("GRASS_BLOCK", None, Some("grass_block")),
            ("LEATHER_CHESTPLATE", None, Some("leather_chestplate")),
            ("SKULL_ITEM", Some("3"), Some("player_head")),
            ("WORKBENCH", None, Some("crafting_table")),
            ("WOOL", Some("14"), Some("red_wool")),
            ("WOOL", None, Some("white_wool")),
            ("WOOL", Some("99"), Some("black_wool")),
            ("STAINED_GLASS", Some("3"), Some("light_blue_stained_glass")),
            ("STAINED_CLAY", Some("1"), Some("orange_terracotta")),
            ("CARPET", Some("5"), Some("lime_carpet")),
            ("WOOD_SWORD", None, Some("wooden_sword")),
            ("GOLD_PICKAXE", None, Some("golden_pickaxe")),
            ("IRON_SPADE", None, Some("iron_shovel")),
            ("WOOD_SPADE", None, Some("wooden_shovel")),
            ("myplugin:ruby", None, Some("myplugin:ruby")),
            ("NOT_A_THING", None, None),
            ("", None, None),
            ("   ", None, None),
            ("minecraft:nothing_here", None, None),
            ("bad:Name With Space", None, None),
        ];
        for (name, data, want) in cases {
            assert_eq!(item_id(name, data).as_deref(), want, "{name} {data:?}");
        }
    }

    #[test]
    fn entity_names_table() {
        let cases = [
            ("PIG", Some("pig")),
            ("axolotl", Some("axolotl")),
            ("MUSHROOM_COW", Some("mooshroom")),
            ("SNOWMAN", Some("snow_golem")),
            ("PIG_ZOMBIE", Some("zombified_piglin")),
            ("minecraft:zombie_villager", Some("zombie_villager")),
            ("Zombie Villager", Some("zombie_villager")),
            ("ENDER_CRYSTAL", Some("end_crystal")),
            ("PRIMED_TNT", Some("tnt")),
            ("DROPPED_ITEM", Some("item")),
            ("unicorn", None),
            ("", None),
        ];
        for (name, want) in cases {
            assert_eq!(entity_id(name).as_deref(), want, "{name}");
        }
    }

    #[test]
    fn sizes_come_from_the_table_then_the_fallback() {
        assert_eq!(
            entity_size("minecraft:cow"),
            EntitySize {
                width: 0.9,
                height: 1.4
            }
        );
        assert_eq!(entity_size("enderman").height, 2.9);
        assert_eq!(entity_size("definitely_unknown"), FALLBACK_SIZE);
    }

    #[test]
    fn every_table_entry_is_a_known_entity() {
        let known = entity_ids();
        for (id, w, h) in SIZES {
            assert!(known.contains(id), "{id}");
            assert!(*w > 0.0 && *h > 0.0);
        }
    }

    #[test]
    fn host_sizes_override_and_reject_garbage() {
        install_host_sizes([
            (
                "test_only_entity".to_owned(),
                EntitySize {
                    width: 2.0,
                    height: 3.0,
                },
            ),
            (
                "bad_one".to_owned(),
                EntitySize {
                    width: f32::NAN,
                    height: 1.0,
                },
            ),
            (
                "zero_one".to_owned(),
                EntitySize {
                    width: 0.0,
                    height: 1.0,
                },
            ),
        ]);
        assert_eq!(entity_size("test_only_entity").height, 3.0);
        assert_eq!(entity_size("bad_one"), FALLBACK_SIZE);
        assert_eq!(entity_size("zero_one"), FALLBACK_SIZE);
    }
}
