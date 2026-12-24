//! Pure composition: a hologram page and a viewer's format context become the entity spawns, the
//! session record, text diffs and realign plans. No SDK, no backend: the engine passes an id
//! allocator (`ViewerBackend::next_entity_id`) and applies the result with [`super::apply`].
//!
//! Entities per page: one `text_display` per text line (billboard centre, background alpha 64,
//! line width, scale), one `minecraft:item` per `#ICON:` line, one `item_display` per
//! `#HEAD:`/`#SMALLHEAD:` line, one mob per `#ENTITY:` line and, when the page has click
//! actions, one `interaction` hitbox for the whole page (FEATURES 9.5, FEASIBILITY 1 row 7).

use std::collections::HashMap;
use std::hash::Hash;

use super::backend::{EntityId, EntityKind, EntitySpawn, Meta};
use super::options::{DEFAULT_BACKGROUND, RenderOptions, SMALLHEAD_SCALE, TextStyle};
use super::session::{LineEntity, ViewerSession};
use super::shape::{PageShape, Placement, page_shape};
use crate::model::animation::contains_animations;
use crate::model::{Hologram, Line, LineKind, PlayerId, Vec3};
use crate::text::content::{
    Content, ItemResolver, ItemSpec, ResolvedItem, is_blacklisted_entity, parse_content,
};
use crate::text::format::{FormatContext, Formatter, contains_placeholders};

/// Item used when an `#ICON:`/`#HEAD:` item cannot be resolved (FEATURES 5: fall back to stone).
pub const FALLBACK_ITEM: &str = "minecraft:stone";

/// Everything [`compose_page`] needs besides the hologram.
pub struct ComposeInput<'a, 'b> {
    /// Layout and style parameters.
    pub opts: &'a RenderOptions,
    /// The text pipeline (replacements, placeholders, animations, colours).
    pub formatter: &'a Formatter<'b>,
    /// The viewer, page numbers and tick; the flags are those of hologram and page.
    pub ctx: &'a FormatContext,
    /// Item resolution for content lines.
    pub items: &'a dyn ItemResolver,
    /// Whether the viewer sees a line (line permission).
    pub line_visible: &'a dyn Fn(usize, &Line) -> bool,
    /// Spawn a hitbox even when the page has no actions.
    pub force_hitbox: bool,
}

/// What the engine needs to know about a composed text line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineInfo {
    /// Line index on the page.
    pub line: usize,
    /// The line has placeholders (refresh every update interval).
    pub dynamic_placeholders: bool,
    /// The line has animation tags (refresh every tick).
    pub dynamic_animations: bool,
}

/// The result of composing one page for one viewer.
#[derive(Debug, Clone, PartialEq)]
pub struct Composed {
    /// Spawns in order (lines, then the hitbox).
    pub spawns: Vec<EntitySpawn>,
    /// The session to record after the spawns succeeded.
    pub session: ViewerSession,
    /// Refresh information per text line.
    pub info: Vec<LineInfo>,
    /// Problems to log once (unknown items and entities).
    pub warnings: Vec<String>,
}

/// Whether text in `&` syntax shows nothing (only colour codes and spaces).
#[must_use]
pub fn is_blank(legacy: &str) -> bool {
    let b = legacy.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'&' {
            if b.get(i + 1) == Some(&b'#')
                && b.len() >= i + 8
                && b[i + 2..i + 8].iter().all(u8::is_ascii_hexdigit)
            {
                i += 8;
                continue;
            }
            if b.get(i + 1)
                .is_some_and(|c| matches!(c.to_ascii_lowercase(), b'0'..=b'9' | b'a'..=b'f' | b'k'..=b'o' | b'r' | b'x' | b'u'))
            {
                i += 2;
                continue;
            }
        }
        // Not a code: look at the character.
        let Some(ch) = legacy[i..].chars().next() else {
            break;
        };
        if !ch.is_whitespace() {
            return false;
        }
        i += ch.len_utf8();
    }
    true
}

/// Metadata for the blank/non-blank state of a text display: a blank line gets no background so
/// an empty line shows nothing; a non-blank one gets its background and flags back.
#[must_use]
pub fn blank_state_metas(style: &TextStyle, blank: bool) -> Vec<Meta> {
    let flags = style.flags();
    if blank {
        vec![
            Meta::Background(0),
            Meta::TextFlags(flags & !super::options::text_flag::DEFAULT_BACKGROUND),
        ]
    } else {
        vec![
            Meta::Background(style.background_argb().unwrap_or(DEFAULT_BACKGROUND)),
            Meta::TextFlags(flags),
        ]
    }
}

/// Initial metadata of a text line. Values equal to the vanilla default are left out.
#[must_use]
pub fn text_spawn_metas(opts: &RenderOptions, legacy: &str) -> Vec<Meta> {
    let s = &opts.text;
    let blank = is_blank(legacy);
    let mut m = vec![Meta::Text(legacy.to_owned())];
    if s.billboard != 0 {
        m.push(Meta::Billboard(s.billboard));
    }
    if blank {
        m.extend(blank_state_metas(s, true));
    } else {
        if s.background_argb().is_some_and(|c| c != DEFAULT_BACKGROUND) {
            m.push(Meta::Background(
                s.background_argb().unwrap_or(DEFAULT_BACKGROUND),
            ));
        }
        if s.flags() != 0 {
            m.push(Meta::TextFlags(s.flags()));
        }
    }
    if s.line_width != 200 {
        m.push(Meta::LineWidth(s.line_width));
    }
    if s.opacity != 255 {
        m.push(Meta::TextOpacity(s.opacity));
    }
    if s.scale != [1.0; 3] {
        m.push(Meta::Scale(s.scale));
    }
    if let Some(b) = s.brightness {
        m.push(Meta::Brightness(Some(b)));
    }
    if let Some(r) = s.view_range {
        m.push(Meta::ViewRange(r));
    }
    if opts.teleport_duration > 0 {
        m.push(Meta::TeleportDuration(opts.teleport_duration));
    }
    m
}

/// The namespaced entity type of an `#ENTITY:` line, `None` for empty, malformed or blacklisted
/// names.
#[must_use]
pub fn entity_type_id(name: &str) -> Option<String> {
    let n = name.trim().to_ascii_lowercase().replace([' ', '-'], "_");
    if n.is_empty() || is_blacklisted_entity(&n) {
        return None;
    }
    let full = if n.contains(':') {
        n
    } else {
        format!("minecraft:{n}")
    };
    let ok = full.bytes().all(|b| {
        b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b':' | b'.' | b'/')
    });
    let (ns, path) = full.split_once(':')?;
    if !ok || ns.is_empty() || path.is_empty() || path.contains(':') {
        return None;
    }
    if ns == "minecraft" {
        // Found live: `#ENTITY: CHEST` (no such entity) was sent as `minecraft:chest`, the host
        // refused the spawn and the page was spawned and rolled back on every visibility pass.
        // Only types of the vanilla list are spawned, and aliases (`PIG_ZOMBIE`) resolve.
        return crate::text::content::names::entity_id(path).map(|id| format!("minecraft:{id}"));
    }
    Some(full)
}

fn item_metas(item: &ResolvedItem) -> Meta {
    Meta::Item {
        id: item.id.clone(),
        components: item.components.clone(),
    }
}

fn resolve_item(
    spec: &ItemSpec,
    items: &dyn ItemResolver,
    viewer: &str,
    line: usize,
    warnings: &mut Vec<String>,
) -> ResolvedItem {
    match items.resolve(spec, Some(viewer)) {
        Ok(i) => i,
        Err(e) => {
            warnings.push(format!("line {}: {e}; showing stone", line + 1));
            ResolvedItem {
                id: FALLBACK_ITEM.to_owned(),
                components: Vec::new(),
            }
        }
    }
}

fn spawn_of(id: EntityId, kind: EntityKind, p: Placement, meta: Vec<Meta>) -> EntitySpawn {
    EntitySpawn {
        id,
        kind,
        pos: p.pos(),
        yaw: p.yaw,
        pitch: p.pitch,
        meta,
    }
}

/// The metadata of a hitbox for a shape.
#[must_use]
pub fn hitbox_meta(width: f32, height: f32) -> Meta {
    Meta::InteractionSize {
        width,
        height,
        response: true,
    }
}

/// Composes one page of a hologram for one viewer. `None` when the page does not exist.
///
/// Hidden lines (no permission) keep their slot and get no entity. Entity ids come from `alloc`
/// in the order lines then hitbox, so ids of one page are consecutive and unique.
pub fn compose_page(
    h: &Hologram,
    page_index: usize,
    input: &ComposeInput<'_, '_>,
    alloc: &mut dyn FnMut() -> EntityId,
) -> Option<Composed> {
    let page = h.pages.get(page_index)?;
    let opts = input.opts;
    let with_hitbox = input.force_hitbox || page.has_actions();
    let shape = page_shape(h, page, opts, input.line_visible, with_hitbox);
    let mut out = Composed {
        spawns: Vec::new(),
        session: ViewerSession {
            page: page_index,
            ..ViewerSession::default()
        },
        info: Vec::new(),
        warnings: Vec::new(),
    };
    for (i, (line, sl)) in page.lines.iter().zip(&shape.lines).enumerate() {
        if !sl.visible {
            continue;
        }
        match parse_content(&line.content) {
            Content::Text(_) => {
                let mut ctx = input.ctx.clone();
                for f in line.flags.iter() {
                    ctx.flags.insert(f);
                }
                let f = input.formatter.format(&line.content, &ctx);
                let id = alloc();
                out.spawns.push(spawn_of(
                    id,
                    EntityKind::TextDisplay,
                    sl.place,
                    text_spawn_metas(opts, &f.legacy),
                ));
                out.session.lines.push(LineEntity {
                    line: i,
                    id,
                    last_text: Some(f.legacy),
                });
                out.info.push(LineInfo {
                    line: i,
                    dynamic_placeholders: f.dynamic_placeholders,
                    dynamic_animations: f.dynamic_animations,
                });
            }
            Content::Icon(spec) => {
                let item = resolve_item(
                    &spec,
                    input.items,
                    &input.ctx.player_name,
                    i,
                    &mut out.warnings,
                );
                let id = alloc();
                out.spawns.push(spawn_of(
                    id,
                    EntityKind::Item,
                    sl.place,
                    vec![item_metas(&item), Meta::NoGravity(true), Meta::Silent(true)],
                ));
                out.session.lines.push(LineEntity {
                    line: i,
                    id,
                    last_text: None,
                });
            }
            c @ (Content::Head(_) | Content::SmallHead(_)) => {
                let (spec, small) = match c {
                    Content::Head(s) => (s, false),
                    Content::SmallHead(s) => (s, true),
                    _ => continue,
                };
                let item = resolve_item(
                    &spec,
                    input.items,
                    &input.ctx.player_name,
                    i,
                    &mut out.warnings,
                );
                let scale = if small { SMALLHEAD_SCALE } else { 1.0 };
                let id = alloc();
                let mut meta = vec![
                    item_metas(&item),
                    Meta::ItemContext(super::options::CONTEXT_HEAD),
                    Meta::Billboard(0),
                ];
                if small {
                    meta.push(Meta::Scale([scale; 3]));
                }
                out.spawns
                    .push(spawn_of(id, EntityKind::ItemDisplay, sl.place, meta));
                out.session.lines.push(LineEntity {
                    line: i,
                    id,
                    last_text: None,
                });
            }
            Content::Entity(name) => match entity_type_id(&name) {
                Some(kind) => {
                    let id = alloc();
                    out.spawns.push(spawn_of(
                        id,
                        EntityKind::Mob(kind),
                        sl.place,
                        vec![Meta::Silent(true), Meta::NoGravity(true)],
                    ));
                    out.session.lines.push(LineEntity {
                        line: i,
                        id,
                        last_text: None,
                    });
                }
                None => out
                    .warnings
                    .push(format!("line {}: unsupported entity `{name}`", i + 1)),
            },
        }
    }
    if let Some(hb) = &shape.hitbox {
        let id = alloc();
        out.spawns.push(spawn_of(
            id,
            EntityKind::Interaction,
            hb.place,
            vec![hitbox_meta(hb.width, hb.height)],
        ));
        out.session.hitbox = Some(id);
    }
    out.session.shape = Some(shape);
    Some(out)
}

/// One text change to send.
#[derive(Debug, Clone, PartialEq)]
pub struct TextUpdate {
    /// The entity.
    pub id: EntityId,
    /// Line index on the page.
    pub line: usize,
    /// The metadata to send.
    pub meta: Vec<Meta>,
}

/// Diffs one text line: `Some` when `new` differs from the text last sent; the entity's
/// `last_text` is updated.
pub fn diff_text(entity: &mut LineEntity, new: &str, opts: &RenderOptions) -> Option<TextUpdate> {
    let old = entity.last_text.as_deref()?;
    if old == new {
        return None;
    }
    let mut meta = vec![Meta::Text(new.to_owned())];
    let (was, is) = (is_blank(old), is_blank(new));
    if was != is {
        meta.extend(blank_state_metas(&opts.text, is));
    }
    entity.last_text = Some(new.to_owned());
    Some(TextUpdate {
        id: entity.id,
        line: entity.line,
        meta,
    })
}

/// Whether a stored line needs periodic refresh (placeholders or animation tags).
#[must_use]
pub fn is_dynamic(content: &str) -> bool {
    contains_placeholders(content) || contains_animations(content)
}

/// Re-formats the text lines of the viewer's page and returns one update per changed line.
/// With `dynamic_only` only lines with placeholders or animations are formatted (the cheap
/// per-tick path).
pub fn refresh_texts(
    session: &mut ViewerSession,
    h: &Hologram,
    input: &ComposeInput<'_, '_>,
    dynamic_only: bool,
) -> Vec<TextUpdate> {
    let Some(page) = h.pages.get(session.page) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for le in &mut session.lines {
        if le.last_text.is_none() {
            continue;
        }
        let Some(line) = page.lines.get(le.line) else {
            continue;
        };
        if dynamic_only && !is_dynamic(&line.content) {
            continue;
        }
        let mut ctx = input.ctx.clone();
        for f in line.flags.iter() {
            ctx.flags.insert(f);
        }
        let f = input.formatter.format(&line.content, &ctx);
        if let Some(u) = diff_text(le, &f.legacy, input.opts) {
            out.push(u);
        }
    }
    out
}

/// One entity to move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Move {
    /// The entity.
    pub id: EntityId,
    /// New position.
    pub pos: Vec3,
    /// New yaw.
    pub yaw: f32,
    /// New pitch.
    pub pitch: f32,
}

/// Changes to apply to an existing page after an edit.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Adjust {
    /// Entities to teleport.
    pub moves: Vec<Move>,
    /// Metadata changes (hitbox size).
    pub updates: Vec<(EntityId, Vec<Meta>)>,
}

impl Adjust {
    /// Whether nothing changed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.moves.is_empty() && self.updates.is_empty()
    }
}

/// What to do after an edit of the hologram.
#[derive(Debug, Clone, PartialEq)]
pub enum Realign {
    /// The set of entities changed: remove them and compose the page again.
    Respawn,
    /// Same entities: teleport and resize them (possibly nothing).
    Adjust(Adjust),
}

/// Compares the stored shape of the session with the shape the hologram has now and plans the
/// minimal change; the session's shape is replaced when the result is [`Realign::Adjust`].
pub fn plan_realign(session: &mut ViewerSession, new: PageShape) -> Realign {
    let Some(old) = session.shape.as_ref() else {
        return Realign::Respawn;
    };
    if !old.same_structure(&new) {
        return Realign::Respawn;
    }
    let mut adj = Adjust::default();
    for le in &session.lines {
        let (Some(o), Some(n)) = (old.lines.get(le.line), new.lines.get(le.line)) else {
            return Realign::Respawn;
        };
        if o.place != n.place {
            adj.moves.push(Move {
                id: le.id,
                pos: n.place.pos(),
                yaw: n.place.yaw,
                pitch: n.place.pitch,
            });
        }
    }
    if let (Some(id), Some(o), Some(n)) = (session.hitbox, old.hitbox, new.hitbox) {
        if o.place != n.place {
            adj.moves.push(Move {
                id,
                pos: n.place.pos(),
                yaw: n.place.yaw,
                pitch: n.place.pitch,
            });
        }
        if (o.width, o.height) != (n.width, n.height) {
            adj.updates.push((id, vec![hitbox_meta(n.width, n.height)]));
        }
    }
    session.shape = Some(new);
    Realign::Adjust(adj)
}

/// Groups viewers with identical values, keeping the first-seen order of the keys. The engine
/// uses it to send one encoded packet to every viewer of the same rendered text.
#[must_use]
pub fn group_identical<K: Eq + Hash + Clone>(
    items: impl IntoIterator<Item = (PlayerId, K)>,
) -> Vec<(K, Vec<PlayerId>)> {
    let mut index: HashMap<K, usize> = HashMap::new();
    let mut out: Vec<(K, Vec<PlayerId>)> = Vec::new();
    for (viewer, key) in items {
        match index.get(&key) {
            Some(i) => out[*i].1.push(viewer),
            None => {
                index.insert(key.clone(), out.len());
                out.push((key, vec![viewer]));
            }
        }
    }
    out
}

/// The kind of the entity of a stored line, for callers that need to tell text from content.
#[must_use]
pub fn line_kind(line: &Line) -> LineKind {
    line.kind()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Defaults;
    use crate::model::animation::NoAnimations;
    use crate::model::{Action, ClickType, Facing, FlagSet, Location};
    use crate::text::content::NoItems;
    use crate::text::format::{HexColors, NoPlaceholders};
    use std::collections::BTreeMap;

    struct Items;
    impl ItemResolver for Items {
        fn resolve(&self, spec: &ItemSpec, _: Option<&str>) -> Result<ResolvedItem, String> {
            if spec.material == "BAD" {
                Err("unknown material `BAD`".into())
            } else {
                Ok(ResolvedItem {
                    id: format!("minecraft:{}", spec.material.to_ascii_lowercase()),
                    components: vec![("minecraft:custom_model_data".into(), "1".into())],
                })
            }
        }
    }

    fn holo(lines: &[&str]) -> Hologram {
        let d = Defaults::default();
        let mut h = Hologram::new("t", Location::new("w", 0.0, 64.0, 0.0), &d);
        h.pages[0].lines = lines.iter().map(|c| Line::new(*c, &d)).collect();
        h
    }

    fn ctx() -> FormatContext {
        FormatContext {
            viewer: None,
            player_name: "Steve".into(),
            page: 1,
            pages: 1,
            flags: FlagSet::empty(),
            tick: 0,
        }
    }

    fn compose(h: &Hologram, opts: &RenderOptions, force: bool) -> Composed {
        let f = Formatter {
            replacements: &[],
            placeholders: &NoPlaceholders,
            animations: &NoAnimations,
            colors: &HexColors,
            placeholders_in_animations: false,
        };
        let c = ctx();
        let vis = |_: usize, _: &Line| true;
        let input = ComposeInput {
            opts,
            formatter: &f,
            ctx: &c,
            items: &Items,
            line_visible: &vis,
            force_hitbox: force,
        };
        let mut next = 100;
        compose_page(h, 0, &input, &mut || {
            next += 1;
            next
        })
        .expect("page")
    }

    fn with_click(h: &mut Hologram) {
        let mut m = BTreeMap::new();
        m.insert(ClickType::Left, vec![Action::Message("hi".into())]);
        h.pages[0].actions = m;
    }

    #[test]
    fn three_lines_make_three_text_spawns_at_the_layout_offsets() {
        let h = holo(&["one", "two", "three"]);
        let c = compose(&h, &RenderOptions::default(), false);
        assert_eq!(c.spawns.len(), 3);
        for (i, s) in c.spawns.iter().enumerate() {
            assert_eq!(s.kind, EntityKind::TextDisplay);
            assert!((s.pos.y - (64.0 - 0.3 * (i as f64 + 1.0))).abs() < 1e-9);
            assert_eq!(s.id, 101 + i as i32);
        }
        assert_eq!(c.session.lines.len(), 3);
        assert_eq!(c.session.hitbox, None);
        assert_eq!(c.session.lines[1].last_text.as_deref(), Some("two"));
    }

    #[test]
    fn with_click_actions_a_hitbox_follows_the_lines() {
        let mut h = holo(&["one", "two", "three"]);
        with_click(&mut h);
        let c = compose(&h, &RenderOptions::default(), false);
        assert_eq!(c.spawns.len(), 4);
        let hb = &c.spawns[3];
        assert_eq!(hb.kind, EntityKind::Interaction);
        assert_eq!(c.session.hitbox, Some(hb.id));
        assert!((hb.pos.y - (64.0 - 0.9)).abs() < 1e-9);
        match &hb.meta[0] {
            Meta::InteractionSize {
                width,
                height,
                response,
            } => {
                assert!((width - 1.2).abs() < 1e-6);
                assert!((height - 0.9).abs() < 1e-5);
                assert!(response);
            }
            m => panic!("{m:?}"),
        }
        // Ids are unique.
        let mut ids: Vec<_> = c.spawns.iter().map(|s| s.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 4);
    }

    #[test]
    fn forced_hitbox_without_actions() {
        let h = holo(&["one"]);
        assert_eq!(compose(&h, &RenderOptions::default(), true).spawns.len(), 2);
    }

    #[test]
    fn text_metas_carry_the_style() {
        let h = holo(&["&6Hello"]);
        let c = compose(&h, &RenderOptions::default(), false);
        let m = &c.spawns[0].meta;
        assert_eq!(m[0], Meta::Text("&6Hello".into()));
        assert!(m.contains(&Meta::Billboard(3)));
        assert!(m.contains(&Meta::LineWidth(2048)));
        // Defaults equal to vanilla are not sent.
        assert!(
            !m.iter()
                .any(|x| matches!(x, Meta::Background(_) | Meta::TextFlags(_) | Meta::Scale(_)))
        );
    }

    #[test]
    fn custom_style_is_sent() {
        let o = RenderOptions {
            text: TextStyle {
                background: crate::render::options::Background::Argb(0x80ff_0000_u32 as i32),
                shadow: true,
                alignment: crate::render::options::Alignment::Left,
                opacity: 200,
                scale: [2.0, 2.0, 2.0],
                brightness: Some((15, 15)),
                view_range: Some(2.0),
                ..TextStyle::default()
            },
            teleport_duration: 3,
            ..RenderOptions::default()
        };
        let m = text_spawn_metas(&o, "x");
        assert!(m.contains(&Meta::Background(0x80ff_0000_u32 as i32)));
        assert!(m.contains(&Meta::TextFlags(9)));
        assert!(m.contains(&Meta::TextOpacity(200)));
        assert!(m.contains(&Meta::Scale([2.0; 3])));
        assert!(m.contains(&Meta::Brightness(Some((15, 15)))));
        assert!(m.contains(&Meta::ViewRange(2.0)));
        assert!(m.contains(&Meta::TeleportDuration(3)));
    }

    #[test]
    fn blank_lines_have_no_background() {
        for t in ["", " ", "&a", "&#ff8800 ", "&r&l  ", "&x&f&f&0&0&0&0"] {
            assert!(is_blank(t), "{t:?}");
            let m = text_spawn_metas(&RenderOptions::default(), t);
            assert!(m.contains(&Meta::Background(0)), "{t:?}");
        }
        for t in ["a", "&aa", "&", "&z", "&#ff880", "é"] {
            assert!(!is_blank(t), "{t:?}");
        }
    }

    #[test]
    fn client_default_background_flag_is_cleared_for_blank_lines() {
        let mut o = RenderOptions::default();
        o.text.background = crate::render::options::Background::ClientDefault;
        let m = text_spawn_metas(&o, "");
        assert!(m.contains(&Meta::TextFlags(0)));
        assert!(m.contains(&Meta::Background(0)));
        let m = text_spawn_metas(&o, "x");
        assert!(m.contains(&Meta::TextFlags(4)));
    }

    #[test]
    fn content_lines_use_their_entity_kinds() {
        let h = holo(&[
            "#ICON: STONE",
            "#HEAD: DIRT",
            "#SMALLHEAD: GRASS_BLOCK",
            "#ENTITY: Cow",
        ]);
        let c = compose(&h, &RenderOptions::default(), false);
        let kinds: Vec<_> = c.spawns.iter().map(|s| s.kind.clone()).collect();
        assert_eq!(
            kinds,
            vec![
                EntityKind::Item,
                EntityKind::ItemDisplay,
                EntityKind::ItemDisplay,
                EntityKind::Mob("minecraft:cow".into())
            ]
        );
        assert!(c.spawns[0].meta.contains(&Meta::NoGravity(true)));
        assert!(c.spawns[1].meta.contains(&Meta::ItemContext(5)));
        assert!(!c.spawns[1].meta.iter().any(|m| matches!(m, Meta::Scale(_))));
        assert!(c.spawns[2].meta.contains(&Meta::Scale([0.6; 3])));
        assert!(c.session.lines.iter().all(|l| l.last_text.is_none()));
    }

    #[test]
    fn unknown_items_fall_back_to_stone_with_a_warning() {
        let h = holo(&["#ICON: BAD"]);
        let c = compose(&h, &RenderOptions::default(), false);
        assert_eq!(c.warnings.len(), 1);
        assert!(matches!(&c.spawns[0].meta[0], Meta::Item { id, .. } if id == FALLBACK_ITEM));
    }

    #[test]
    fn blacklisted_entities_are_skipped_with_a_warning() {
        let h = holo(&["#ENTITY: item_frame", "text"]);
        let c = compose(&h, &RenderOptions::default(), false);
        assert_eq!(c.spawns.len(), 1);
        assert_eq!(c.warnings.len(), 1);
        // The skipped line keeps its slot: the text sits below it.
        assert!((c.spawns[0].pos.y - (64.0 - 0.3 - 0.3)).abs() < 1e-9);
        assert_eq!(c.session.lines[0].line, 1);
    }

    #[test]
    fn hidden_lines_keep_their_slot() {
        let h = holo(&["a", "b", "c"]);
        let f = Formatter {
            replacements: &[],
            placeholders: &NoPlaceholders,
            animations: &NoAnimations,
            colors: &HexColors,
            placeholders_in_animations: false,
        };
        let c = ctx();
        let vis = |i: usize, _: &Line| i != 1;
        let o = RenderOptions::default();
        let input = ComposeInput {
            opts: &o,
            formatter: &f,
            ctx: &c,
            items: &NoItems,
            line_visible: &vis,
            force_hitbox: false,
        };
        let mut n = 0;
        let out = compose_page(&h, 0, &input, &mut || {
            n += 1;
            n
        })
        .expect("page");
        assert_eq!(out.spawns.len(), 2);
        assert!((out.spawns[1].pos.y - (64.0 - 0.9)).abs() < 1e-9);
    }

    #[test]
    fn missing_page_and_empty_page() {
        let h = holo(&[]);
        let f = Formatter {
            replacements: &[],
            placeholders: &NoPlaceholders,
            animations: &NoAnimations,
            colors: &HexColors,
            placeholders_in_animations: false,
        };
        let c = ctx();
        let vis = |_: usize, _: &Line| true;
        let o = RenderOptions::default();
        let input = ComposeInput {
            opts: &o,
            formatter: &f,
            ctx: &c,
            items: &NoItems,
            line_visible: &vis,
            force_hitbox: true,
        };
        assert!(compose_page(&h, 3, &input, &mut || 1).is_none());
        let out = compose_page(&h, 0, &input, &mut || 1).expect("page");
        assert!(out.spawns.is_empty() && out.session.hitbox.is_none());
    }

    #[test]
    fn entity_names() {
        assert_eq!(entity_type_id("Cow").as_deref(), Some("minecraft:cow"));
        assert_eq!(
            entity_type_id("IRON-GOLEM").as_deref(),
            Some("minecraft:iron_golem")
        );
        assert_eq!(
            entity_type_id("minecraft:Zombie").as_deref(),
            Some("minecraft:zombie")
        );
        assert_eq!(entity_type_id("mod:thing").as_deref(), Some("mod:thing"));
        assert_eq!(
            entity_type_id("PIG_ZOMBIE").as_deref(),
            Some("minecraft:zombified_piglin")
        );
        for bad in [
            "chest",
            "minecraft:not_an_entity",
            "",
            "  ",
            "item_frame",
            "PLAYER",
            "interaction",
            "a b!",
            ":x",
            "x:",
            "ünï",
        ] {
            assert_eq!(entity_type_id(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn changing_one_line_yields_exactly_one_update() {
        let mut h = holo(&["a", "b", "c"]);
        let mut c = compose(&h, &RenderOptions::default(), false);
        h.pages[0].lines[1].content = "B2".into();
        let f = Formatter {
            replacements: &[],
            placeholders: &NoPlaceholders,
            animations: &NoAnimations,
            colors: &HexColors,
            placeholders_in_animations: false,
        };
        let cx = ctx();
        let vis = |_: usize, _: &Line| true;
        let o = RenderOptions::default();
        let input = ComposeInput {
            opts: &o,
            formatter: &f,
            ctx: &cx,
            items: &NoItems,
            line_visible: &vis,
            force_hitbox: false,
        };
        let ups = refresh_texts(&mut c.session, &h, &input, false);
        assert_eq!(ups.len(), 1);
        assert_eq!(ups[0].line, 1);
        assert_eq!(ups[0].meta, vec![Meta::Text("B2".into())]);
        assert_eq!(c.session.lines[1].last_text.as_deref(), Some("B2"));
        // Nothing changed now.
        assert!(refresh_texts(&mut c.session, &h, &input, false).is_empty());
    }

    #[test]
    fn dynamic_only_skips_static_lines() {
        let mut h = holo(&["static", "hi {player}"]);
        let mut c = compose(&h, &RenderOptions::default(), false);
        h.pages[0].lines[0].content = "changed".into();
        let f = Formatter {
            replacements: &[],
            placeholders: &NoPlaceholders,
            animations: &NoAnimations,
            colors: &HexColors,
            placeholders_in_animations: false,
        };
        let mut cx = ctx();
        cx.player_name = "Alex".into();
        let vis = |_: usize, _: &Line| true;
        let o = RenderOptions::default();
        let input = ComposeInput {
            opts: &o,
            formatter: &f,
            ctx: &cx,
            items: &NoItems,
            line_visible: &vis,
            force_hitbox: false,
        };
        let ups = refresh_texts(&mut c.session, &h, &input, true);
        assert_eq!(ups.len(), 1);
        assert_eq!(ups[0].meta, vec![Meta::Text("hi Alex".into())]);
    }

    #[test]
    fn blank_transitions_restore_the_background() {
        let o = RenderOptions::default();
        let mut le = LineEntity {
            line: 0,
            id: 1,
            last_text: Some("x".into()),
        };
        let u = diff_text(&mut le, "", &o).expect("update");
        assert_eq!(u.meta[0], Meta::Text(String::new()));
        assert!(u.meta.contains(&Meta::Background(0)));
        let u = diff_text(&mut le, "y", &o).expect("update");
        assert!(u.meta.contains(&Meta::Background(DEFAULT_BACKGROUND)));
        assert!(u.meta.contains(&Meta::TextFlags(0)));
        let u = diff_text(&mut le, "z", &o).expect("update");
        assert_eq!(u.meta.len(), 1);
        assert!(diff_text(&mut le, "z", &o).is_none());
    }

    #[test]
    fn content_lines_are_never_text_diffed() {
        let mut le = LineEntity {
            line: 0,
            id: 1,
            last_text: None,
        };
        assert!(diff_text(&mut le, "x", &RenderOptions::default()).is_none());
    }

    #[test]
    fn realign_teleports_after_a_move() {
        let mut h = holo(&["a", "b"]);
        with_click(&mut h);
        let o = RenderOptions::default();
        let mut c = compose(&h, &o, false);
        h.location.x = 10.0;
        let shape = page_shape(&h, &h.pages[0], &o, &|_, _| true, true);
        match plan_realign(&mut c.session, shape) {
            Realign::Adjust(a) => {
                assert_eq!(a.moves.len(), 3);
                assert!(a.moves.iter().all(|m| m.pos.x == 10.0));
                assert!(a.updates.is_empty());
            }
            r => panic!("{r:?}"),
        }
        // Applying again changes nothing.
        let shape = page_shape(&h, &h.pages[0], &o, &|_, _| true, true);
        assert!(matches!(plan_realign(&mut c.session, shape), Realign::Adjust(a) if a.is_empty()));
    }

    #[test]
    fn realign_after_height_change_moves_lower_lines_and_resizes_the_hitbox() {
        let mut h = holo(&["a", "b"]);
        with_click(&mut h);
        let o = RenderOptions::default();
        let mut c = compose(&h, &o, false);
        h.pages[0].lines[0].height = 0.6;
        let shape = page_shape(&h, &h.pages[0], &o, &|_, _| true, true);
        let Realign::Adjust(a) = plan_realign(&mut c.session, shape) else {
            panic!()
        };
        // Line 0 stays at its slot top but its bottom changed: the text moves down; so does line 1.
        assert_eq!(a.moves.len(), 3);
        assert_eq!(a.updates.len(), 1);
    }

    #[test]
    fn realign_toggling_down_origin_moves_everything() {
        let mut h = holo(&["a", "b", "c"]);
        let o = RenderOptions::default();
        let mut c = compose(&h, &o, false);
        h.down_origin = true;
        let shape = page_shape(&h, &h.pages[0], &o, &|_, _| true, false);
        let Realign::Adjust(a) = plan_realign(&mut c.session, shape) else {
            panic!()
        };
        assert_eq!(a.moves.len(), 3);
        // Mirrored: the old first line (top) is now the highest.
        assert!(a.moves[0].pos.y > a.moves[2].pos.y);
    }

    #[test]
    fn realign_respawns_on_structure_changes() {
        let mut h = holo(&["a", "b"]);
        let o = RenderOptions::default();
        let mut c = compose(&h, &o, false);
        h.pages[0].lines.push(Line::new("c", &Defaults::default()));
        let shape = page_shape(&h, &h.pages[0], &o, &|_, _| true, false);
        assert_eq!(plan_realign(&mut c.session, shape), Realign::Respawn);
        let mut empty = ViewerSession::default();
        let shape = page_shape(&h, &h.pages[0], &o, &|_, _| true, false);
        assert_eq!(plan_realign(&mut empty, shape), Realign::Respawn);
    }

    #[test]
    fn facing_change_rotates_head_lines_only() {
        let mut h = holo(&["a", "#HEAD: STONE"]);
        let o = RenderOptions::default();
        let mut c = compose(&h, &o, false);
        h.facing = Facing::NORTH;
        let shape = page_shape(&h, &h.pages[0], &o, &|_, _| true, false);
        let Realign::Adjust(a) = plan_realign(&mut c.session, shape) else {
            panic!()
        };
        assert_eq!(a.moves.len(), 1);
        assert_eq!(a.moves[0].yaw, 180.0);
    }

    #[test]
    fn grouping_keeps_order() {
        let g = group_identical([
            (PlayerId(1), "a".to_owned()),
            (PlayerId(2), "b".to_owned()),
            (PlayerId(3), "a".to_owned()),
        ]);
        assert_eq!(g.len(), 2);
        assert_eq!(g[0], ("a".to_owned(), vec![PlayerId(1), PlayerId(3)]));
        assert_eq!(g[1].1, vec![PlayerId(2)]);
        assert!(group_identical(Vec::<(PlayerId, u8)>::new()).is_empty());
    }

    #[test]
    fn huge_and_unicode_lines_compose() {
        let big = "ä".repeat(100_000);
        let h = holo(&[big.as_str(), "日本語 &#ff8800テスト"]);
        let c = compose(&h, &RenderOptions::default(), false);
        assert_eq!(c.spawns.len(), 2);
    }

    #[test]
    fn line_kind_helper() {
        assert_eq!(
            line_kind(&Line::new("#ICON: X", &Defaults::default())),
            LineKind::Icon
        );
    }
}
