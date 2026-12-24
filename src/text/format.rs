//! Line text formatting.
//!
//! Order of processing (FEATURES 5): custom replacements, built-ins (`{player}`, `{page}`,
//! `{pages}`), host placeholders, animations, then the colour pass. [`Formatter::format`] runs
//! that order against small traits so it is testable without a server. WP2 implements the
//! colour pass ([`ColorPass`], `color::FullColors`) with gradients and rainbow, the cache and the real placeholder
//! adapter live in `color.rs`, `cache.rs`, `replace.rs` and `host/resolver.rs`; this file keeps the
//! traits and the order of processing.

use crate::model::animation::{FrameSource, contains_animations};
use crate::model::{Flag, FlagSet, PlayerId};

/// Resolves host placeholders (`%player_name%`) for a viewer. The SDK adapter calls
/// `services::resolve_placeholders`; never call it from a packet listener.
pub trait PlaceholderResolver: Send + Sync {
    /// Returns the text with placeholders replaced; unresolved ones stay as written.
    fn resolve(&self, viewer: Option<PlayerId>, text: &str) -> String;
}

/// A resolver that changes nothing (used when no provider is installed, and in tests).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoPlaceholders;

impl PlaceholderResolver for NoPlaceholders {
    fn resolve(&self, _viewer: Option<PlayerId>, text: &str) -> String {
        text.to_owned()
    }
}

/// Turns colour syntax into the `&`-code text the SDK reads (`Text::legacy`).
pub trait ColorPass: Send + Sync {
    /// Processes one line.
    fn process(&self, text: &str) -> String;

    /// Like [`process`](Self::process) for text that will not repeat (animation frames, text
    /// with placeholders): implementations with a cache skip it.
    fn process_uncached(&self, text: &str) -> String {
        self.process(text)
    }
}

/// The minimal colour pass: `<#rrggbb>` and `{#rrggbb}` become `&#rrggbb`; `&u`, gradients and
/// rainbow tags are left alone. Only the default of an unconfigured runtime; the adapter
/// installs `color::CachedColors`.
#[derive(Debug, Clone, Copy, Default)]
pub struct HexColors;

impl ColorPass for HexColors {
    fn process(&self, text: &str) -> String {
        convert_hex_tags(text)
    }
}

/// Converts `<#rrggbb>` / `{#rrggbb}` to `&#rrggbb`. Closing tags (`</#rrggbb>`) stay.
#[must_use]
pub fn convert_hex_tags(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < b.len() {
        let open = b[i];
        if (open == b'<' || open == b'{')
            && b.get(i + 1) == Some(&b'#')
            && b.len() >= i + 9
            && b[i + 2..i + 8].iter().all(u8::is_ascii_hexdigit)
            && b[i + 8] == if open == b'<' { b'>' } else { b'}' }
        {
            out.push_str("&#");
            out.push_str(&text[i + 2..i + 8]);
            i += 9;
            continue;
        }
        let ch = text[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub use super::replace::{apply_builtins, apply_replacements, contains_placeholders};

/// Per-render inputs.
#[derive(Debug, Clone)]
pub struct FormatContext {
    /// The viewer, for host placeholders.
    pub viewer: Option<PlayerId>,
    /// The viewer's name for `{player}`.
    pub player_name: String,
    /// 1-based page number for `{page}`.
    pub page: usize,
    /// Page count for `{pages}`.
    pub pages: usize,
    /// Flags of the line (the hologram and page flags are or-ed in by the caller).
    pub flags: FlagSet,
    /// The animation tick.
    pub tick: u64,
}

/// What a formatted line is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Formatted {
    /// Text in `&` colour syntax, ready for `Text::legacy`.
    pub legacy: String,
    /// The source has placeholders (it needs refreshing every update interval).
    pub dynamic_placeholders: bool,
    /// The source has animation tags (it needs refreshing every tick).
    pub dynamic_animations: bool,
}

/// Runs the pipeline.
pub struct Formatter<'a> {
    /// `custom-replacements`.
    pub replacements: &'a [(String, String)],
    /// Host placeholders.
    pub placeholders: &'a dyn PlaceholderResolver,
    /// Animation frames.
    pub animations: &'a dyn FrameSource,
    /// The colour pass.
    pub colors: &'a dyn ColorPass,
    /// `allow-placeholders-inside-animations`.
    pub placeholders_in_animations: bool,
}

impl Formatter<'_> {
    /// Formats one line of content for one viewer.
    #[must_use]
    pub fn format(&self, content: &str, ctx: &FormatContext) -> Formatted {
        let dynamic_placeholders = contains_placeholders(content);
        let mut text = apply_replacements(content, self.replacements);
        let dynamic_animations = contains_animations(&text);
        let placeholders_on = !ctx.flags.contains(Flag::DisablePlaceholders);
        if placeholders_on {
            text = apply_builtins(&text, &ctx.player_name, ctx.page, ctx.pages);
            text = self.placeholders.resolve(ctx.viewer, &text);
        }
        if dynamic_animations && !ctx.flags.contains(Flag::DisableAnimations) {
            let inside = self.placeholders_in_animations && placeholders_on;
            let post = |frame: &str| {
                if inside {
                    self.placeholders.resolve(ctx.viewer, frame)
                } else {
                    frame.to_owned()
                }
            };
            text = self.animations.expand(&text, ctx.tick, &post);
        }
        // Lines that change with time or viewer would only fill the colour cache.
        let legacy = if dynamic_placeholders || dynamic_animations {
            self.colors.process_uncached(&text)
        } else {
            self.colors.process(&text)
        };
        Formatted {
            legacy,
            dynamic_placeholders,
            dynamic_animations,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::animation::{AnimationTag, NoAnimations, find_tags};

    fn ctx() -> FormatContext {
        FormatContext {
            viewer: None,
            player_name: "Steve".into(),
            page: 2,
            pages: 3,
            flags: FlagSet::empty(),
            tick: 0,
        }
    }

    struct Upper;
    impl PlaceholderResolver for Upper {
        fn resolve(&self, _: Option<PlayerId>, t: &str) -> String {
            t.replace("%x%", "X")
        }
    }

    struct Fixed;
    impl FrameSource for Fixed {
        fn frame(&self, tag: &AnimationTag, _: u64) -> Option<String> {
            (tag.name == "known").then(|| format!("[{}]", tag.body))
        }
    }

    #[test]
    fn hex_tags() {
        assert_eq!(
            convert_hex_tags("<#ff8800>a{#00FF00}b</#ff8800>"),
            "&#ff8800a&#00FF00b</#ff8800>"
        );
        assert_eq!(convert_hex_tags("<#ff88>x"), "<#ff88>x");
        assert_eq!(convert_hex_tags("ünï <#abcdef>"), "ünï &#abcdef");
    }

    #[test]
    fn builtins_placeholders_and_flags() {
        let f = Formatter {
            replacements: &[],
            placeholders: &Upper,
            animations: &NoAnimations,
            colors: &HexColors,
            placeholders_in_animations: false,
        };
        let out = f.format("{player} {page}/{pages} %x% <#112233>y", &ctx());
        assert_eq!(out.legacy, "Steve 2/3 X &#112233y");
        assert!(out.dynamic_placeholders && !out.dynamic_animations);
        let mut c = ctx();
        c.flags.insert(Flag::DisablePlaceholders);
        assert_eq!(f.format("{player} %x%", &c).legacy, "{player} %x%");
    }

    #[test]
    fn animation_tags_are_found_and_expanded() {
        let tags = find_tags("a <#ANIM:known:&a,&b>text</#ANIM> b {ANIM:other}z{/ANIM}");
        assert_eq!(tags.len(), 2);
        assert_eq!(tags[0].tag.name, "known");
        assert_eq!(tags[0].tag.args, vec!["&a".to_owned(), "&b".to_owned()]);
        assert_eq!(tags[0].tag.body, "text");
        let f = Formatter {
            replacements: &[],
            placeholders: &NoPlaceholders,
            animations: &Fixed,
            colors: &HexColors,
            placeholders_in_animations: false,
        };
        let out = f.format("a <#ANIM:known>t</#ANIM> {ANIM:other}z{/ANIM}", &ctx());
        assert_eq!(out.legacy, "a [t] {ANIM:other}z{/ANIM}");
        assert!(out.dynamic_animations);
        let mut c = ctx();
        c.flags.insert(Flag::DisableAnimations);
        assert!(
            f.format("<#ANIM:known>t</#ANIM>", &c)
                .legacy
                .contains("</#ANIM>")
        );
    }

    #[test]
    fn no_tags_in_plain_text_or_unterminated() {
        assert!(find_tags("hello {world} <b>").is_empty());
        assert!(find_tags("<#ANIM:x>never closed").is_empty());
    }

    fn full<'a>(
        repl: &'a [(String, String)],
        ph: &'a dyn PlaceholderResolver,
        an: &'a dyn FrameSource,
    ) -> Formatter<'a> {
        Formatter {
            replacements: repl,
            placeholders: ph,
            animations: an,
            colors: &crate::text::color::FullColors,
            placeholders_in_animations: false,
        }
    }

    #[test]
    fn replacement_runs_before_builtins_and_placeholders() {
        let repl = vec![("[me]".to_owned(), "{player} %x%".to_owned())];
        let f = full(&repl, &Upper, &NoAnimations);
        assert_eq!(f.format("[me]", &ctx()).legacy, "Steve X");
        assert!(f.format("[me]", &ctx()).dynamic_placeholders == contains_placeholders("[me]"));
    }

    #[test]
    fn replacements_apply_even_with_disabled_placeholders() {
        let repl = vec![("[x]".to_owned(), "#".to_owned())];
        let f = full(&repl, &Upper, &NoAnimations);
        let mut c = ctx();
        c.flags.insert(Flag::DisablePlaceholders);
        assert_eq!(f.format("[x]{player}%x%", &c).legacy, "#{player}%x%");
    }

    #[test]
    fn placeholder_output_goes_through_the_colour_pass() {
        struct Gradient;
        impl PlaceholderResolver for Gradient {
            fn resolve(&self, _: Option<PlayerId>, t: &str) -> String {
                t.replace("%g%", "<#000000>ab</#ffffff>")
            }
        }
        let f = full(&[], &Gradient, &NoAnimations);
        assert_eq!(f.format("%g%", &ctx()).legacy, "&#000000a&#ffffffb");
    }

    #[test]
    fn placeholders_in_frames_are_optional() {
        struct Ph;
        impl FrameSource for Ph {
            fn frame(&self, _: &AnimationTag, _: u64) -> Option<String> {
                Some("%x% <#000000>ab</#ffffff>".to_owned())
            }
        }
        let mut f = full(&[], &Upper, &Ph);
        let c = ctx();
        assert_eq!(
            f.format("<#ANIM:any>t</#ANIM>", &c).legacy,
            "%x% &#000000a&#ffffffb"
        );
        f.placeholders_in_animations = true;
        assert_eq!(
            f.format("<#ANIM:any>t</#ANIM>", &c).legacy,
            "X &#000000a&#ffffffb"
        );
    }

    #[test]
    fn rainbow_u_is_animated_by_tick() {
        let f = full(&[], &NoPlaceholders, &NoAnimations);
        let mut a = ctx();
        a.tick = 0;
        let mut b = ctx();
        b.tick = 7;
        let fa = f.format("&uHello", &a);
        let fb = f.format("&uHello", &b);
        assert_ne!(fa.legacy, fb.legacy);
        assert!(fa.dynamic_animations);
        assert!(!fa.legacy.contains("&u"));
        // With animations disabled the code is left to the colour pass: static, whatever the tick.
        a.flags.insert(Flag::DisableAnimations);
        b.flags.insert(Flag::DisableAnimations);
        assert_eq!(
            f.format("&uHello", &a).legacy,
            f.format("&uHello", &b).legacy
        );
    }

    #[test]
    fn static_line_flags() {
        let f = full(&[], &NoPlaceholders, &NoAnimations);
        let out = f.format("&6plain <#ff0000>red", &ctx());
        assert_eq!(out.legacy, "&6plain &#ff0000red");
        assert!(!out.dynamic_placeholders && !out.dynamic_animations);
        assert_eq!(f.format("", &ctx()).legacy, "");
    }

    #[test]
    fn same_input_same_output_with_cache() {
        let cached = crate::text::color::CachedColors::new(5);
        let f = Formatter {
            replacements: &[],
            placeholders: &NoPlaceholders,
            animations: &NoAnimations,
            colors: &cached,
            placeholders_in_animations: false,
        };
        let a = f.format("<#000000>abc</#ffffff>", &ctx());
        let b = f.format("<#000000>abc</#ffffff>", &ctx());
        assert_eq!(a, b);
        assert_eq!(cached.cached(), 1);
    }
}
