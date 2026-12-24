//! [`ContentResolver`]: the real [`ItemResolver`], and the `<HAND>` content builder.
//!
//! Pure over its inputs: the adapter (`host/items.rs`) supplies the placeholder hook and the
//! warning sink. A problem never fails the line: the resolver warns once and returns the
//! nearest sensible item (`minecraft:stone`, a plain head).

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use super::head::{self, HeadTable, HeadValue};
use super::names;
use super::nbt;
use super::snbt::{self, Snbt};
use super::{ItemResolver, ItemSpec, ResolvedItem};

/// Replaces host placeholders (`%player_name%`) in a text for the viewer with that name.
pub type PlaceholderHook = Arc<dyn Fn(&str, Option<&str>) -> String + Send + Sync>;

/// Receives a warning message (the adapter logs it).
pub type WarnSink = Arc<dyn Fn(&str) + Send + Sync>;

/// The id of the item every failure falls back to.
pub const FALLBACK_ITEM: &str = "minecraft:stone";

/// Most distinct warnings remembered (a cap against unbounded growth).
const MAX_REMEMBERED: usize = 512;

/// An item and what was wrong with its spec.
#[derive(Debug, Clone, PartialEq)]
pub struct Resolution {
    /// The item to show.
    pub item: ResolvedItem,
    /// Problems found (empty when the spec was fine).
    pub warnings: Vec<String>,
}

/// The [`ItemResolver`] of this plugin.
pub struct ContentResolver {
    heads: RwLock<HeadTable>,
    placeholders: Option<PlaceholderHook>,
    warn: WarnSink,
    seen: Mutex<HashSet<String>>,
}

impl std::fmt::Debug for ContentResolver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ContentResolver")
    }
}

impl ContentResolver {
    /// A resolver without placeholder support that drops its warnings.
    #[must_use]
    pub fn new() -> ContentResolver {
        ContentResolver {
            heads: RwLock::new(HeadTable::empty()),
            placeholders: None,
            warn: Arc::new(|_| {}),
            seen: Mutex::new(HashSet::new()),
        }
    }

    /// Sets the HeadDatabase table (`heads.yml`).
    #[must_use]
    pub fn with_heads(self, heads: HeadTable) -> ContentResolver {
        *self.heads.write().unwrap_or_else(PoisonError::into_inner) = heads;
        self
    }

    /// Sets the host placeholder hook.
    #[must_use]
    pub fn with_placeholders(mut self, hook: PlaceholderHook) -> ContentResolver {
        self.placeholders = Some(hook);
        self
    }

    /// Sets where warnings go.
    #[must_use]
    pub fn with_warn(mut self, warn: WarnSink) -> ContentResolver {
        self.warn = warn;
        self
    }

    /// Replaces the HeadDatabase table (after a reload).
    pub fn set_heads(&self, heads: HeadTable) {
        *self.heads.write().unwrap_or_else(PoisonError::into_inner) = heads;
    }

    fn head_text(&self, raw: &str, viewer: Option<&str>) -> String {
        let mut text = raw.to_owned();
        if text.contains('%')
            && let Some(hook) = &self.placeholders
        {
            text = hook(&text, viewer);
        }
        text.replace("{player}", viewer.unwrap_or(""))
            .trim()
            .to_owned()
    }

    /// Resolves a spec and returns the problems instead of logging them.
    #[must_use]
    pub fn resolve_detailed(&self, spec: &ItemSpec, viewer: Option<&str>) -> Resolution {
        let mut warnings = Vec::new();
        let Some(base) = names::item_id(&spec.material, spec.data.as_deref()) else {
            warnings.push(if spec.material.trim().is_empty() {
                "the item line has no material; showing stone".to_owned()
            } else {
                format!("unknown material `{}`; showing stone", spec.material.trim())
            });
            return Resolution {
                item: ResolvedItem {
                    id: FALLBACK_ITEM.to_owned(),
                    components: Vec::new(),
                },
                warnings,
            };
        };
        let id = if base.contains(':') {
            base
        } else {
            format!("minecraft:{base}")
        };
        let mut components: Vec<(String, String)> = Vec::new();
        let mut nbt_head = None;
        if let Some(text) = &spec.nbt {
            match nbt::translate(text) {
                Ok(t) => {
                    components = t.components;
                    nbt_head = t.head;
                    warnings.extend(t.warnings);
                }
                Err(e) => warnings.push(format!("{e}; the NBT was ignored")),
            }
        }
        if spec.enchanted {
            put(
                &mut components,
                "minecraft:enchantment_glint_override",
                "true".to_owned(),
            );
        }
        if id == "minecraft:player_head" {
            let value = match spec.head_value.as_deref() {
                Some(raw) => {
                    let text = self.head_text(raw, viewer);
                    if text.is_empty() {
                        None
                    } else {
                        Some(head::classify(&text))
                    }
                }
                None => None,
            };
            let value = value.or(nbt_head);
            if let Some(profile) = self.profile_for(value, &mut warnings) {
                put(&mut components, "minecraft:profile", profile);
            }
        }
        Resolution {
            item: ResolvedItem { id, components },
            warnings,
        }
    }

    fn profile_for(&self, value: Option<HeadValue>, warnings: &mut Vec<String>) -> Option<String> {
        match value? {
            HeadValue::Empty => None,
            HeadValue::HeadDb(id) => {
                let heads = self.heads.read().unwrap_or_else(PoisonError::into_inner);
                match heads.get(&id) {
                    Some(texture) => head::profile_snbt(&HeadValue::Textures(texture.to_owned())),
                    None => {
                        warnings.push(format!(
                            "HEADDATABASE_{id} is not in heads.yml (the server has no HeadDatabase); \
                             showing a plain head"
                        ));
                        None
                    }
                }
            }
            HeadValue::Invalid(v) => {
                warnings.push(format!(
                    "`{}` is not a player name, UUID or Base64 texture; showing a plain head",
                    shorten(&v)
                ));
                None
            }
            other => head::profile_snbt(&other),
        }
    }

    /// Records a warning; `true` the first time this text is seen.
    fn first_time(&self, message: &str) -> bool {
        let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if seen.len() >= MAX_REMEMBERED {
            seen.clear();
        }
        seen.insert(message.to_owned())
    }
}

impl Default for ContentResolver {
    fn default() -> Self {
        ContentResolver::new()
    }
}

impl ItemResolver for ContentResolver {
    fn resolve(&self, spec: &ItemSpec, viewer_name: Option<&str>) -> Result<ResolvedItem, String> {
        let r = self.resolve_detailed(spec, viewer_name);
        for w in &r.warnings {
            if self.first_time(w) {
                (self.warn)(w);
            }
        }
        Ok(r.item)
    }
}

fn put(out: &mut Vec<(String, String)>, name: &str, snbt: String) {
    match out.iter_mut().find(|(n, _)| n == name) {
        Some(e) => e.1 = snbt,
        None => out.push((name.to_owned(), snbt)),
    }
}

fn shorten(s: &str) -> String {
    const MAX: usize = 40;
    if s.chars().count() <= MAX {
        s.to_owned()
    } else {
        let cut: String = s.chars().take(MAX).collect();
        format!("{cut}...")
    }
}

/// Components that change how an item looks; `<HAND>` keeps only these (plus the head profile).
pub const VISUAL_COMPONENTS: &[&str] = &[
    "custom_model_data",
    "dyed_color",
    "enchantments",
    "enchantment_glint_override",
    "item_model",
    "trim",
    "potion_contents",
    "banner_patterns",
    "base_color",
    "map_color",
    "firework_explosion",
];

/// The `#ICON:` content for `<HAND>`: built from the SNBT of the held stack (`{id:"minecraft:
/// diamond_sword",count:1,components:{...}}`). An empty hand (or air, or text that is not a
/// stack) gives `#ICON: STONE`.
///
/// The result is parsed back by [`super::parse_item`]: the material name in upper case, a head
/// texture in parentheses, and the visual components as `{components:{...}}`.
#[must_use]
pub fn hand_content(stack_snbt: &str) -> String {
    const EMPTY: &str = "#ICON: STONE";
    let Ok(stack) = snbt::parse(stack_snbt) else {
        return EMPTY.to_owned();
    };
    let Some(id) = stack.get("id").and_then(Snbt::as_str) else {
        return EMPTY.to_owned();
    };
    let short = id.strip_prefix("minecraft:").unwrap_or(id);
    if short.is_empty() || matches!(short, "air" | "cave_air" | "void_air") {
        return EMPTY.to_owned();
    }
    let material = if id.contains(':') && !id.starts_with("minecraft:") {
        id.to_owned()
    } else {
        short.to_ascii_uppercase()
    };
    let mut out = format!("#ICON: {material}");
    let components = stack.get("components");
    if short == "player_head"
        && let Some(profile) =
            components.and_then(|c| c.get("minecraft:profile").or_else(|| c.get("profile")))
        && let Some(value) = profile_value(profile)
    {
        out.push_str(&format!(" ({value})"));
    }
    let mut kept: Vec<(String, Snbt)> = Vec::new();
    if let Some(entries) = components.and_then(Snbt::entries) {
        for (name, value) in entries {
            let bare = name.strip_prefix("minecraft:").unwrap_or(name);
            if VISUAL_COMPONENTS.contains(&bare) {
                kept.push((bare.to_owned(), value.clone()));
            }
        }
    }
    if !kept.is_empty() {
        let nbt = Snbt::Compound(vec![("components".to_owned(), Snbt::Compound(kept))]);
        out.push(' ');
        out.push_str(&nbt.to_snbt());
    }
    out
}

/// The value a `profile` component is written as in a head line: the texture if there is one,
/// else the name.
fn profile_value(profile: &Snbt) -> Option<String> {
    match profile {
        Snbt::Str(name) => Some(name.clone()).filter(|n| !n.is_empty()),
        Snbt::Compound(_) => profile
            .get("properties")
            .and_then(Snbt::items)
            .and_then(|props| {
                props.iter().find(|p| {
                    p.get("name")
                        .and_then(Snbt::as_str)
                        .is_none_or(|n| n == "textures")
                })
            })
            .and_then(|p| p.get("value").and_then(Snbt::as_str))
            .map(str::to_owned)
            .or_else(|| {
                profile
                    .get("name")
                    .and_then(Snbt::as_str)
                    .map(str::to_owned)
            })
            .filter(|v| !v.is_empty()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::content::{Content, parse_content, parse_item};

    const TEX: &str = "eyJ0ZXh0dXJlcyI6eyJTS0lOIjp7InVybCI6Imh0dHA6Ly90ZXh0dXJlcy5taW5lY3JhZnQubmV0L3RleHR1cmUvOTYzNmRlZTgwNmJhNDdhMmM0MGU5NWI1N2ExMmYzN2RlNmMyZTY3N2YyMTYwMTMyYTA3ZTI0ZWVmZmE2In19fQ==";

    fn r(line: &str, viewer: Option<&str>) -> Resolution {
        let spec = match parse_content(line) {
            Content::Icon(s) | Content::Head(s) | Content::SmallHead(s) => s,
            other => panic!("not an item line: {other:?}"),
        };
        ContentResolver::new().resolve_detailed(&spec, viewer)
    }

    fn comp<'a>(res: &'a Resolution, name: &str) -> Option<&'a str> {
        res.item
            .components
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn plain_materials() {
        for (line, id) in [
            ("#ICON: STONE", "minecraft:stone"),
            ("#HEAD: GRASS_BLOCK", "minecraft:grass_block"),
            ("#SMALLHEAD: diamond_sword", "minecraft:diamond_sword"),
            ("#ICON: minecraft:apple", "minecraft:apple"),
            ("#ICON: WOOL:14", "minecraft:red_wool"),
            ("#ICON: myplugin:ruby", "myplugin:ruby"),
        ] {
            let res = r(line, None);
            assert_eq!(res.item.id, id, "{line}");
            assert!(res.warnings.is_empty(), "{line}: {:?}", res.warnings);
        }
    }

    #[test]
    fn unknown_or_empty_material_falls_back_to_stone() {
        for line in ["#ICON: NOT_A_THING", "#ICON:", "#ICON:   ", "#ICON: (d0by)"] {
            let res = r(line, None);
            assert_eq!(res.item.id, FALLBACK_ITEM, "{line}");
            assert_eq!(res.warnings.len(), 1, "{line}");
            assert!(res.item.components.is_empty());
        }
    }

    #[test]
    fn leather_chestplate_with_colour() {
        let res = r("#ICON: LEATHER_CHESTPLATE {display:{color:3847138}}", None);
        assert_eq!(res.item.id, "minecraft:leather_chestplate");
        assert_eq!(comp(&res, "minecraft:dyed_color"), Some("3847138"));
    }

    #[test]
    fn head_by_name_uuid_texture_and_player_placeholder() {
        let res = r("#ICON: PLAYER_HEAD (d0by)", None);
        assert_eq!(comp(&res, "minecraft:profile"), Some("{name:\"d0by\"}"));
        let res = r(
            "#HEAD: PLAYER_HEAD (069a79f4-44e9-4726-a5be-fca90e38aaf5)",
            None,
        );
        assert_eq!(
            comp(&res, "minecraft:profile"),
            Some("{id:[I;110787060,1156138790,-1514210135,238594805]}")
        );
        let res = r(&format!("#ICON: PLAYER_HEAD ({TEX})"), None);
        assert_eq!(
            comp(&res, "minecraft:profile"),
            Some(format!("{{properties:[{{name:\"textures\",value:\"{TEX}\"}}]}}").as_str())
        );
        let res = r("#ICON: PLAYER_HEAD ({player})", Some("Steve"));
        assert_eq!(comp(&res, "minecraft:profile"), Some("{name:\"Steve\"}"));
        let res = r("#ICON: PLAYER_HEAD ({player})", None);
        assert!(comp(&res, "minecraft:profile").is_none());
        assert!(res.warnings.is_empty());
    }

    #[test]
    fn head_value_on_a_non_head_is_ignored() {
        let res = r("#ICON: STONE (d0by)", None);
        assert!(comp(&res, "minecraft:profile").is_none());
        assert!(res.warnings.is_empty());
    }

    #[test]
    fn headdatabase_uses_heads_yml_or_warns() {
        let spec = parse_item("PLAYER_HEAD (HEADDATABASE_7)");
        let none = ContentResolver::new().resolve_detailed(&spec, None);
        assert_eq!(none.warnings.len(), 1);
        assert!(none.item.components.is_empty());
        let (table, _) = HeadTable::from_yaml(&format!("7: {TEX}\n"));
        let some = ContentResolver::new()
            .with_heads(table)
            .resolve_detailed(&spec, None);
        assert!(some.warnings.is_empty());
        assert!(comp(&some, "minecraft:profile").unwrap().contains(TEX));
    }

    #[test]
    fn invalid_head_value_warns_and_keeps_a_plain_head() {
        let res = r(
            "#ICON: PLAYER_HEAD (this is not a texture value at all)",
            None,
        );
        assert_eq!(res.item.id, "minecraft:player_head");
        assert_eq!(res.warnings.len(), 1);
    }

    #[test]
    fn placeholder_hook_is_used_for_percent_values() {
        let spec = parse_item("PLAYER_HEAD (%custom_owner%)");
        let hook: PlaceholderHook = Arc::new(|t, v| {
            assert_eq!(v, Some("Alex"));
            t.replace("%custom_owner%", "Notch")
        });
        let res = ContentResolver::new()
            .with_placeholders(hook)
            .resolve_detailed(&spec, Some("Alex"));
        assert_eq!(comp(&res, "minecraft:profile"), Some("{name:\"Notch\"}"));
    }

    #[test]
    fn skull_owner_nbt_works_without_parentheses() {
        let res = r("#ICON: PLAYER_HEAD {SkullOwner:Notch}", None);
        assert_eq!(comp(&res, "minecraft:profile"), Some("{name:\"Notch\"}"));
        let res = r("#ICON: PLAYER_HEAD (Alex) {SkullOwner:Notch}", None);
        assert_eq!(comp(&res, "minecraft:profile"), Some("{name:\"Alex\"}"));
    }

    #[test]
    fn enchanted_marker_and_enchantments() {
        let res = r("#ICON: DIAMOND_SWORD !ENCHANTED", None);
        assert_eq!(
            comp(&res, "minecraft:enchantment_glint_override"),
            Some("true")
        );
        let res = r(
            "#ICON: DIAMOND_SWORD {Enchantments:[{id:sharpness,lvl:5}],CustomModelData:3,Unbreakable:1b}",
            None,
        );
        assert_eq!(
            comp(&res, "minecraft:enchantments"),
            Some("{\"minecraft:sharpness\":5}")
        );
        assert_eq!(
            comp(&res, "minecraft:custom_model_data"),
            Some("{floats:[3.0f]}")
        );
        assert_eq!(comp(&res, "minecraft:unbreakable"), Some("{}"));
    }

    #[test]
    fn broken_nbt_keeps_the_item_and_warns() {
        let res = r("#ICON: DIAMOND_SWORD {Enchantments:[", None);
        assert_eq!(res.item.id, "minecraft:diamond_sword");
        assert_eq!(res.warnings.len(), 1);
    }

    #[test]
    fn warnings_are_logged_once() {
        let log = Arc::new(Mutex::new(Vec::<String>::new()));
        let sink = {
            let log = log.clone();
            Arc::new(move |m: &str| log.lock().unwrap().push(m.to_owned())) as WarnSink
        };
        let resolver = ContentResolver::new().with_warn(sink);
        let spec = parse_item("NOPE");
        for _ in 0..5 {
            assert!(resolver.resolve(&spec, None).is_ok());
        }
        assert_eq!(log.lock().unwrap().len(), 1);
        let other = parse_item("NOPE2");
        resolver.resolve(&other, None).unwrap();
        assert_eq!(log.lock().unwrap().len(), 2);
    }

    #[test]
    fn hand_content_cases() {
        let cases = [
            ("{id:\"minecraft:air\",count:0}", "#ICON: STONE"),
            ("", "#ICON: STONE"),
            ("not snbt {", "#ICON: STONE"),
            ("{count:1}", "#ICON: STONE"),
            ("{id:\"minecraft:diamond\",count:3}", "#ICON: DIAMOND"),
            ("{id:\"myplugin:ruby\",count:1}", "#ICON: myplugin:ruby"),
            (
                "{id:\"minecraft:diamond_sword\",count:1,components:{\"minecraft:enchantments\":{\"minecraft:sharpness\":3},\"minecraft:custom_name\":\"x\",\"minecraft:repair_cost\":1}}",
                "#ICON: DIAMOND_SWORD {components:{enchantments:{\"minecraft:sharpness\":3}}}",
            ),
            (
                "{id:\"minecraft:player_head\",components:{\"minecraft:profile\":{name:\"d0by\"}}}",
                "#ICON: PLAYER_HEAD (d0by)",
            ),
            (
                "{id:\"minecraft:player_head\",components:{\"minecraft:profile\":{properties:[{name:\"textures\",value:\"abc\"}],name:\"x\"}}}",
                "#ICON: PLAYER_HEAD (abc)",
            ),
        ];
        for (input, want) in cases {
            assert_eq!(hand_content(input), want, "{input}");
        }
    }

    #[test]
    fn hand_content_round_trips_through_the_resolver() {
        let line = hand_content(
            "{id:\"minecraft:leather_chestplate\",count:1,components:{\"minecraft:dyed_color\":3847138,\"minecraft:custom_model_data\":{floats:[2.0f]}}}",
        );
        let res = r(&line, None);
        assert_eq!(res.item.id, "minecraft:leather_chestplate");
        assert_eq!(comp(&res, "minecraft:dyed_color"), Some("3847138"));
        assert_eq!(
            comp(&res, "minecraft:custom_model_data"),
            Some("{floats:[2.0f]}")
        );
        assert!(res.warnings.is_empty(), "{:?}", res.warnings);
    }

    #[test]
    fn hand_head_round_trips() {
        let line = hand_content(&format!(
            "{{id:\"minecraft:player_head\",components:{{\"minecraft:profile\":{{properties:[{{name:\"textures\",value:\"{TEX}\"}}]}}}}}}"
        ));
        let res = r(&line, None);
        assert!(comp(&res, "minecraft:profile").unwrap().contains(TEX));
    }
}
