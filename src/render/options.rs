//! Render options: how text lines look and how the layout is calibrated.
//!
//! These are plain parameters, not config keys: the coordinator may map config values
//! (`layout.text-line-height-factor`, hitbox width) onto [`RenderOptions`]. Every value has a
//! safe default and [`RenderOptions::sanitized`] repairs anything out of range.

/// Vanilla default background of a text display (`0x40000000`, alpha 64), and the default of
/// this plugin (the look of a name tag).
pub const DEFAULT_BACKGROUND: i32 = 0x4000_0000;

/// Line width given to text lines. The vanilla default of 200 pixels wraps long lines; a
/// hologram line is one line, so the default is large.
pub const DEFAULT_LINE_WIDTH: i32 = 2048;

/// Billboard value "center" (SDK `EntityData::display_billboard`: 0 fixed, 1 vertical,
/// 2 horizontal, 3 center).
pub const BILLBOARD_CENTER: u8 = 3;

/// Item display context "head" (SDK `display_item_context`: 0 none, 1 third person left hand,
/// 2 third person right hand, 3 first person left hand, 4 first person right hand, 5 head,
/// 6 gui, 7 ground, 8 fixed).
pub const CONTEXT_HEAD: u8 = 5;

/// Scale of `#SMALLHEAD:` lines relative to `#HEAD:` (`docs/FEASIBILITY.md` section 1 row 2).
pub const SMALLHEAD_SCALE: f32 = 0.6;

/// Text flag bits (SDK `display_text_flags`: 1 shadow, 2 see through, 4 default background,
/// 8 left, 16 right).
pub mod text_flag {
    /// Text shadow.
    pub const SHADOW: u8 = 1;
    /// See through blocks.
    pub const SEE_THROUGH: u8 = 2;
    /// The client's default background (follows the accessibility opacity setting).
    pub const DEFAULT_BACKGROUND: u8 = 4;
    /// Left aligned.
    pub const LEFT: u8 = 8;
    /// Right aligned.
    pub const RIGHT: u8 = 16;
}

/// Background of a text display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Background {
    /// An explicit ARGB colour.
    Argb(i32),
    /// No background (alpha 0).
    Transparent,
    /// The client's default background (flag 4).
    ClientDefault,
}

/// Text alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Alignment {
    /// Centred (vanilla default, flags 0).
    #[default]
    Center,
    /// Left.
    Left,
    /// Right.
    Right,
}

/// The look of a text line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    /// Billboard mode 0..=3.
    pub billboard: u8,
    /// Background.
    pub background: Background,
    /// Text shadow.
    pub shadow: bool,
    /// See through blocks.
    pub see_through: bool,
    /// Alignment.
    pub alignment: Alignment,
    /// Line width in pixels before the text wraps.
    pub line_width: i32,
    /// Text opacity 0..=255 (255 is opaque).
    pub opacity: u8,
    /// Scale of the text.
    pub scale: [f32; 3],
    /// Brightness override (block light, sky light, 0..=15 each).
    pub brightness: Option<(u8, u8)>,
    /// View range multiplier (`None` keeps the client default of 1.0).
    pub view_range: Option<f32>,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            billboard: BILLBOARD_CENTER,
            background: Background::Argb(DEFAULT_BACKGROUND),
            shadow: false,
            see_through: false,
            alignment: Alignment::Center,
            line_width: DEFAULT_LINE_WIDTH,
            opacity: 255,
            scale: [1.0; 3],
            brightness: None,
            view_range: None,
        }
    }
}

impl TextStyle {
    /// The text display flag byte of this style.
    #[must_use]
    pub fn flags(&self) -> u8 {
        let mut f = 0;
        if self.shadow {
            f |= text_flag::SHADOW;
        }
        if self.see_through {
            f |= text_flag::SEE_THROUGH;
        }
        if self.background == Background::ClientDefault {
            f |= text_flag::DEFAULT_BACKGROUND;
        }
        match self.alignment {
            Alignment::Center => {}
            Alignment::Left => f |= text_flag::LEFT,
            Alignment::Right => f |= text_flag::RIGHT,
        }
        f
    }

    /// The explicit background colour, `None` when the client default flag is used.
    #[must_use]
    pub fn background_argb(&self) -> Option<i32> {
        match self.background {
            Background::Argb(c) => Some(c),
            Background::Transparent => Some(0),
            Background::ClientDefault => None,
        }
    }

    /// Repairs out-of-range values.
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.billboard = self.billboard.min(3);
        self.line_width = self.line_width.clamp(1, 1_000_000);
        for s in &mut self.scale {
            if !s.is_finite() {
                *s = 1.0;
            }
        }
        if let Some((b, s)) = self.brightness {
            self.brightness = Some((b.min(15), s.min(15)));
        }
        if let Some(r) = self.view_range
            && !(r.is_finite() && r > 0.0)
        {
            self.view_range = None;
        }
        self
    }
}

/// Everything the composition needs besides the hologram.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderOptions {
    /// Factor applied to the height of text lines (the pitch of the lines). `1.0` uses the
    /// configured heights as they are.
    pub text_line_height_factor: f64,
    /// Extra vertical shift of text entities in blocks (calibration).
    pub text_y_offset: f64,
    /// Width of the click hitbox in blocks.
    pub hitbox_width: f64,
    /// Minimum height of the click hitbox in blocks.
    pub hitbox_min_height: f64,
    /// Style of text lines.
    pub text: TextStyle,
    /// Smooth movement duration for display entities when they are moved (0 jumps).
    pub teleport_duration: u8,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            text_line_height_factor: 1.0,
            text_y_offset: 0.0,
            hitbox_width: 1.2,
            hitbox_min_height: 0.3,
            text: TextStyle::default(),
            teleport_duration: 0,
        }
    }
}

impl RenderOptions {
    /// The options the `layout.*` and `click.*` keys of `config.yml` describe.
    #[must_use]
    pub fn from_config(config: &crate::config::Config) -> Self {
        Self {
            text_line_height_factor: config.layout_line_height_factor,
            text_y_offset: config.layout_y_offset,
            hitbox_width: config.hitbox_width,
            hitbox_min_height: config.hitbox_min_height,
            text: TextStyle::default(),
            teleport_duration: u8::try_from(config.layout_teleport_duration).unwrap_or(0),
        }
        .sanitized()
    }

    /// Repairs out-of-range values (NaN, negative, absurd).
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        if !(self.text_line_height_factor.is_finite()) {
            self.text_line_height_factor = 1.0;
        }
        self.text_line_height_factor = self.text_line_height_factor.clamp(0.1, 5.0);
        if !self.text_y_offset.is_finite() {
            self.text_y_offset = 0.0;
        }
        self.text_y_offset = self.text_y_offset.clamp(-5.0, 5.0);
        if !self.hitbox_width.is_finite() || self.hitbox_width <= 0.0 {
            self.hitbox_width = 1.2;
        }
        self.hitbox_width = self.hitbox_width.min(64.0);
        if !self.hitbox_min_height.is_finite() || self.hitbox_min_height < 0.0 {
            self.hitbox_min_height = 0.3;
        }
        self.hitbox_min_height = self.hitbox_min_height.min(64.0);
        self.teleport_duration = self.teleport_duration.min(59);
        self.text = self.text.sanitized();
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_style_is_a_centred_name_tag_look() {
        let s = TextStyle::default();
        assert_eq!(s.billboard, 3);
        assert_eq!(s.flags(), 0);
        assert_eq!(s.background_argb(), Some(0x4000_0000));
        assert_eq!(s.line_width, DEFAULT_LINE_WIDTH);
    }

    #[test]
    fn flags_table() {
        let cases = [
            (false, false, Alignment::Center, Background::Transparent, 0),
            (true, false, Alignment::Center, Background::Transparent, 1),
            (false, true, Alignment::Center, Background::Transparent, 2),
            (false, false, Alignment::Left, Background::Transparent, 8),
            (false, false, Alignment::Right, Background::Transparent, 16),
            (
                false,
                false,
                Alignment::Center,
                Background::ClientDefault,
                4,
            ),
            (true, true, Alignment::Right, Background::ClientDefault, 23),
        ];
        for (shadow, see, al, bg, want) in cases {
            let s = TextStyle {
                shadow,
                see_through: see,
                alignment: al,
                background: bg,
                ..TextStyle::default()
            };
            assert_eq!(s.flags(), want, "{shadow} {see} {al:?} {bg:?}");
        }
    }

    #[test]
    fn background_values() {
        let mut s = TextStyle {
            background: Background::Transparent,
            ..TextStyle::default()
        };
        assert_eq!(s.background_argb(), Some(0));
        s.background = Background::ClientDefault;
        assert_eq!(s.background_argb(), None);
    }

    #[test]
    fn sanitizing_repairs_bad_values() {
        let o = RenderOptions {
            text_line_height_factor: f64::NAN,
            text_y_offset: f64::INFINITY,
            hitbox_width: -1.0,
            hitbox_min_height: f64::NAN,
            teleport_duration: 200,
            text: TextStyle {
                billboard: 9,
                line_width: -5,
                scale: [f32::NAN, 2.0, f32::INFINITY],
                brightness: Some((40, 3)),
                view_range: Some(-1.0),
                ..TextStyle::default()
            },
        }
        .sanitized();
        assert_eq!(o.text_line_height_factor, 1.0);
        assert_eq!(o.text_y_offset, 0.0);
        assert_eq!(o.hitbox_width, 1.2);
        assert_eq!(o.hitbox_min_height, 0.3);
        assert_eq!(o.teleport_duration, 59);
        assert_eq!(o.text.billboard, 3);
        assert_eq!(o.text.line_width, 1);
        assert_eq!(o.text.scale, [1.0, 2.0, 1.0]);
        assert_eq!(o.text.brightness, Some((15, 3)));
        assert_eq!(o.text.view_range, None);
    }

    #[test]
    fn options_follow_the_config() {
        let mut c = crate::config::Config::default();
        assert_eq!(RenderOptions::from_config(&c), RenderOptions::default());
        c.layout_line_height_factor = 0.8;
        c.layout_teleport_duration = 4;
        let o = RenderOptions::from_config(&c);
        assert_eq!(o.text_line_height_factor, 0.8);
        assert_eq!(o.teleport_duration, 4);
    }

    #[test]
    fn factor_is_clamped() {
        let with = |f| RenderOptions {
            text_line_height_factor: f,
            ..RenderOptions::default()
        };
        assert_eq!(with(100.0).sanitized().text_line_height_factor, 5.0);
        assert_eq!(with(0.0).sanitized().text_line_height_factor, 0.1);
    }
}
