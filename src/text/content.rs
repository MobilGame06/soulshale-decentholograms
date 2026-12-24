//! Line content parsing: `#ICON:`, `#HEAD:`, `#SMALLHEAD:`, `#ENTITY:` and the `<HAND>` token.
//!
//! Syntax of an item content: `<MATERIAL>[:<data>] [(<head value>)] [{<nbt>}]`.
//! [`ContentResolver`] implements [`ItemResolver`] (materials, head textures, component
//! translation); the submodules hold the pieces:
//!
//! - [`names`]: Bukkit/legacy material and entity names to vanilla ids, entity sizes, name lists.
//! - [`snbt`]: a lenient SNBT parser/writer for the `{...}` of a line.
//! - [`nbt`]: item NBT (`display.color`, `CustomModelData`, enchantments, ...) to components.
//! - [`head`]: head values (name, UUID, Base64, texture URL, `HEADDATABASE_<id>`) and `heads.yml`.
//! - [`resolver`]: the [`ItemResolver`] implementation and the `<HAND>` content builder.

pub mod head;
pub mod names;
pub mod nbt;
pub mod resolver;
pub mod snbt;

pub use head::{HeadTable, HeadValue};
pub use resolver::{ContentResolver, hand_content};

use crate::config::Defaults;
use crate::model::LineKind;
use crate::model::hologram::HAND_TOKEN;

/// A parsed item description from a `#ICON:`/`#HEAD:`/`#SMALLHEAD:` line.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ItemSpec {
    /// Material name as written (`PLAYER_HEAD`, `minecraft:stone`).
    pub material: String,
    /// Legacy data value after `:` (ignored on modern versions).
    pub data: Option<String>,
    /// Head value in parentheses: player name, placeholder, Base64 texture or `HEADDATABASE_<id>`.
    pub head_value: Option<String>,
    /// Item NBT in braces, as written.
    pub nbt: Option<String>,
    /// The `!ENCHANTED` marker (the item glints).
    pub enchanted: bool,
}

/// What a line renders as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    /// Text (the whole stored content).
    Text(String),
    /// `#ICON:`.
    Icon(ItemSpec),
    /// `#HEAD:`.
    Head(ItemSpec),
    /// `#SMALLHEAD:`.
    SmallHead(ItemSpec),
    /// `#ENTITY:` with the entity name as written.
    Entity(String),
}

/// Parses the body of an item content (everything after the prefix).
///
/// The `{...}` NBT is the first top-level brace group, the `(...)` head value the first
/// top-level parenthesis group (braces inside parentheses, like `({player})`, belong to the
/// head value). The remaining words are the material (`NAME` or `NAME:<data>`) and the
/// `!ENCHANTED` marker; unknown words are ignored.
#[must_use]
pub fn parse_item(body: &str) -> ItemSpec {
    let s = body.trim();
    let mut spec = ItemSpec::default();
    let mut rest = String::new();
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut i = 0;
    // An unclosed `(` stays unclosed for every later one; do not rescan the rest for each.
    let mut paren_unclosed = false;
    while i < chars.len() {
        let (pos, c) = chars[i];
        if c == '{' && spec.nbt.is_none() {
            let end = matching_brace(&chars, i);
            let stop = end.map_or(s.len(), |e| chars[e].0 + 1);
            spec.nbt = Some(s[pos..stop].to_owned());
            rest.push(' ');
            i = end.map_or(chars.len(), |e| e + 1);
        } else if c == '(' && spec.head_value.is_none() && !paren_unclosed {
            let end = matching_paren(&chars, i);
            paren_unclosed = end.is_none();
            if let Some(end) = end {
                let value = s[pos + 1..chars[end].0].trim();
                if !value.is_empty() {
                    spec.head_value = Some(value.to_owned());
                }
                rest.push(' ');
                i = end + 1;
            } else {
                rest.push(c);
                i += 1;
            }
        } else {
            rest.push(c);
            i += 1;
        }
    }
    for word in rest.split_whitespace() {
        if word.eq_ignore_ascii_case("!ENCHANTED") {
            spec.enchanted = true;
        } else if spec.material.is_empty() {
            match word.rsplit_once(':') {
                Some((m, d))
                    if !m.is_empty() && !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) =>
                {
                    spec.material = m.to_owned();
                    spec.data = Some(d.to_owned());
                }
                _ => spec.material = word.to_owned(),
            }
        }
    }
    spec
}

/// Index (into `chars`) of the brace that closes the one at `open`; quotes inside are honoured.
fn matching_brace(chars: &[(usize, char)], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, &(_, c)) in chars.iter().enumerate().skip(open) {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

fn matching_paren(chars: &[(usize, char)], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (i, &(_, c)) in chars.iter().enumerate().skip(open) {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Parses stored line content.
#[must_use]
pub fn parse_content(content: &str) -> Content {
    let t = content.trim_start();
    let body = |prefix_len: usize| &t[prefix_len..];
    match LineKind::of(content) {
        LineKind::Text => Content::Text(content.to_owned()),
        LineKind::Icon => Content::Icon(parse_item(body("#ICON:".len()))),
        LineKind::Head => Content::Head(parse_item(body("#HEAD:".len()))),
        LineKind::SmallHead => Content::SmallHead(parse_item(body("#SMALLHEAD:".len()))),
        LineKind::Entity => Content::Entity(body("#ENTITY:".len()).trim().to_owned()),
    }
}

/// Whether `content` has the `<HAND>` token (commands replace it before saving).
#[must_use]
pub fn has_hand_token(content: &str) -> bool {
    content.contains(HAND_TOKEN)
}

/// Replaces the `<HAND>` token with `replacement` (the `#ICON:` style content of the held item).
#[must_use]
pub fn replace_hand_token(content: &str, replacement: &str) -> String {
    content.replace(HAND_TOKEN, replacement)
}

/// Entity types that cannot be used in `#ENTITY:` lines (upper-case Bukkit names, the list of the
/// original). Boats, chest boats and rafts are covered by a suffix rule in
/// [`is_blacklisted_entity`].
pub const ENTITY_BLACKLIST: &[&str] = &[
    "AREA_EFFECT_CLOUD",
    "BLOCK_DISPLAY",
    "CHEST_MINECART",
    "COMMAND_BLOCK_MINECART",
    "FURNACE_MINECART",
    "HOPPER_MINECART",
    "SPAWNER_MINECART",
    "TNT_MINECART",
    "MINECART",
    "DRAGON_FIREBALL",
    "FIREBALL",
    "SMALL_FIREBALL",
    "EVOKER_FANGS",
    "EXPERIENCE_ORB",
    "FALLING_BLOCK",
    "FIREWORK_ROCKET",
    "FISHING_BOBBER",
    "GLOW_ITEM_FRAME",
    "ITEM_FRAME",
    "INTERACTION",
    "ITEM",
    "ITEM_DISPLAY",
    "TEXT_DISPLAY",
    "LEASH_KNOT",
    "LIGHTNING_BOLT",
    "MANNEQUIN",
    "MARKER",
    "PAINTING",
    "PLAYER",
    "TNT",
    "UNKNOWN",
    "WITHER_SKULL",
];

/// Whether an entity name is on the blacklist (ignores case, a `minecraft:` prefix, `-`, `_` and
/// spaces; Bukkit aliases like `PRIMED_TNT` count as the type they name; every boat, chest boat
/// and raft is blacklisted).
#[must_use]
pub fn is_blacklisted_entity(name: &str) -> bool {
    let canonical = names::entity_id(name).unwrap_or_else(|| name.to_owned());
    let n = names::normalize(&canonical);
    if n.is_empty() {
        return false;
    }
    if n.ends_with("boat") || n.ends_with("raft") {
        return true;
    }
    ENTITY_BLACKLIST.iter().any(|b| names::normalize(b) == n)
}

/// An `#ENTITY:` line resolved to a vanilla type.
#[derive(Debug, Clone, PartialEq)]
pub struct EntitySpec {
    /// Namespaced type id (`minecraft:cow`).
    pub id: String,
    /// Hitbox width.
    pub width: f32,
    /// Hitbox height.
    pub height: f32,
}

/// Resolves the name of an `#ENTITY:` line.
///
/// # Errors
/// An actionable message for an unknown or blacklisted type.
pub fn parse_entity(name: &str) -> Result<EntitySpec, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("`#ENTITY:` needs an entity name (for example `#ENTITY: PIG`)".to_owned());
    }
    let Some(id) = names::entity_id(trimmed) else {
        return Err(format!(
            "unknown entity `{trimmed}`; use a Bukkit or vanilla entity name such as `PIG`"
        ));
    };
    if is_blacklisted_entity(&id) {
        return Err(format!(
            "entity `{trimmed}` cannot be used in a hologram line"
        ));
    }
    let size = names::entity_size(&id);
    Ok(EntitySpec {
        id: format!("minecraft:{id}"),
        width: size.width,
        height: size.height,
    })
}

/// Entity names for tab completion after `#ENTITY:` (upper-case, blacklist removed).
#[must_use]
pub fn allowed_entity_names() -> Vec<String> {
    names::entity_ids()
        .into_iter()
        .filter(|id| !is_blacklisted_entity(id))
        .map(str::to_uppercase)
        .collect()
}

/// Material names for tab completion after `#ICON:`, `#HEAD:` and `#SMALLHEAD:` (upper-case).
#[must_use]
pub fn material_names() -> Vec<String> {
    names::item_ids()
        .into_iter()
        .map(str::to_uppercase)
        .collect()
}

/// The height a new line of this content gets: the configured height of its type; for an
/// `#ENTITY:` line the height of the entity type (at most 2.5, the largest line height).
#[must_use]
pub fn default_line_height(content: &str, defaults: &Defaults) -> f64 {
    if let Content::Entity(name) = parse_content(content)
        && let Ok(e) = parse_entity(&name)
    {
        return f64::from(e.height).clamp(0.0, 2.5);
    }
    LineKind::of(content).default_height(defaults)
}

/// A resolved item the renderer can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedItem {
    /// Namespaced item id (`minecraft:player_head`).
    pub id: String,
    /// Component name and SNBT value pairs (`minecraft:profile`, `minecraft:dyed_color` ...).
    pub components: Vec<(String, String)>,
}

/// Turns an [`ItemSpec`] into a host item. Implemented by WP7 on top of the SDK item API.
pub trait ItemResolver: Send + Sync {
    /// Resolves the spec for one viewer (`{player}` and placeholders in the head value).
    ///
    /// # Errors
    /// A message for unknown materials or unsupported tokens (the line is then shown as stone).
    fn resolve(&self, spec: &ItemSpec, viewer_name: Option<&str>) -> Result<ResolvedItem, String>;
}

/// A resolver that knows no item: every spec is refused (the 0.1.0 runtime).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoItems;

impl ItemResolver for NoItems {
    fn resolve(&self, spec: &ItemSpec, _viewer_name: Option<&str>) -> Result<ResolvedItem, String> {
        Err(format!(
            "item resolver not installed (material `{}`)",
            spec.material
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_is_text() {
        assert_eq!(parse_content("&6Hello"), Content::Text("&6Hello".into()));
    }

    #[test]
    fn icon_with_head_value_and_nbt() {
        let Content::Icon(s) = parse_content("#ICON: PLAYER_HEAD (Notch) {CustomModelData:1}")
        else {
            panic!()
        };
        assert_eq!(s.material, "PLAYER_HEAD");
        assert_eq!(s.head_value.as_deref(), Some("Notch"));
        assert_eq!(s.nbt.as_deref(), Some("{CustomModelData:1}"));
    }

    #[test]
    fn data_value_and_namespaced_ids() {
        assert_eq!(parse_item("STONE:3").data.as_deref(), Some("3"));
        let s = parse_item("minecraft:stone");
        assert_eq!(
            (s.material.as_str(), s.data),
            ("minecraft:stone".to_owned().as_str(), None)
        );
    }

    #[test]
    fn player_placeholder_in_parentheses_is_a_head_value() {
        let s = parse_item("PLAYER_HEAD ({player})");
        assert_eq!(s.head_value.as_deref(), Some("{player}"));
        assert_eq!(s.nbt, None);
    }

    #[test]
    fn heads_and_entities() {
        assert!(matches!(parse_content("#head: STONE"), Content::Head(s) if s.material == "STONE"));
        assert!(matches!(
            parse_content("#SMALLHEAD: DIRT"),
            Content::SmallHead(_)
        ));
        assert_eq!(
            parse_content("#ENTITY: cow "),
            Content::Entity("cow".into())
        );
    }

    #[test]
    fn hand_token() {
        assert!(has_hand_token("#ICON: <HAND>"));
        assert_eq!(replace_hand_token("<HAND>", "#ICON: STONE"), "#ICON: STONE");
        assert!(!has_hand_token("hand"));
    }

    #[test]
    fn no_items_refuses() {
        assert!(NoItems.resolve(&parse_item("STONE"), None).is_err());
    }

    #[test]
    fn blacklist() {
        assert!(is_blacklisted_entity("minecraft:Item-Frame"));
        assert!(!is_blacklisted_entity("cow"));
    }

    #[test]
    #[allow(clippy::type_complexity)]
    fn parse_item_table() {
        let cases: Vec<(&str, &str, Option<&str>, Option<&str>, Option<&str>, bool)> = vec![
            ("STONE", "STONE", None, None, None, false),
            ("  STONE  ", "STONE", None, None, None, false),
            ("WOOL:14", "WOOL", Some("14"), None, None, false),
            (
                "minecraft:stone",
                "minecraft:stone",
                None,
                None,
                None,
                false,
            ),
            ("myplugin:ruby", "myplugin:ruby", None, None, None, false),
            (
                "PLAYER_HEAD (d0by)",
                "PLAYER_HEAD",
                None,
                Some("d0by"),
                None,
                false,
            ),
            (
                "PLAYER_HEAD(d0by)",
                "PLAYER_HEAD",
                None,
                Some("d0by"),
                None,
                false,
            ),
            (
                "PLAYER_HEAD ( d0by )",
                "PLAYER_HEAD",
                None,
                Some("d0by"),
                None,
                false,
            ),
            ("PLAYER_HEAD ()", "PLAYER_HEAD", None, None, None, false),
            (
                "PLAYER_HEAD ({player})",
                "PLAYER_HEAD",
                None,
                Some("{player}"),
                None,
                false,
            ),
            (
                "PLAYER_HEAD (%player_name%)",
                "PLAYER_HEAD",
                None,
                Some("%player_name%"),
                None,
                false,
            ),
            (
                "DIAMOND_SWORD !ENCHANTED",
                "DIAMOND_SWORD",
                None,
                None,
                None,
                true,
            ),
            (
                "DIAMOND_SWORD !enchanted",
                "DIAMOND_SWORD",
                None,
                None,
                None,
                true,
            ),
            (
                "LEATHER_CHESTPLATE {display:{color:3847138}}",
                "LEATHER_CHESTPLATE",
                None,
                None,
                Some("{display:{color:3847138}}"),
                false,
            ),
            (
                "PLAYER_HEAD (Notch) {CustomModelData:1}",
                "PLAYER_HEAD",
                None,
                Some("Notch"),
                Some("{CustomModelData:1}"),
                false,
            ),
            (
                "PLAYER_HEAD {CustomModelData:1} (Notch)",
                "PLAYER_HEAD",
                None,
                Some("Notch"),
                Some("{CustomModelData:1}"),
                false,
            ),
            (
                "STICK {components:{custom_name:'a (b) {c}'}}",
                "STICK",
                None,
                None,
                Some("{components:{custom_name:'a (b) {c}'}}"),
                false,
            ),
            (
                "STONE {a:{b:1}",
                "STONE",
                None,
                None,
                Some("{a:{b:1}"),
                false,
            ),
            ("STONE (unclosed", "STONE", None, None, None, false),
        ];
        for (input, material, data, head, nbt, enchanted) in cases {
            let s = parse_item(input);
            assert_eq!(s.material, material.replace("(unclosed", ""), "{input}");
            assert_eq!(s.data.as_deref(), data, "{input}");
            assert_eq!(s.head_value.as_deref(), head, "{input}");
            assert_eq!(s.nbt.as_deref(), nbt, "{input}");
            assert_eq!(s.enchanted, enchanted, "{input}");
        }
    }

    #[test]
    fn parse_item_never_panics_on_odd_input() {
        for input in [
            "",
            "{",
            "}",
            "(",
            ")",
            "}{",
            ")(",
            "{(}",
            "({)",
            "\u{e4}\u{1f600} (\u{e4}) {\u{e4}}",
            "{{{{{{",
            "((((",
            "STONE:",
            ":",
            "::3",
        ] {
            let _ = parse_item(input);
        }
    }

    #[test]
    fn entity_table() {
        let ok = |n: &str| parse_entity(n).unwrap();
        assert_eq!(ok("PIG").id, "minecraft:pig");
        assert_eq!(ok("pig").height, 0.9);
        assert_eq!(ok("minecraft:Axolotl").id, "minecraft:axolotl");
        assert_eq!(ok("MUSHROOM_COW").id, "minecraft:mooshroom");
        assert_eq!(ok("ENDERMAN").height, 2.9);
        for bad in [
            "",
            "  ",
            "unicorn",
            "PLAYER",
            "ITEM_FRAME",
            "minecraft:marker",
            "OAK_BOAT",
            "BAMBOO_RAFT",
            "PRIMED_TNT",
            "CHEST_BOAT",
        ] {
            assert!(parse_entity(bad).is_err(), "{bad}");
        }
        assert!(
            parse_entity("PLAYER")
                .unwrap_err()
                .contains("cannot be used")
        );
        assert!(parse_entity("unicorn").unwrap_err().contains("unknown"));
    }

    #[test]
    fn blacklist_matches_the_original_list() {
        for n in [
            "AREA_EFFECT_CLOUD",
            "BLOCK_DISPLAY",
            "CHEST_MINECART",
            "COMMAND_BLOCK_MINECART",
            "DRAGON_FIREBALL",
            "EVOKER_FANGS",
            "EXPERIENCE_ORB",
            "FALLING_BLOCK",
            "FIREBALL",
            "FIREWORK_ROCKET",
            "FISHING_BOBBER",
            "FURNACE_MINECART",
            "GLOW_ITEM_FRAME",
            "HOPPER_MINECART",
            "INTERACTION",
            "ITEM",
            "ITEM_DISPLAY",
            "ITEM_FRAME",
            "LEASH_KNOT",
            "LIGHTNING_BOLT",
            "MANNEQUIN",
            "MARKER",
            "MINECART",
            "PAINTING",
            "PLAYER",
            "SMALL_FIREBALL",
            "SPAWNER_MINECART",
            "TEXT_DISPLAY",
            "TNT_MINECART",
            "TNT",
            "WITHER_SKULL",
            "ACACIA_BOAT",
            "CHERRY_CHEST_BOAT",
            "PALE_OAK_BOAT",
            "SPRUCE_CHEST_BOAT",
        ] {
            assert!(is_blacklisted_entity(n), "{n}");
        }
        for n in [
            "COW",
            "ARMOR_STAND",
            "END_CRYSTAL",
            "WITHER",
            "SKELETON",
            "",
            "minecart_x",
        ] {
            assert!(!is_blacklisted_entity(n), "{n}");
        }
    }

    #[test]
    fn completion_lists() {
        let ents = allowed_entity_names();
        assert!(ents.contains(&"PIG".to_owned()));
        assert!(!ents.contains(&"PLAYER".to_owned()));
        assert!(!ents.contains(&"OAK_BOAT".to_owned()));
        assert!(ents.iter().all(|e| e == &e.to_uppercase()));
        let mats = material_names();
        assert!(mats.contains(&"PLAYER_HEAD".to_owned()));
        assert!(mats.len() > 1000);
    }

    #[test]
    fn default_heights() {
        let d = Defaults::default();
        assert_eq!(default_line_height("hello", &d), d.height_text);
        assert_eq!(default_line_height("#ICON: STONE", &d), d.height_icon);
        assert_eq!(default_line_height("#HEAD: STONE", &d), d.height_head);
        assert_eq!(
            default_line_height("#SMALLHEAD: STONE", &d),
            d.height_smallhead
        );
        assert!((default_line_height("#ENTITY: PIG", &d) - 0.9).abs() < 1e-6);
        assert_eq!(default_line_height("#ENTITY: ENDER_DRAGON", &d), 2.5);
        assert_eq!(default_line_height("#ENTITY: PLAYER", &d), d.height_text);
        assert_eq!(default_line_height("#ENTITY: nonsense", &d), d.height_text);
    }

    #[test]
    fn hand_token_inside_longer_content() {
        assert_eq!(
            replace_hand_token("&6Look: <HAND> end", "#ICON: STONE"),
            "&6Look: #ICON: STONE end"
        );
        assert_eq!(replace_hand_token("<HAND><HAND>", "x"), "xx");
    }
}
