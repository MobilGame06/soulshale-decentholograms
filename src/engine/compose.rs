//! Turning one page of a hologram into entities for one viewer.
//!
//! [`PageComposer`] is the seam between the engine (who sees what, when) and the renderer (what
//! a page looks like). The engine only depends on the trait; [`BasicComposer`] is the engine's
//! built-in implementation: one text display per text line placed with [`layout`] and one
//! interaction hitbox when the page has click actions. Content lines (`#ICON`, `#HEAD`,
//! `#SMALLHEAD`, `#ENTITY`) are drawn as text displays of their content until the content
//! work packages replace the composer through [`super::control::Engine::set_composer`].
//!
//! Composing is pure: entity ids are assigned by the engine when it spawns (`EntitySpawn::id`
//! is 0 here), and the text of a line is rendered per viewer through the formatter pipeline.

use std::sync::Arc;

use super::visibility::PermissionCheck;
use crate::model::animation::{FrameSource, contains_animations};
use crate::model::{Flag, FlagSet, Hologram, Line, PlayerId, Vec3};
use crate::plugin::Core;
use crate::render::backend::{EntityKind, EntitySpawn, Meta};
use crate::render::layout;
use crate::runtime::Slot;
use crate::text::format::{
    ColorPass, FormatContext, Formatter, PlaceholderResolver, contains_placeholders,
};

/// Width of the click hitbox in blocks.
pub const HITBOX_WIDTH: f64 = 1.2;
/// Minimum height of the click hitbox in blocks.
pub const HITBOX_MIN_HEIGHT: f64 = 0.5;
/// Default text background: ARGB with alpha 64.
pub const DEFAULT_BACKGROUND: i32 = 0x4000_0000;
/// Line width in pixels; wide enough that lines are not wrapped.
pub const LINE_WIDTH: i32 = 1000;

/// What the composer needs to render one page for one viewer.
pub struct ComposeInput<'a> {
    /// The hologram.
    pub hologram: &'a Hologram,
    /// The page index (0-based; must exist).
    pub page: usize,
    /// The viewer.
    pub viewer: PlayerId,
    /// The viewer's name (`{player}`).
    pub viewer_name: &'a str,
    /// The animation clock.
    pub tick: u64,
    /// Permission checks for line permissions.
    pub perms: &'a dyn PermissionCheck,
}

/// One composed entity of a line.
#[derive(Debug, Clone, PartialEq)]
pub struct ComposedEntity {
    /// The line index on the page.
    pub line: usize,
    /// The entity to spawn (`id` is assigned by the engine).
    pub spawn: EntitySpawn,
    /// The text of the entity, when it is a text entity (`None` for static content).
    pub text: Option<String>,
}

/// A composed page.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Composed {
    /// Line entities in line order.
    pub entities: Vec<ComposedEntity>,
    /// The click hitbox, spawned after the lines.
    pub hitbox: Option<EntitySpawn>,
}

impl Composed {
    /// Every entity to spawn: the lines, then the hitbox.
    #[must_use]
    pub fn spawns(&self) -> Vec<EntitySpawn> {
        self.entities
            .iter()
            .map(|e| e.spawn.clone())
            .chain(self.hitbox.clone())
            .collect()
    }
}

/// Renders pages. Implementations are pure and must not call the SDK except through the
/// formatter's placeholder resolver.
pub trait PageComposer: Send + Sync {
    /// Composes a page for a viewer.
    fn compose(&self, input: &ComposeInput<'_>) -> Composed;

    /// The current text of one line, or `None` when the line has no text entity.
    fn render_text(&self, input: &ComposeInput<'_>, line: usize) -> Option<String>;

    /// The metadata that turns a text entity showing `old` into one showing `new`.
    fn text_update(&self, _old: &str, new: &str) -> Vec<Meta> {
        vec![Meta::Text(new.to_owned())]
    }
}

/// The flags in force for a line: hologram, page and line flags together.
#[must_use]
pub fn effective_flags(h: &Hologram, page: usize, line: &Line) -> FlagSet {
    let mut set = h.flags;
    if let Some(p) = h.pages.get(page) {
        for f in p.flags.iter() {
            set.insert(f);
        }
    }
    for f in line.flags.iter() {
        set.insert(f);
    }
    set
}

/// Whether the line must be re-rendered every `update-interval` (it has placeholders).
#[must_use]
pub fn line_is_dynamic(h: &Hologram, page: usize, line: &Line) -> bool {
    let flags = effective_flags(h, page, line);
    !flags.contains(Flag::DisableUpdating)
        && !flags.contains(Flag::DisablePlaceholders)
        && contains_placeholders(&line.content)
}

/// Whether the line must be re-rendered every tick (it has animation tags).
#[must_use]
pub fn line_is_animated(h: &Hologram, page: usize, line: &Line) -> bool {
    let flags = effective_flags(h, page, line);
    !flags.contains(Flag::DisableUpdating)
        && !flags.contains(Flag::DisableAnimations)
        && contains_animations(&line.content)
}

/// What the tick task has to know about one page of a hologram.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PageProfile {
    /// Some line has placeholders: schedule updates every `update-interval`.
    pub dynamic: bool,
    /// Some line has animations: update every tick.
    pub animated: bool,
    /// Some line has a permission: the page must be re-checked on every pass.
    pub line_permissions: bool,
}

/// The profile of a page (all false for a page that does not exist).
#[must_use]
pub fn profile_of(h: &Hologram, page: usize) -> PageProfile {
    let Some(p) = h.pages.get(page) else {
        return PageProfile::default();
    };
    PageProfile {
        dynamic: p.lines.iter().any(|l| line_is_dynamic(h, page, l)),
        animated: p.lines.iter().any(|l| line_is_animated(h, page, l)),
        line_permissions: p.lines.iter().any(|l| l.permission.is_some()),
    }
}

/// The engine's built-in composer (see the module docs).
pub struct BasicComposer {
    core: Arc<Slot<Core>>,
    resolver: Arc<Slot<dyn PlaceholderResolver>>,
    colors: Arc<Slot<dyn ColorPass>>,
    animations: Arc<Slot<dyn FrameSource>>,
}

impl BasicComposer {
    /// A composer reading the host services from their slots at every use.
    #[must_use]
    pub fn new(
        core: Arc<Slot<Core>>,
        resolver: Arc<Slot<dyn PlaceholderResolver>>,
        colors: Arc<Slot<dyn ColorPass>>,
        animations: Arc<Slot<dyn FrameSource>>,
    ) -> Self {
        Self {
            core,
            resolver,
            colors,
            animations,
        }
    }

    fn format(&self, input: &ComposeInput<'_>, line: &Line) -> String {
        let resolver = self.resolver.get();
        let colors = self.colors.get();
        let animations = self.animations.get();
        let core = self.core.get();
        let formatter = Formatter {
            replacements: &core.config.replacements,
            placeholders: &*resolver,
            animations: &*animations,
            colors: &*colors,
            placeholders_in_animations: core.config.allow_placeholders_inside_animations,
        };
        let ctx = FormatContext {
            viewer: Some(input.viewer),
            player_name: input.viewer_name.to_owned(),
            page: input.page + 1,
            pages: input.hologram.pages.len(),
            flags: effective_flags(input.hologram, input.page, line),
            tick: input.tick,
        };
        formatter.format(&line.content, &ctx).legacy
    }
}

impl PageComposer for BasicComposer {
    fn compose(&self, input: &ComposeInput<'_>) -> Composed {
        let h = input.hologram;
        let Some(page) = h.pages.get(input.page) else {
            return Composed::default();
        };
        if page.lines.is_empty() {
            return Composed::default();
        }
        let offsets = layout::page_offsets(page, h.down_origin);
        let mut out = Composed::default();
        for (i, line) in page.lines.iter().enumerate() {
            if let Some(node) = line.permission.as_deref()
                && !input.perms.has(input.viewer, node)
            {
                continue;
            }
            let text = self.format(input, line);
            let y = offsets.get(i).copied().unwrap_or(0.0);
            out.entities.push(ComposedEntity {
                line: i,
                spawn: EntitySpawn {
                    id: 0,
                    kind: EntityKind::TextDisplay,
                    pos: Vec3::new(
                        h.location.x + line.offset_x,
                        h.location.y + y,
                        h.location.z + line.offset_z,
                    ),
                    yaw: 0.0,
                    pitch: 0.0,
                    meta: vec![
                        Meta::Text(text.clone()),
                        Meta::Billboard(3),
                        Meta::Background(DEFAULT_BACKGROUND),
                        Meta::LineWidth(LINE_WIDTH),
                    ],
                },
                text: Some(text),
            });
        }
        if page.has_actions() {
            let (width, height) = layout::hitbox(page, HITBOX_WIDTH, HITBOX_MIN_HEIGHT);
            let bottom = layout::hitbox_bottom(page, h.down_origin);
            out.hitbox = Some(EntitySpawn {
                id: 0,
                kind: EntityKind::Interaction,
                pos: Vec3::new(h.location.x, h.location.y + bottom, h.location.z),
                yaw: 0.0,
                pitch: 0.0,
                meta: vec![Meta::InteractionSize {
                    width: width as f32,
                    height: height as f32,
                    response: false,
                }],
            });
        }
        out
    }

    fn render_text(&self, input: &ComposeInput<'_>, line: usize) -> Option<String> {
        let l = input.hologram.pages.get(input.page)?.lines.get(line)?;
        Some(self.format(input, l))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Defaults;
    use crate::model::animation::{AnimationTag, NoAnimations};
    use crate::model::{Action, ClickType, Line, Location, Page};
    use crate::text::format::{HexColors, NoPlaceholders};

    fn composer() -> BasicComposer {
        BasicComposer::new(
            Arc::new(Slot::new(Arc::new(Core::in_memory()))),
            Arc::new(Slot::new(Arc::new(NoPlaceholders))),
            Arc::new(Slot::new(Arc::new(HexColors))),
            Arc::new(Slot::new(Arc::new(NoAnimations))),
        )
    }

    fn holo(lines: &[&str]) -> Hologram {
        let d = Defaults::default();
        let mut h = Hologram::new("h", Location::new("w", 10.0, 70.0, -4.0), &d);
        h.pages[0].lines = lines.iter().map(|t| Line::new(*t, &d)).collect();
        h
    }

    fn input<'a>(h: &'a Hologram, perms: &'a dyn PermissionCheck) -> ComposeInput<'a> {
        ComposeInput {
            hologram: h,
            page: 0,
            viewer: PlayerId(1),
            viewer_name: "Steve",
            tick: 0,
            perms,
        }
    }

    fn allow(_: PlayerId, _: &str) -> bool {
        true
    }

    #[test]
    fn three_lines_get_the_layout_offsets() {
        let h = holo(&["a", "b", "c"]);
        let c = composer().compose(&input(&h, &allow));
        assert_eq!(c.entities.len(), 3);
        assert!(c.hitbox.is_none());
        let ys: Vec<f64> = c.entities.iter().map(|e| e.spawn.pos.y).collect();
        assert!((ys[0] - 70.0).abs() < 1e-9);
        assert!((ys[1] - 69.7).abs() < 1e-9);
        assert!((ys[2] - 69.4).abs() < 1e-9);
        assert_eq!(c.entities[0].spawn.pos.x, 10.0);
        assert_eq!(c.entities[0].spawn.pos.z, -4.0);
        assert!(c.entities.iter().all(|e| e.spawn.id == 0));
    }

    #[test]
    fn down_origin_grows_upwards() {
        let mut h = holo(&["a", "b"]);
        h.down_origin = true;
        let c = composer().compose(&input(&h, &allow));
        assert!((c.entities[1].spawn.pos.y - 70.0).abs() < 1e-9);
        assert!((c.entities[0].spawn.pos.y - 70.3).abs() < 1e-9);
    }

    #[test]
    fn line_offsets_apply_and_builtin_placeholders_resolve() {
        let mut h = holo(&["hi {player} {page}/{pages}"]);
        h.pages[0].lines[0].offset_x = 0.5;
        h.pages[0].lines[0].offset_z = -0.25;
        let c = composer().compose(&input(&h, &allow));
        assert_eq!(c.entities[0].text.as_deref(), Some("hi Steve 1/1"));
        assert_eq!(c.entities[0].spawn.pos.x, 10.5);
        assert_eq!(c.entities[0].spawn.pos.z, -4.25);
    }

    #[test]
    fn line_permission_hides_only_that_line() {
        let mut h = holo(&["a", "secret", "c"]);
        h.pages[0].lines[1].permission = Some("vip".into());
        let deny = |_: PlayerId, _: &str| false;
        let c = composer().compose(&input(&h, &deny));
        let lines: Vec<usize> = c.entities.iter().map(|e| e.line).collect();
        assert_eq!(lines, vec![0, 2]);
        // The layout keeps the hidden line's slot.
        assert!((c.entities[1].spawn.pos.y - 69.4).abs() < 1e-9);
        assert_eq!(composer().compose(&input(&h, &allow)).entities.len(), 3);
    }

    #[test]
    fn hitbox_only_with_actions_and_lines() {
        let mut h = holo(&["a", "b"]);
        h.pages[0]
            .actions
            .insert(ClickType::Left, vec![Action::parse("MESSAGE:hi").unwrap()]);
        let c = composer().compose(&input(&h, &allow));
        let hb = c.hitbox.clone().expect("hitbox");
        assert_eq!(hb.kind, EntityKind::Interaction);
        assert!((hb.pos.y - (70.0 - 0.6)).abs() < 1e-9);
        assert_eq!(c.spawns().len(), 3);
        h.pages[0].lines.clear();
        assert_eq!(composer().compose(&input(&h, &allow)), Composed::default());
    }

    #[test]
    fn missing_page_composes_nothing() {
        let h = holo(&["a"]);
        let mut i = input(&h, &allow);
        i.page = 5;
        assert_eq!(composer().compose(&i), Composed::default());
        assert_eq!(composer().render_text(&i, 0), None);
    }

    #[test]
    fn render_text_follows_the_viewer() {
        let h = holo(&["x {player}"]);
        let c = composer();
        let mut i = input(&h, &allow);
        assert_eq!(c.render_text(&i, 0).as_deref(), Some("x Steve"));
        i.viewer_name = "Alex";
        assert_eq!(c.render_text(&i, 0).as_deref(), Some("x Alex"));
        assert_eq!(c.render_text(&i, 3), None);
    }

    #[test]
    fn profile_detects_dynamic_animated_and_flags() {
        let mut h = holo(&["plain", "%a_b%"]);
        let p = profile_of(&h, 0);
        assert!(p.dynamic && !p.animated && !p.line_permissions);
        h.pages[0].lines[0].content = "<#ANIM:colors>hi</#ANIM>".into();
        h.pages[0].lines[1].content = "x".into();
        let p = profile_of(&h, 0);
        assert!(!p.dynamic && p.animated);
        h.flags.insert(Flag::DisableAnimations);
        assert!(!profile_of(&h, 0).animated);
        h.flags = FlagSet::empty();
        h.pages[0].flags.insert(Flag::DisableUpdating);
        assert!(!profile_of(&h, 0).animated);
        h.pages[0].lines[1].permission = Some("p".into());
        assert!(profile_of(&h, 0).line_permissions);
        assert_eq!(profile_of(&h, 9), PageProfile::default());
    }

    #[test]
    fn animation_frames_come_from_the_slot() {
        struct Fixed;
        impl FrameSource for Fixed {
            fn frame(&self, tag: &AnimationTag, tick: u64) -> Option<String> {
                Some(format!("{}@{tick}", tag.body))
            }
        }
        let c = BasicComposer::new(
            Arc::new(Slot::new(Arc::new(Core::in_memory()))),
            Arc::new(Slot::new(Arc::new(NoPlaceholders))),
            Arc::new(Slot::new(Arc::new(HexColors))),
            Arc::new(Slot::new(Arc::new(Fixed))),
        );
        let h = holo(&["<#ANIM:x>t</#ANIM>"]);
        let mut i = input(&h, &allow);
        i.tick = 7;
        assert_eq!(c.render_text(&i, 0).as_deref(), Some("t@7"));
        let _ = Page::default();
    }
}
