//! Line layout: vertical offsets of the lines of one page and the hitbox size.
//!
//! Port of `HologramPage.realignLines` (FEATURES 11), expressed on display entities: offsets are
//! relative to the hologram location. WP3 may calibrate the text pitch with a config factor.

use crate::model::Page;

/// Vertical offset of each line relative to the hologram location.
///
/// Without `down_origin` the first line sits at the location and every following line goes down
/// by the height of the line before it. With `down_origin` the last line sits at the location
/// and the page grows upwards.
#[must_use]
pub fn line_offsets(heights: &[f64], down_origin: bool) -> Vec<f64> {
    if down_origin {
        let mut acc = 0.0;
        let mut out: Vec<f64> = heights
            .iter()
            .rev()
            .map(|h| {
                let y = acc;
                acc += h;
                y
            })
            .collect();
        out.reverse();
        out
    } else {
        let mut acc = 0.0;
        heights
            .iter()
            .map(|h| {
                let y = acc;
                acc -= h;
                y
            })
            .collect()
    }
}

/// Offsets of a page's lines.
#[must_use]
pub fn page_offsets(page: &Page, down_origin: bool) -> Vec<f64> {
    let heights: Vec<f64> = page.lines.iter().map(|l| l.height).collect();
    line_offsets(&heights, down_origin)
}

/// Size of the click hitbox of a page: the width is configurable, the height is the page height
/// (at least `min_height`).
#[must_use]
pub fn hitbox(page: &Page, width: f64, min_height: f64) -> (f64, f64) {
    (width, page.height().max(min_height))
}

/// Vertical position of the hitbox bottom relative to the hologram location.
#[must_use]
pub fn hitbox_bottom(page: &Page, down_origin: bool) -> f64 {
    if down_origin { 0.0 } else { -page.height() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Defaults;
    use crate::model::Line;

    #[test]
    fn top_anchored_goes_down() {
        let o = line_offsets(&[0.3, 0.6, 0.3], false);
        assert_eq!(o[0], 0.0);
        assert!((o[1] + 0.3).abs() < 1e-12);
        assert!((o[2] + 0.9).abs() < 1e-12);
    }

    #[test]
    fn down_origin_grows_up() {
        let o = line_offsets(&[0.3, 0.6, 0.3], true);
        assert!((o[2] - 0.0).abs() < 1e-12);
        assert!((o[1] - 0.3).abs() < 1e-12);
        assert!((o[0] - 0.9).abs() < 1e-12);
    }

    #[test]
    fn empty_page() {
        assert!(line_offsets(&[], true).is_empty());
        assert!(line_offsets(&[], false).is_empty());
    }

    #[test]
    fn hitbox_covers_the_page() {
        let d = Defaults::default();
        let page = Page {
            lines: vec![Line::new("a", &d), Line::new("b", &d)],
            ..Page::default()
        };
        let (w, h) = hitbox(&page, 1.2, 0.5);
        assert_eq!(w, 1.2);
        assert!((h - 0.6).abs() < 1e-9);
        assert!((hitbox_bottom(&page, false) + 0.6).abs() < 1e-9);
        assert_eq!(hitbox(&Page::default(), 1.0, 0.5).1, 0.5);
    }
}
