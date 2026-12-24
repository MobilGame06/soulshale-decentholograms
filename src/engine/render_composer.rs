//! The page composer of the running plugin: [`PageComposer`] over
//! [`crate::render::compose::compose_page`], so the engine spawns what the render package
//! describes (text lines, `#ICON`/`#HEAD`/`#SMALLHEAD`/`#ENTITY` lines, the click hitbox) with the
//! layout calibration of `config.yml`.
//!
//! Entity ids are assigned by the engine when it spawns, so the allocator given to
//! `compose_page` hands out 0. Warnings of the composition (unknown items and entities) are
//! passed to a sink once per distinct message.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use super::compose::{ComposeInput, Composed, ComposedEntity, PageComposer, effective_flags};
use crate::model::animation::FrameSource;
use crate::model::{FlagSet, Hologram, Line};
use crate::plugin::Core;
use crate::render::backend::Meta;
use crate::render::compose::{self as render, blank_state_metas, is_blank};
use crate::render::options::RenderOptions;
use crate::runtime::Slot;
use crate::text::content::{Content, ItemResolver, parse_content};
use crate::text::format::{ColorPass, FormatContext, Formatter, PlaceholderResolver};

/// Receives a composition warning (logged by the adapter).
pub type WarnSink = Arc<dyn Fn(&str) + Send + Sync>;

/// How many distinct warnings are remembered (a bound against ever-changing texts).
const MAX_SEEN_WARNINGS: usize = 256;

/// The composer over the render package. It reads the services from their slots at every use,
/// so a reload that replaces a slot (config, animations) is picked up at once.
pub struct RenderComposer {
    core: Arc<Slot<Core>>,
    resolver: Arc<Slot<dyn PlaceholderResolver>>,
    colors: Arc<Slot<dyn ColorPass>>,
    animations: Arc<Slot<dyn FrameSource>>,
    items: Arc<Slot<dyn ItemResolver>>,
    warn: WarnSink,
    seen: Mutex<HashSet<String>>,
}

impl RenderComposer {
    /// A composer over the given slots; `warn` receives each distinct warning once.
    #[must_use]
    pub fn new(
        core: Arc<Slot<Core>>,
        resolver: Arc<Slot<dyn PlaceholderResolver>>,
        colors: Arc<Slot<dyn ColorPass>>,
        animations: Arc<Slot<dyn FrameSource>>,
        items: Arc<Slot<dyn ItemResolver>>,
        warn: WarnSink,
    ) -> Self {
        Self {
            core,
            resolver,
            colors,
            animations,
            items,
            warn,
            seen: Mutex::new(HashSet::new()),
        }
    }

    fn options(&self) -> RenderOptions {
        RenderOptions::from_config(&self.core.get().config)
    }

    fn context(input: &ComposeInput<'_>, flags: FlagSet) -> FormatContext {
        FormatContext {
            viewer: Some(input.viewer),
            player_name: input.viewer_name.to_owned(),
            page: input.page + 1,
            pages: input.hologram.pages.len(),
            flags,
            tick: input.tick,
        }
    }

    fn report(&self, warnings: &[String], hologram: &str) {
        for w in warnings {
            let msg = format!("hologram {hologram}: {w}");
            let fresh = {
                let mut seen = self.seen.lock().unwrap_or_else(PoisonError::into_inner);
                seen.len() < MAX_SEEN_WARNINGS && seen.insert(msg.clone())
            };
            if fresh {
                (self.warn)(&msg);
            }
        }
    }
}

/// The flags that hold for a whole page (hologram and page flags; the lines add their own).
fn page_flags(h: &Hologram, page: usize) -> FlagSet {
    let mut set = h.flags;
    if let Some(p) = h.pages.get(page) {
        for f in p.flags.iter() {
            set.insert(f);
        }
    }
    set
}

impl PageComposer for RenderComposer {
    fn compose(&self, input: &ComposeInput<'_>) -> Composed {
        let h = input.hologram;
        let core = self.core.get();
        let (resolver, colors, animations, items) = (
            self.resolver.get(),
            self.colors.get(),
            self.animations.get(),
            self.items.get(),
        );
        let formatter = Formatter {
            replacements: &core.config.replacements,
            placeholders: &*resolver,
            animations: &*animations,
            colors: &*colors,
            placeholders_in_animations: core.config.allow_placeholders_inside_animations,
        };
        let ctx = Self::context(input, page_flags(h, input.page));
        let opts = RenderOptions::from_config(&core.config);
        let visible = |_: usize, line: &Line| {
            line.permission
                .as_deref()
                .is_none_or(|node| input.perms.has(input.viewer, node))
        };
        let rin = render::ComposeInput {
            opts: &opts,
            formatter: &formatter,
            ctx: &ctx,
            items: &*items,
            line_visible: &visible,
            force_hitbox: false,
        };
        let Some(composed) = render::compose_page(h, input.page, &rin, &mut || 0) else {
            return Composed::default();
        };
        self.report(&composed.warnings, &h.name);
        let has_hitbox = composed.session.hitbox.is_some();
        let mut spawns = composed.spawns;
        let hitbox = if has_hitbox { spawns.pop() } else { None };
        let entities = composed
            .session
            .lines
            .iter()
            .zip(spawns)
            .map(|(le, spawn)| ComposedEntity {
                line: le.line,
                spawn,
                text: le.last_text.clone(),
            })
            .collect();
        Composed { entities, hitbox }
    }

    fn render_text(&self, input: &ComposeInput<'_>, line: usize) -> Option<String> {
        let h = input.hologram;
        let l = h.pages.get(input.page)?.lines.get(line)?;
        if !matches!(parse_content(&l.content), Content::Text(_)) {
            return None;
        }
        let core = self.core.get();
        let (resolver, colors, animations) = (
            self.resolver.get(),
            self.colors.get(),
            self.animations.get(),
        );
        let formatter = Formatter {
            replacements: &core.config.replacements,
            placeholders: &*resolver,
            animations: &*animations,
            colors: &*colors,
            placeholders_in_animations: core.config.allow_placeholders_inside_animations,
        };
        let ctx = Self::context(input, effective_flags(h, input.page, l));
        Some(formatter.format(&l.content, &ctx).legacy)
    }

    fn text_update(&self, old: &str, new: &str) -> Vec<Meta> {
        let mut meta = vec![Meta::Text(new.to_owned())];
        let (was, is) = (is_blank(old), is_blank(new));
        if was != is {
            meta.extend(blank_state_metas(&self.options().text, is));
        }
        meta
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Defaults;
    use crate::model::animation::NoAnimations;
    use crate::model::{Action, ClickType, Location, PlayerId};
    use crate::render::backend::EntityKind;
    use crate::text::content::NoItems;
    use crate::text::format::{HexColors, NoPlaceholders};

    fn composer(core: Core) -> RenderComposer {
        RenderComposer::new(
            Arc::new(Slot::new(Arc::new(core))),
            Arc::new(Slot::new(Arc::new(NoPlaceholders))),
            Arc::new(Slot::new(Arc::new(HexColors))),
            Arc::new(Slot::new(Arc::new(NoAnimations))),
            Arc::new(Slot::new(Arc::new(NoItems))),
            Arc::new(|_| {}),
        )
    }

    fn holo(lines: &[&str]) -> Hologram {
        let d = Defaults::default();
        let mut h = Hologram::new("h", Location::new("w", 10.0, 70.0, -4.0), &d);
        h.pages[0].lines = lines.iter().map(|t| Line::new(*t, &d)).collect();
        h
    }

    fn input<'a>(
        h: &'a Hologram,
        perms: &'a dyn crate::engine::visibility::PermissionCheck,
    ) -> ComposeInput<'a> {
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
    fn text_lines_and_hitbox_come_from_the_render_package() {
        let mut h = holo(&["a {player}", "b", "#ICON: STONE"]);
        h.pages[0]
            .actions
            .insert(ClickType::Left, vec![Action::parse("MESSAGE:hi").unwrap()]);
        let c = composer(Core::in_memory()).compose(&input(&h, &allow));
        assert_eq!(c.entities.len(), 3);
        assert_eq!(c.entities[0].text.as_deref(), Some("a Steve"));
        assert_eq!(c.entities[2].text, None);
        assert_eq!(c.entities[2].spawn.kind, EntityKind::Item);
        assert_eq!(
            c.hitbox.as_ref().map(|s| s.kind.clone()),
            Some(EntityKind::Interaction)
        );
        assert_eq!(c.spawns().len(), 4);
        assert!(c.spawns().iter().all(|s| s.id == 0));
    }

    #[test]
    fn no_actions_no_hitbox_and_hidden_lines_keep_their_slot() {
        let mut h = holo(&["a", "secret", "c"]);
        h.pages[0].lines[1].permission = Some("vip".into());
        let deny = |_: PlayerId, _: &str| false;
        let comp = composer(Core::in_memory());
        let c = comp.compose(&input(&h, &deny));
        assert!(c.hitbox.is_none());
        let lines: Vec<usize> = c.entities.iter().map(|e| e.line).collect();
        assert_eq!(lines, vec![0, 2]);
        assert_eq!(comp.compose(&input(&h, &allow)).entities.len(), 3);
    }

    #[test]
    fn the_layout_factor_comes_from_the_config() {
        let h = holo(&["a", "b"]);
        let base = composer(Core::in_memory()).compose(&input(&h, &allow));
        let mut core = Core::in_memory();
        core.config.layout_line_height_factor = 2.0;
        let wide = composer(core).compose(&input(&h, &allow));
        let gap = |c: &Composed| c.entities[0].spawn.pos.y - c.entities[1].spawn.pos.y;
        assert!(
            gap(&wide) > gap(&base) * 1.5,
            "{} {}",
            gap(&wide),
            gap(&base)
        );
    }

    #[test]
    fn render_text_only_for_text_lines_and_follows_the_viewer() {
        let h = holo(&["x {player}", "#ICON: STONE"]);
        let comp = composer(Core::in_memory());
        let mut i = input(&h, &allow);
        assert_eq!(comp.render_text(&i, 0).as_deref(), Some("x Steve"));
        assert_eq!(comp.render_text(&i, 1), None);
        assert_eq!(comp.render_text(&i, 9), None);
        i.viewer_name = "Alex";
        assert_eq!(comp.render_text(&i, 0).as_deref(), Some("x Alex"));
        i.page = 4;
        assert_eq!(comp.render_text(&i, 0), None);
        assert_eq!(comp.compose(&i), Composed::default());
    }

    #[test]
    fn text_update_adds_the_blank_state_only_on_a_change() {
        let comp = composer(Core::in_memory());
        assert_eq!(comp.text_update("a", "b"), vec![Meta::Text("b".into())]);
        assert!(comp.text_update("a", "").len() > 1);
        assert!(comp.text_update("", "a").len() > 1);
        assert_eq!(comp.text_update("&a ", "&b"), vec![Meta::Text("&b".into())]);
    }

    #[test]
    fn warnings_are_reported_once() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let n = Arc::new(AtomicUsize::new(0));
        let counter = n.clone();
        let comp = RenderComposer::new(
            Arc::new(Slot::new(Arc::new(Core::in_memory()))),
            Arc::new(Slot::new(Arc::new(NoPlaceholders))),
            Arc::new(Slot::new(Arc::new(HexColors))),
            Arc::new(Slot::new(Arc::new(NoAnimations))),
            Arc::new(Slot::new(Arc::new(NoItems))),
            Arc::new(move |_| {
                counter.fetch_add(1, Ordering::SeqCst);
            }),
        );
        let h = holo(&["#ICON: STONE"]);
        comp.compose(&input(&h, &allow));
        comp.compose(&input(&h, &allow));
        assert_eq!(n.load(Ordering::SeqCst), 1);
    }
}
