//! Animation definitions and the step math shared by built-in and custom animations.
//!
//! The syntax in a line is `<#ANIM:name>text</#ANIM>` or `<#ANIM:name:arg1,arg2>text</#ANIM>`.
//! Work package WP8 implements the built-in frame generators behind [`FrameSource`].

use serde::Deserialize;

mod builtin;
mod custom;
#[cfg(test)]
mod edge_b_anim;
mod files;
mod schedule;
mod set;
mod strip;
mod tags;

pub use builtin::{Builtin, DEFAULT_COLORS, Plain};
pub use custom::parse_custom;
pub use files::{load_custom_dir, read_custom_files};
pub use schedule::{next_due, period_steps, period_ticks, same_step};
pub use set::{AnimationSet, CompiledLine, Sequence, split_args};
pub use strip::{extract_special_formatting, strip_legacy_color_codes};
pub use tags::{TagMatch, contains_animations, find_tags, java_split_commas};

/// Names of the built-in animations (aliases are listed in [`canonical_name`]).
pub const BUILTINS: [&str; 5] = ["colors", "wave", "burn", "typewriter", "scroll"];

/// Timing of an animation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timing {
    /// Ticks per step (at least 1).
    pub speed: u32,
    /// Ticks to wait after the last step.
    pub pause: u32,
}

/// Default timing of a built-in animation.
#[must_use]
pub fn builtin_timing(name: &str) -> Option<Timing> {
    let (speed, pause) = match canonical_name(name)? {
        "colors" => (4, 0),
        "wave" | "burn" => (2, 40),
        "typewriter" => (3, 20),
        "scroll" => (3, 0),
        _ => return None,
    };
    Some(Timing { speed, pause })
}

/// The canonical built-in name for a name or alias (`colours` is `colors`), ignoring case.
#[must_use]
pub fn canonical_name(name: &str) -> Option<&'static str> {
    let n = name.trim().to_ascii_lowercase();
    match n.as_str() {
        "colours" => Some("colors"),
        other => BUILTINS.into_iter().find(|b| *b == other),
    }
}

/// The step shown at `tick`: `step = tick / speed`, the period is `max_step + pause / speed`
/// steps, the result is `step mod period` clamped to `max_step`.
///
/// `max_step` is the index of the last step (`steps.len() - 1`).
#[must_use]
pub fn step_at(tick: u64, timing: Timing, max_step: usize) -> usize {
    let speed = u64::from(timing.speed.max(1));
    let step = tick / speed;
    let period = (max_step as u64)
        .saturating_add(u64::from(timing.pause) / speed)
        .max(1);
    let current = step % period;
    usize::try_from(current).unwrap_or(usize::MAX).min(max_step)
}

/// A custom animation read from `animations/<name>.yml`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct CustomAnimation {
    /// Ticks per step (default 1).
    #[serde(default = "one")]
    pub speed: u32,
    /// Ticks to wait at the end (default 1).
    #[serde(default = "one")]
    pub pause: u32,
    /// The steps; `{text}` is replaced by the body between the tags.
    #[serde(default)]
    pub steps: Vec<String>,
}

const fn one() -> u32 {
    1
}

impl CustomAnimation {
    /// The timing of the animation.
    #[must_use]
    pub fn timing(&self) -> Timing {
        Timing {
            speed: self.speed.max(1),
            pause: self.pause,
        }
    }

    /// The frame at `tick` for the tag body `text`; `None` when there are no steps.
    #[must_use]
    pub fn frame(&self, tick: u64, text: &str) -> Option<String> {
        if self.steps.is_empty() {
            return None;
        }
        let i = step_at(tick, self.timing(), self.steps.len() - 1);
        Some(self.steps[i].replace("{text}", text))
    }
}

/// The animation name of a file: the file stem without a leading `animation_`.
#[must_use]
pub fn name_from_file(file_name: &str) -> Option<String> {
    let stem = file_name.strip_suffix(".yml")?;
    let stem = stem.strip_prefix("animation_").unwrap_or(stem);
    (!stem.is_empty()).then(|| stem.to_owned())
}

/// A parsed `<#ANIM:...>` tag with the byte range of the whole tag pair in the source text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnimationTag {
    /// Animation name as written.
    pub name: String,
    /// Arguments (comma separated after the second `:`).
    pub args: Vec<String>,
    /// The text between the tags.
    pub body: String,
}

/// Source of animation frames. WP8 implements it for the built-ins and the custom files.
pub trait FrameSource: Send + Sync {
    /// The rendered legacy text for one tag at `tick`, or `None` when the animation is unknown
    /// (the tag is then left unchanged).
    fn frame(&self, tag: &AnimationTag, tick: u64) -> Option<String>;

    /// Expands every tag pair and `&u` of `text` for `tick`; unknown animations stay as written.
    /// `post` runs over every frame text (placeholders inside animations). The default handles
    /// top level tags through [`frame`](Self::frame); the full set also handles nesting.
    fn expand(&self, text: &str, tick: u64, post: &dyn Fn(&str) -> String) -> String {
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for m in tags::find_tags(text) {
            out.push_str(&text[last..m.range.start]);
            match self.frame(&m.tag, tick) {
                Some(frame) => out.push_str(&post(&frame)),
                None => out.push_str(&text[m.range.clone()]),
            }
            last = m.range.end;
        }
        out.push_str(&text[last..]);
        set::AnimationSet::replace_rainbow(&out, tick)
    }

    /// Names of the custom animations (the web editor lists them); none by default.
    fn custom_names(&self) -> Vec<String> {
        Vec::new()
    }

    /// The first tick after `tick` at which [`expand`](Self::expand) of `text` can give another
    /// result; `None` when it never changes. The default is "next tick" (always safe).
    fn next_due(&self, _text: &str, tick: u64) -> Option<u64> {
        tick.checked_add(1)
    }
}

/// A [`FrameSource`] that knows no animation: tags stay as written.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoAnimations;

impl FrameSource for NoAnimations {
    fn frame(&self, _tag: &AnimationTag, _tick: u64) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step_math_cycles_with_pause() {
        let t = Timing { speed: 2, pause: 4 };
        // max_step 3 => period 3 + 2 = 5 steps = 10 ticks.
        let seq: Vec<usize> = (0..12).step_by(2).map(|k| step_at(k, t, 3)).collect();
        assert_eq!(seq, vec![0, 1, 2, 3, 3, 0]);
        assert_eq!(step_at(1, t, 3), 0);
    }

    #[test]
    fn step_math_never_exceeds_max_or_divides_by_zero() {
        let t = Timing { speed: 0, pause: 0 };
        assert_eq!(step_at(100, t, 0), 0);
        assert!(
            step_at(
                u64::MAX,
                Timing {
                    speed: 1,
                    pause: 1000
                },
                5
            ) <= 5
        );
    }

    #[test]
    fn builtin_names_and_timing() {
        assert_eq!(canonical_name("Colours"), Some("colors"));
        assert_eq!(canonical_name("nope"), None);
        assert_eq!(
            builtin_timing("wave"),
            Some(Timing {
                speed: 2,
                pause: 40
            })
        );
        assert_eq!(
            builtin_timing("typewriter"),
            Some(Timing {
                speed: 3,
                pause: 20
            })
        );
    }

    #[test]
    fn custom_animation_from_yaml() {
        let a: CustomAnimation =
            serde_yaml_ng::from_str("speed: 2\npause: 20\nsteps: ['A {text}', 'B']").unwrap();
        assert_eq!(a.frame(0, "x").as_deref(), Some("A x"));
        assert_eq!(a.frame(2, "x").as_deref(), Some("B"));
        let defaults: CustomAnimation = serde_yaml_ng::from_str("steps: [a]").unwrap();
        assert_eq!((defaults.speed, defaults.pause), (1, 1));
        let none: CustomAnimation = serde_yaml_ng::from_str("speed: 1").unwrap();
        assert_eq!(none.frame(0, "x"), None);
    }

    #[test]
    fn file_names() {
        assert_eq!(
            name_from_file("animation_spin.yml").as_deref(),
            Some("spin")
        );
        assert_eq!(name_from_file("spin.yml").as_deref(), Some("spin"));
        assert_eq!(name_from_file("spin.txt"), None);
        assert_eq!(name_from_file(".yml"), None);
    }
}
