//! The geometry of one rendered page: where each line entity and the hitbox stand.
//!
//! A [`PageShape`] is computed from the hologram alone (no viewer, no text), stored in the
//! viewer's session at spawn time and compared with a fresh one after an edit: a different
//! structure means "respawn the page", the same structure with other positions means
//! "teleport the entities" (realign, move, centre, down origin, offsets, facing).

use super::options::RenderOptions;
use crate::model::{Hologram, Line, LineKind, Page, Vec3};

/// Where an entity stands and how it is rotated.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Placement {
    /// X.
    pub x: f64,
    /// Y.
    pub y: f64,
    /// Z.
    pub z: f64,
    /// Yaw in degrees.
    pub yaw: f32,
    /// Pitch in degrees.
    pub pitch: f32,
}

impl Placement {
    /// The position.
    #[must_use]
    pub fn pos(&self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }
}

/// One line of the page shape.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeLine {
    /// Kind of the line.
    pub kind: LineKind,
    /// Whether the viewer sees the line (permission); invisible lines keep their slot.
    pub visible: bool,
    /// The raw content of non-text lines (a change means a respawn); `None` for text lines,
    /// whose text is diffed instead.
    pub content: Option<String>,
    /// Where the entity stands.
    pub place: Placement,
}

/// The hitbox of the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeHitbox {
    /// Bottom centre of the box.
    pub place: Placement,
    /// Width in blocks.
    pub width: f32,
    /// Height in blocks.
    pub height: f32,
}

/// The geometry of a page for one viewer.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PageShape {
    /// One entry per line of the page.
    pub lines: Vec<ShapeLine>,
    /// The hitbox, if the page has one.
    pub hitbox: Option<ShapeHitbox>,
}

/// Top and bottom of a line slot relative to the hologram location.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slot {
    /// Top edge (y offset).
    pub top: f64,
    /// Bottom edge (y offset).
    pub bottom: f64,
}

/// The tallest line slot the layout accepts; a hand-edited file with an absurd height would
/// otherwise push the entities out of the world (or to infinity).
pub const MAX_LINE_HEIGHT: f64 = 1024.0;

fn clean(h: f64) -> f64 {
    if h.is_finite() {
        h.clamp(0.0, MAX_LINE_HEIGHT)
    } else {
        0.0
    }
}

/// The height a line takes in the layout: text lines scale with the calibration factor.
#[must_use]
pub fn effective_height(line: &Line, opts: &RenderOptions) -> f64 {
    let h = clean(line.height);
    if line.kind() == LineKind::Text {
        h * opts.text_line_height_factor
    } else {
        h
    }
}

/// The slots of a page. Without `down_origin` the first slot's top is at the location and the
/// page grows down; with it the last slot's bottom is at the location and the page grows up
/// (FEATURES 11 "Down origin").
#[must_use]
pub fn slots(page: &Page, opts: &RenderOptions, down_origin: bool) -> Vec<Slot> {
    let heights: Vec<f64> = page
        .lines
        .iter()
        .map(|l| effective_height(l, opts))
        .collect();
    let mut out = Vec::with_capacity(heights.len());
    if down_origin {
        let mut acc = 0.0;
        for h in heights.iter().rev() {
            out.push(Slot {
                top: acc + h,
                bottom: acc,
            });
            acc += h;
        }
        out.reverse();
    } else {
        let mut acc = 0.0;
        for h in &heights {
            out.push(Slot {
                top: acc,
                bottom: acc - h,
            });
            acc -= h;
        }
    }
    out
}

/// Height of the `minecraft:item` entity (its hit box), used to centre `#ICON:` lines.
const ITEM_ENTITY_HEIGHT: f64 = 0.25;

/// Where the entity of one line stands, given its slot.
#[must_use]
pub fn line_placement(h: &Hologram, line: &Line, slot: Slot, opts: &RenderOptions) -> Placement {
    let base = h.location.pos();
    let x = base.x + finite_or_zero(line.offset_x);
    let z = base.z + finite_or_zero(line.offset_z);
    let mid = (slot.top + slot.bottom) / 2.0;
    let facing = {
        let deg = line.facing.unwrap_or(h.facing).0;
        if deg.is_finite() {
            crate::model::Facing::normalized(deg).0 as f32
        } else {
            0.0
        }
    };
    let (y, yaw) = match line.kind() {
        // The text of a text display grows upwards from its position, so the entity stands at
        // the bottom of the slot. [verify] in game, calibrate with `text_y_offset`.
        LineKind::Text => (slot.bottom + opts.text_y_offset, 0.0),
        // A dropped item entity is 0.25 high and stands on its position.
        LineKind::Icon => (mid - ITEM_ENTITY_HEIGHT / 2.0, 0.0),
        // Item displays are centred on their position.
        LineKind::Head | LineKind::SmallHead => (mid, facing),
        // Mobs stand with their feet at the bottom of the slot.
        LineKind::Entity => (slot.bottom, facing),
    };
    Placement {
        x,
        y: base.y + y,
        z,
        yaw,
        pitch: 0.0,
    }
}

fn finite_or_zero(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

/// The shape of a page. `visible(index, line)` tells whether the viewer sees a line;
/// `with_hitbox` whether a click hitbox is wanted (the caller passes
/// `page.has_actions()`).
#[must_use]
pub fn page_shape(
    h: &Hologram,
    page: &Page,
    opts: &RenderOptions,
    visible: &dyn Fn(usize, &Line) -> bool,
    with_hitbox: bool,
) -> PageShape {
    let slots = slots(page, opts, h.down_origin);
    let lines: Vec<ShapeLine> = page
        .lines
        .iter()
        .zip(&slots)
        .enumerate()
        .map(|(i, (line, slot))| ShapeLine {
            kind: line.kind(),
            visible: visible(i, line),
            content: (line.kind() != LineKind::Text).then(|| line.content.clone()),
            place: line_placement(h, line, *slot, opts),
        })
        .collect();
    let hitbox = (with_hitbox && lines.iter().any(|l| l.visible) && !slots.is_empty())
        .then(|| hitbox_of(h, &slots, opts));
    PageShape { lines, hitbox }
}

fn hitbox_of(h: &Hologram, slots: &[Slot], opts: &RenderOptions) -> ShapeHitbox {
    let top = slots.iter().map(|s| s.top).fold(f64::MIN, f64::max);
    let bottom = slots.iter().map(|s| s.bottom).fold(f64::MAX, f64::min);
    let height = (top - bottom).max(opts.hitbox_min_height);
    let base = h.location.pos();
    ShapeHitbox {
        place: Placement {
            x: base.x,
            y: base.y + bottom,
            z: base.z,
            yaw: 0.0,
            pitch: 0.0,
        },
        width: opts.hitbox_width as f32,
        height: height as f32,
    }
}

impl PageShape {
    /// Whether two shapes need the same set of entities (same kinds, visibility, non-text
    /// contents and hitbox presence); positions may differ.
    #[must_use]
    pub fn same_structure(&self, other: &PageShape) -> bool {
        self.lines.len() == other.lines.len()
            && self.hitbox.is_some() == other.hitbox.is_some()
            && self
                .lines
                .iter()
                .zip(&other.lines)
                .all(|(a, b)| a.kind == b.kind && a.visible == b.visible && a.content == b.content)
    }
}

/// The top edges of the slots of a page.
#[must_use]
pub fn tops(page: &Page, opts: &RenderOptions, down_origin: bool) -> Vec<f64> {
    slots(page, opts, down_origin)
        .into_iter()
        .map(|s| s.top)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Defaults;
    use crate::model::{Facing, Location};
    use crate::render::layout;

    fn holo(lines: &[&str]) -> Hologram {
        let d = Defaults::default();
        let mut h = Hologram::new("t", Location::new("w", 10.0, 70.0, -4.0), &d);
        h.pages[0].lines = lines.iter().map(|c| Line::new(*c, &d)).collect();
        h
    }

    fn always(_: usize, _: &Line) -> bool {
        true
    }

    #[test]
    fn three_text_lines_stack_downwards() {
        let h = holo(&["a", "b", "c"]);
        let o = RenderOptions::default();
        let s = page_shape(&h, &h.pages[0], &o, &always, false);
        let ys: Vec<f64> = s.lines.iter().map(|l| l.place.y).collect();
        assert!((ys[0] - (70.0 - 0.3)).abs() < 1e-9);
        assert!((ys[1] - (70.0 - 0.6)).abs() < 1e-9);
        assert!((ys[2] - (70.0 - 0.9)).abs() < 1e-9);
        assert!(s.hitbox.is_none());
        assert!(
            s.lines
                .iter()
                .all(|l| l.place.x == 10.0 && l.place.z == -4.0)
        );
    }

    #[test]
    fn down_origin_grows_upwards_and_is_mirrored() {
        let mut h = holo(&["a", "b", "c"]);
        h.down_origin = true;
        let o = RenderOptions::default();
        let s = page_shape(&h, &h.pages[0], &o, &always, true);
        let ys: Vec<f64> = s.lines.iter().map(|l| l.place.y).collect();
        assert!((ys[2] - 70.0).abs() < 1e-9);
        assert!((ys[1] - 70.3).abs() < 1e-9);
        assert!((ys[0] - 70.6).abs() < 1e-9);
        let hb = s.hitbox.expect("hitbox");
        assert!((hb.place.y - 70.0).abs() < 1e-9);
        assert!((f64::from(hb.height) - 0.9).abs() < 1e-5);
    }

    #[test]
    fn hitbox_covers_the_page_downwards() {
        let h = holo(&["a", "b"]);
        let s = page_shape(&h, &h.pages[0], &RenderOptions::default(), &always, true);
        let hb = s.hitbox.expect("hitbox");
        assert!((hb.place.y - (70.0 - 0.6)).abs() < 1e-9);
        assert!((f64::from(hb.height) - 0.6).abs() < 1e-5);
        assert!((f64::from(hb.width) - 1.2).abs() < 1e-6);
        assert_eq!((hb.place.x, hb.place.z), (10.0, -4.0));
    }

    #[test]
    fn hitbox_respects_the_minimum_and_empty_pages() {
        let mut h = holo(&["a"]);
        h.pages[0].lines[0].height = 0.0;
        let s = page_shape(&h, &h.pages[0], &RenderOptions::default(), &always, true);
        assert!((f64::from(s.hitbox.expect("hitbox").height) - 0.3).abs() < 1e-5);
        h.pages[0].lines.clear();
        let s = page_shape(&h, &h.pages[0], &RenderOptions::default(), &always, true);
        assert!(s.lines.is_empty() && s.hitbox.is_none());
    }

    #[test]
    fn no_hitbox_when_no_line_is_visible() {
        let h = holo(&["a", "b"]);
        let s = page_shape(
            &h,
            &h.pages[0],
            &RenderOptions::default(),
            &|_, _| false,
            true,
        );
        assert!(s.hitbox.is_none());
        assert!(s.lines.iter().all(|l| !l.visible));
        assert_eq!(s.lines.len(), 2);
    }

    #[test]
    fn height_factor_scales_text_pitch_only() {
        let h = holo(&["a", "#ICON: STONE", "b"]);
        let o = RenderOptions {
            text_line_height_factor: 2.0,
            ..RenderOptions::default()
        };
        let sl = slots(&h.pages[0], &o, false);
        assert!((sl[0].bottom + 0.6).abs() < 1e-9);
        assert!((sl[1].top + 0.6).abs() < 1e-9);
        assert!((sl[1].bottom + 1.2).abs() < 1e-9);
        assert!((sl[2].bottom + 1.8).abs() < 1e-9);
    }

    #[test]
    fn offsets_and_yaw_for_item_lines() {
        let mut h = holo(&["#HEAD: STONE"]);
        h.facing = Facing::WEST;
        h.pages[0].lines[0].offset_x = 0.5;
        h.pages[0].lines[0].offset_z = -0.25;
        let s = page_shape(&h, &h.pages[0], &RenderOptions::default(), &always, false);
        let p = s.lines[0].place;
        assert_eq!((p.x, p.z), (10.5, -4.25));
        assert_eq!(p.yaw, 90.0);
        // Centre of a 0.75 slot.
        assert!((p.y - (70.0 - 0.375)).abs() < 1e-9);
        h.pages[0].lines[0].facing = Some(Facing::NORTH);
        let s = page_shape(&h, &h.pages[0], &RenderOptions::default(), &always, false);
        assert_eq!(s.lines[0].place.yaw, 180.0);
    }

    #[test]
    fn text_ignores_facing_and_applies_the_y_calibration() {
        let mut h = holo(&["a"]);
        h.facing = Facing::NORTH;
        let o = RenderOptions {
            text_y_offset: 0.05,
            ..RenderOptions::default()
        };
        let s = page_shape(&h, &h.pages[0], &o, &always, false);
        assert_eq!(s.lines[0].place.yaw, 0.0);
        assert!((s.lines[0].place.y - (70.0 - 0.3 + 0.05)).abs() < 1e-9);
    }

    #[test]
    fn nonsense_numbers_do_not_poison_the_layout() {
        let mut h = holo(&["a", "b"]);
        h.pages[0].lines[0].height = f64::NAN;
        h.pages[0].lines[1].height = -3.0;
        h.pages[0].lines[0].offset_x = f64::INFINITY;
        let s = page_shape(&h, &h.pages[0], &RenderOptions::default(), &always, true);
        for l in &s.lines {
            assert!(l.place.y.is_finite() && l.place.x.is_finite());
        }
    }

    #[test]
    fn structure_comparison() {
        let h = holo(&["a", "#ICON: STONE"]);
        let o = RenderOptions::default();
        let a = page_shape(&h, &h.pages[0], &o, &always, true);
        let mut moved = h.clone();
        moved.location.x += 5.0;
        let b = page_shape(&moved, &moved.pages[0], &o, &always, true);
        assert!(a.same_structure(&b) && a != b);
        let mut text_edit = h.clone();
        text_edit.pages[0].lines[0].content = "other".into();
        assert!(a.same_structure(&page_shape(
            &text_edit,
            &text_edit.pages[0],
            &o,
            &always,
            true
        )));
        let mut icon_edit = h.clone();
        icon_edit.pages[0].lines[1].content = "#ICON: DIRT".into();
        assert!(!a.same_structure(&page_shape(
            &icon_edit,
            &icon_edit.pages[0],
            &o,
            &always,
            true
        )));
        let mut kind_edit = h.clone();
        kind_edit.pages[0].lines[0].content = "#HEAD: STONE".into();
        assert!(!a.same_structure(&page_shape(
            &kind_edit,
            &kind_edit.pages[0],
            &o,
            &always,
            true
        )));
        assert!(!a.same_structure(&page_shape(&h, &h.pages[0], &o, &always, false)));
        let mut added = h.clone();
        added.pages[0]
            .lines
            .push(Line::new("c", &Defaults::default()));
        assert!(!a.same_structure(&page_shape(&added, &added.pages[0], &o, &always, true)));
    }

    #[test]
    fn slots_agree_with_the_legacy_layout_helper() {
        let h = holo(&["a", "b", "c"]);
        let o = RenderOptions::default();
        for down in [false, true] {
            let legacy = layout::page_offsets(&h.pages[0], down);
            let tops = tops(&h.pages[0], &o, down);
            let bottoms: Vec<f64> = slots(&h.pages[0], &o, down)
                .iter()
                .map(|s| s.bottom)
                .collect();
            for i in 0..3 {
                let want = if down { bottoms[i] } else { tops[i] };
                assert!((legacy[i] - want).abs() < 1e-9, "down={down} i={i}");
            }
        }
    }
}
