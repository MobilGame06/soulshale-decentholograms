//! Translation of the item NBT of a line (`{display:{color:3847138},CustomModelData:1}`, the
//! pre-1.20.5 tag syntax the original accepts) into item components (26.x).
//!
//! Supported tags: `display.color` (`dyed_color`), `CustomModelData`, `Enchantments` and
//! `StoredEnchantments` (`enchantments`, `stored_enchantments`), `Unbreakable`, `Damage`,
//! `SkullOwner` (a head profile), `CustomPotionColor`, and a `components:{...}` compound whose
//! entries are passed through as written (keys without namespace get `minecraft:`). Tags that
//! change only the tooltip (`display.Name`, `display.Lore`, `HideFlags`, `Count`) are ignored
//! silently because a hologram shows no tooltip. Everything else is reported once.

use super::head::{self, HeadValue};
use super::snbt::{self, Snbt};

/// The result of translating one NBT string.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Translation {
    /// Component name (`minecraft:...`) and SNBT value, in a stable order.
    pub components: Vec<(String, String)>,
    /// A head value found in `SkullOwner` (used when the line has no `(value)`).
    pub head: Option<HeadValue>,
    /// What could not be translated.
    pub warnings: Vec<String>,
}

/// Tags that only affect the tooltip or the stack, which a hologram does not show.
const SILENT: &[&str] = &[
    "Count",
    "count",
    "HideFlags",
    "RepairCost",
    "PublicBukkitValues",
    "id",
    "Slot",
    "tag",
];

/// Bukkit/legacy enchantment names to vanilla ids.
const ENCHANT_ALIASES: &[(&str, &str)] = &[
    ("damage_all", "sharpness"),
    ("damage_undead", "smite"),
    ("damage_arthropods", "bane_of_arthropods"),
    ("durability", "unbreaking"),
    ("protection_environmental", "protection"),
    ("protection_fire", "fire_protection"),
    ("protection_fall", "feather_falling"),
    ("protection_explosions", "blast_protection"),
    ("protection_projectile", "projectile_protection"),
    ("arrow_damage", "power"),
    ("arrow_knockback", "punch"),
    ("arrow_fire", "flame"),
    ("arrow_infinite", "infinity"),
    ("dig_speed", "efficiency"),
    ("loot_bonus_blocks", "fortune"),
    ("loot_bonus_mobs", "looting"),
    ("water_worker", "aqua_affinity"),
    ("oxygen", "respiration"),
    ("luck", "luck_of_the_sea"),
    ("sweeping", "sweeping_edge"),
];

/// The vanilla id (`minecraft:sharpness`) of an enchantment name.
#[must_use]
pub fn enchantment_id(name: &str) -> String {
    let lower = name.trim().to_ascii_lowercase();
    if let Some((ns, path)) = lower.split_once(':') {
        return format!("{ns}:{path}");
    }
    let id = ENCHANT_ALIASES
        .iter()
        .find(|(k, _)| *k == lower)
        .map_or(lower.as_str(), |(_, v)| v);
    format!("minecraft:{id}")
}

fn namespaced(name: &str) -> String {
    if name.contains(':') {
        name.to_owned()
    } else {
        format!("minecraft:{name}")
    }
}

fn put(out: &mut Vec<(String, String)>, name: &str, snbt: String) {
    match out.iter_mut().find(|(n, _)| n == name) {
        Some(e) => e.1 = snbt,
        None => out.push((name.to_owned(), snbt)),
    }
}

fn enchantments(list: &Snbt, warnings: &mut Vec<String>) -> Option<String> {
    let mut entries: Vec<(String, Snbt)> = Vec::new();
    match list {
        Snbt::List(items) => {
            for item in items {
                let id = item.get("id").and_then(|v| v.as_str().map(str::to_owned));
                let lvl = item.get("lvl").and_then(Snbt::as_i64);
                match (id, lvl) {
                    (Some(id), Some(lvl)) => {
                        let level = lvl.clamp(1, 255);
                        entries.push((enchantment_id(&id), Snbt::Num(level.to_string())));
                    }
                    _ => warnings.push(
                        "an enchantment entry needs `id` (a name) and `lvl`; it was skipped"
                            .to_owned(),
                    ),
                }
            }
        }
        // Already in the 26.x form: `{sharpness:3}`.
        Snbt::Compound(map) => {
            for (k, v) in map {
                match v.as_i64() {
                    Some(l) => {
                        entries.push((enchantment_id(k), Snbt::Num(l.clamp(1, 255).to_string())))
                    }
                    None => warnings.push(format!("enchantment `{k}` has no numeric level")),
                }
            }
        }
        _ => {
            warnings.push("`Enchantments` must be a list".to_owned());
            return None;
        }
    }
    if entries.is_empty() {
        return None;
    }
    Some(Snbt::Compound(entries).to_snbt())
}

fn skull_owner(v: &Snbt) -> Option<HeadValue> {
    match v {
        Snbt::Str(s) => Some(head::classify(s)),
        Snbt::Compound(_) => {
            let texture = v
                .get("Properties")
                .and_then(|p| p.get("textures"))
                .and_then(Snbt::items)
                .and_then(|l| l.first())
                .and_then(|t| t.get("Value"))
                .and_then(Snbt::as_str);
            if let Some(t) = texture {
                return Some(HeadValue::Textures(t.to_owned()));
            }
            if let Some(name) = v.get("Name").and_then(Snbt::as_str) {
                return Some(head::classify(name));
            }
            None
        }
        _ => None,
    }
}

/// Translates the NBT string of a line (`{...}`).
///
/// # Errors
/// A message when the text is not valid SNBT.
pub fn translate(nbt: &str) -> Result<Translation, String> {
    let root = snbt::parse(nbt).map_err(|e| format!("invalid NBT `{}`: {e}", shorten(nbt)))?;
    let Snbt::Compound(entries) = &root else {
        return Err(format!(
            "NBT `{}` must be a compound `{{...}}`",
            shorten(nbt)
        ));
    };
    let mut t = Translation::default();
    for (key, value) in entries {
        match key.as_str() {
            "components" => match value {
                Snbt::Compound(comps) => {
                    for (name, v) in comps {
                        let name = name.trim_start_matches('!');
                        put(&mut t.components, &namespaced(name), v.to_snbt());
                    }
                }
                _ => t
                    .warnings
                    .push("`components` must be a compound".to_owned()),
            },
            "CustomModelData" | "custom_model_data" => match value {
                Snbt::Compound(_) => put(
                    &mut t.components,
                    "minecraft:custom_model_data",
                    value.to_snbt(),
                ),
                v => match v.as_f64().filter(|f| f.abs() <= f64::from(f32::MAX)) {
                    #[allow(clippy::cast_possible_truncation)]
                    Some(f) => put(
                        &mut t.components,
                        "minecraft:custom_model_data",
                        format!("{{floats:[{:?}f]}}", f as f32),
                    ),
                    None => t
                        .warnings
                        .push("`CustomModelData` must be a number".to_owned()),
                },
            },
            "display" => display(value, &mut t),
            "Enchantments" | "enchantments" => {
                if let Some(s) = enchantments(value, &mut t.warnings) {
                    put(&mut t.components, "minecraft:enchantments", s);
                }
            }
            "StoredEnchantments" => {
                if let Some(s) = enchantments(value, &mut t.warnings) {
                    put(&mut t.components, "minecraft:stored_enchantments", s);
                }
            }
            "Unbreakable" | "unbreakable" => {
                if value.as_flag().unwrap_or(false) || matches!(value, Snbt::Compound(_)) {
                    put(&mut t.components, "minecraft:unbreakable", "{}".to_owned());
                }
            }
            "Damage" | "damage" => match value.as_i64() {
                Some(d) if d >= 0 => {
                    put(
                        &mut t.components,
                        "minecraft:damage",
                        d.min(i64::from(i32::MAX)).to_string(),
                    );
                }
                _ => t
                    .warnings
                    .push("`Damage` must be a non-negative number".to_owned()),
            },
            "SkullOwner" => match skull_owner(value) {
                Some(h) => t.head = Some(h),
                None => t
                    .warnings
                    .push("`SkullOwner` has no name or texture".to_owned()),
            },
            "CustomPotionColor" => match value.as_i64() {
                Some(c) => put(
                    &mut t.components,
                    "minecraft:potion_contents",
                    format!("{{custom_color:{}}}", c.clamp(0, 0x00FF_FFFF)),
                ),
                None => t
                    .warnings
                    .push("`CustomPotionColor` must be a number".to_owned()),
            },
            k if SILENT.contains(&k) => {}
            k => t
                .warnings
                .push(format!("NBT tag `{k}` is not supported and was ignored")),
        }
    }
    Ok(t)
}

fn display(value: &Snbt, t: &mut Translation) {
    let Snbt::Compound(entries) = value else {
        t.warnings.push("`display` must be a compound".to_owned());
        return;
    };
    for (k, v) in entries {
        match k.as_str() {
            "color" => match v.as_i64() {
                Some(c) => put(
                    &mut t.components,
                    "minecraft:dyed_color",
                    c.clamp(0, 0x00FF_FFFF).to_string(),
                ),
                None => t
                    .warnings
                    .push("`display.color` must be a number".to_owned()),
            },
            // The name and lore are tooltip only.
            "Name" | "Lore" | "name" | "lore" => {}
            k => t.warnings.push(format!(
                "NBT tag `display.{k}` is not supported and was ignored"
            )),
        }
    }
}

fn shorten(s: &str) -> String {
    const MAX: usize = 60;
    if s.chars().count() <= MAX {
        s.to_owned()
    } else {
        let cut: String = s.chars().take(MAX).collect();
        format!("{cut}...")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn comp<'a>(t: &'a Translation, name: &str) -> Option<&'a str> {
        t.components
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn leather_color() {
        let t = translate("{display:{color:3847138}}").unwrap();
        assert_eq!(comp(&t, "minecraft:dyed_color"), Some("3847138"));
        assert!(t.warnings.is_empty());
    }

    #[test]
    fn custom_model_data_number_and_compound() {
        let t = translate("{CustomModelData:1}").unwrap();
        assert_eq!(
            comp(&t, "minecraft:custom_model_data"),
            Some("{floats:[1.0f]}")
        );
        let t = translate("{CustomModelData:12345}").unwrap();
        assert_eq!(
            comp(&t, "minecraft:custom_model_data"),
            Some("{floats:[12345.0f]}")
        );
        let t = translate("{CustomModelData:{strings:[\"a\"]}}").unwrap();
        assert_eq!(
            comp(&t, "minecraft:custom_model_data"),
            Some("{strings:[\"a\"]}")
        );
        let t = translate("{CustomModelData:abc}").unwrap();
        assert!(comp(&t, "minecraft:custom_model_data").is_none());
        assert_eq!(t.warnings.len(), 1);
    }

    #[test]
    fn enchantments_list_and_map() {
        let t =
            translate("{Enchantments:[{id:\"minecraft:sharpness\",lvl:3s},{id:DURABILITY,lvl:2}]}")
                .unwrap();
        assert_eq!(
            comp(&t, "minecraft:enchantments"),
            Some("{\"minecraft:sharpness\":3,\"minecraft:unbreaking\":2}")
        );
        let t = translate("{enchantments:{sharpness:500,mending:0}}").unwrap();
        assert_eq!(
            comp(&t, "minecraft:enchantments"),
            Some("{\"minecraft:sharpness\":255,\"minecraft:mending\":1}")
        );
        let t = translate("{Enchantments:[{id:x}]}").unwrap();
        assert!(comp(&t, "minecraft:enchantments").is_none());
        assert_eq!(t.warnings.len(), 1);
        let t = translate("{Enchantments:5}").unwrap();
        assert_eq!(t.warnings.len(), 1);
    }

    #[test]
    fn enchantment_names() {
        assert_eq!(enchantment_id("DAMAGE_ALL"), "minecraft:sharpness");
        assert_eq!(enchantment_id("mending"), "minecraft:mending");
        assert_eq!(enchantment_id("Mod:Boom"), "mod:boom");
    }

    #[test]
    fn unbreakable_damage_and_stored() {
        let t =
            translate("{Unbreakable:1b,Damage:5,StoredEnchantments:[{id:mending,lvl:1}]}").unwrap();
        assert_eq!(comp(&t, "minecraft:unbreakable"), Some("{}"));
        assert_eq!(comp(&t, "minecraft:damage"), Some("5"));
        assert_eq!(
            comp(&t, "minecraft:stored_enchantments"),
            Some("{\"minecraft:mending\":1}")
        );
        let t = translate("{Unbreakable:0b,Damage:-4}").unwrap();
        assert!(comp(&t, "minecraft:unbreakable").is_none());
        assert_eq!(t.warnings.len(), 1);
    }

    #[test]
    fn components_pass_through_with_namespace() {
        let t = translate("{components:{dyed_color:255,\"minecraft:glider\":{},\"mod:thing\":1b}}")
            .unwrap();
        assert_eq!(comp(&t, "minecraft:dyed_color"), Some("255"));
        assert_eq!(comp(&t, "minecraft:glider"), Some("{}"));
        assert_eq!(comp(&t, "mod:thing"), Some("1b"));
    }

    #[test]
    fn skull_owner_forms() {
        let t = translate("{SkullOwner:d0by}").unwrap();
        assert_eq!(t.head, Some(HeadValue::Name("d0by".into())));
        let t = translate(
            "{SkullOwner:{Id:[I;1,2,3,4],Properties:{textures:[{Value:\"abcdefghijklmnopqrstuv\"}]}}}",
        )
        .unwrap();
        assert_eq!(
            t.head,
            Some(HeadValue::Textures("abcdefghijklmnopqrstuv".into()))
        );
        let t = translate("{SkullOwner:{Name:\"Notch\"}}").unwrap();
        assert_eq!(t.head, Some(HeadValue::Name("Notch".into())));
        let t = translate("{SkullOwner:{}}").unwrap();
        assert!(t.head.is_none());
        assert_eq!(t.warnings.len(), 1);
    }

    #[test]
    fn tooltip_only_tags_are_silent_and_unknown_tags_warn() {
        let t = translate("{display:{Name:'\"x\"',Lore:['a']},HideFlags:63,Count:3}").unwrap();
        assert!(t.components.is_empty());
        assert!(t.warnings.is_empty());
        let t = translate("{Foo:1,display:{Bar:2}}").unwrap();
        assert_eq!(t.warnings.len(), 2);
    }

    #[test]
    fn potion_color_is_clamped() {
        let t = translate("{CustomPotionColor:99999999}").unwrap();
        assert_eq!(
            comp(&t, "minecraft:potion_contents"),
            Some("{custom_color:16777215}")
        );
    }

    #[test]
    fn errors() {
        assert!(translate("{").is_err());
        assert!(translate("[1]").is_err());
        assert!(translate("").is_err());
        let long = format!("{{a:{}", "x".repeat(500));
        let e = translate(&long).unwrap_err();
        assert!(e.len() < 200);
    }

    #[test]
    fn colour_out_of_range_is_clamped() {
        let t = translate("{display:{color:-5}}").unwrap();
        assert_eq!(comp(&t, "minecraft:dyed_color"), Some("0"));
        let t = translate("{display:{color:999999999}}").unwrap();
        assert_eq!(comp(&t, "minecraft:dyed_color"), Some("16777215"));
    }
}
