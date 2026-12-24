//! The animation set: built-ins plus custom files, frame precomputation and caching.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use super::builtin::{Builtin, Plain};
use super::schedule::next_due;
use super::tags::{contains_animations, find_tags, java_split_commas};
use super::{AnimationTag, CustomAnimation, FrameSource, Timing, custom, name_from_file, step_at};

/// Most distinct (animation, args, body) sequences kept; the cache is cleared when it is full.
pub const CACHE_LIMIT: usize = 1024;
/// Sequences with more than this many characters in all frames are rendered on demand instead of
/// being precomputed.
pub const PRECOMPUTE_LIMIT: usize = 64 * 1024;
/// Deepest nesting of animations inside animation bodies.
pub const NESTING_LIMIT: usize = 8;

/// What the original writes for `&u` (the colours animation without arguments).
const RAINBOW: Builtin = Builtin::Colors;

#[derive(Debug, Clone)]
enum Kind {
    Builtin(Builtin),
    Custom(Arc<CustomAnimation>),
}

#[derive(Debug)]
enum Source {
    Builtin {
        kind: Builtin,
        raw: String,
        plain: Plain,
        args: Vec<String>,
    },
    Custom {
        steps: Arc<CustomAnimation>,
        body: String,
    },
}

/// The frames of one (animation, args, body): all of them when small enough, else rendered
/// per call. Frames only depend on the step, so [`Sequence::frame_at`] is a table lookup.
#[derive(Debug)]
pub struct Sequence {
    timing: Timing,
    max_step: usize,
    frames: Option<Vec<String>>,
    source: Source,
}

impl Sequence {
    fn build(kind: &Kind, args: Vec<String>, body: &str) -> Option<Self> {
        match kind {
            Kind::Builtin(b) => {
                let plain = Plain::new(body);
                let max_step = b.max_step(&plain, &args);
                let mut seq = Self {
                    timing: b.timing(),
                    max_step,
                    frames: None,
                    source: Source::Builtin {
                        kind: *b,
                        raw: body.to_owned(),
                        plain,
                        args,
                    },
                };
                let cost = (max_step + 1).saturating_mul(body.chars().count() + 16);
                if cost <= PRECOMPUTE_LIMIT {
                    seq.frames = Some((0..=max_step).map(|s| seq.render(s)).collect());
                }
                Some(seq)
            }
            Kind::Custom(anim) => {
                if anim.steps.is_empty() {
                    return None;
                }
                let mut seq = Self {
                    timing: anim.timing(),
                    max_step: anim.steps.len() - 1,
                    frames: None,
                    source: Source::Custom {
                        steps: Arc::clone(anim),
                        body: body.to_owned(),
                    },
                };
                let cost = anim
                    .steps
                    .len()
                    .saturating_mul(body.chars().count() + 16 + anim.steps[0].len());
                if cost <= PRECOMPUTE_LIMIT {
                    seq.frames = Some((0..=seq.max_step).map(|s| seq.render(s)).collect());
                }
                Some(seq)
            }
        }
    }

    fn render(&self, step: usize) -> String {
        match &self.source {
            Source::Builtin {
                kind,
                raw,
                plain,
                args,
            } => kind.render(raw, plain, args, step),
            Source::Custom { steps, body } => steps
                .steps
                .get(step.min(steps.steps.len().saturating_sub(1)))
                .map(|s| s.replace("{text}", body))
                .unwrap_or_default(),
        }
    }

    /// The timing of the sequence.
    #[must_use]
    pub fn timing(&self) -> Timing {
        self.timing
    }

    /// The index of the last step (`maxSteps` of the original).
    #[must_use]
    pub fn max_step(&self) -> usize {
        self.max_step
    }

    /// The frame shown at `tick`.
    #[must_use]
    pub fn frame_at(&self, tick: u64) -> String {
        let step = step_at(tick, self.timing, self.max_step);
        match &self.frames {
            Some(frames) => frames
                .get(step.min(frames.len().saturating_sub(1)))
                .cloned()
                .unwrap_or_default(),
            None => self.render(step),
        }
    }

    /// The first tick after `tick` at which the frame text can differ.
    #[must_use]
    pub fn next_due(&self, tick: u64) -> Option<u64> {
        next_due(tick, self.timing, self.max_step)
    }

    /// Whether all frames are precomputed.
    #[must_use]
    pub fn is_precomputed(&self) -> bool {
        self.frames.is_some()
    }
}

type Key = (String, Vec<String>, String);

/// All animations known to the plugin. Immutable once built: `/dh reload` builds a new set and
/// installs it in the runtime slot, so frames of a set never go stale.
#[derive(Debug, Default)]
pub struct AnimationSet {
    custom: HashMap<String, Arc<CustomAnimation>>,
    cache: Mutex<HashMap<Key, Arc<Sequence>>>,
}

impl AnimationSet {
    /// A set with only the built-in animations.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds a set from custom animation files given as `(relative file name, content)`.
    /// A file that cannot be read or has no steps is skipped with a warning; a later file with the
    /// same name replaces an earlier one; a custom animation named like a built-in replaces it.
    #[must_use]
    pub fn from_files<I>(files: I) -> (Self, Vec<String>)
    where
        I: IntoIterator<Item = (String, String)>,
    {
        let mut set = Self::new();
        let mut warnings = Vec::new();
        for (file, content) in files {
            let Some(name) = name_from_file(&file) else {
                warnings.push(format!("Ignoring animation file '{file}': not a .yml file"));
                continue;
            };
            match custom::parse_custom(&content) {
                Ok(anim) if anim.steps.is_empty() => {
                    warnings.push(format!("Animation file '{file}' has no steps"));
                }
                Ok(anim) => {
                    set.custom.insert(name, Arc::new(anim));
                }
                Err(e) => {
                    warnings.push(format!("Failed to load animation from file '{file}': {e}"))
                }
            }
        }
        (set, warnings)
    }

    /// Adds or replaces one custom animation.
    pub fn insert_custom(&mut self, name: &str, anim: CustomAnimation) {
        self.custom.insert(name.to_owned(), Arc::new(anim));
        self.clear_cache();
    }

    /// Names of the custom animations, sorted.
    #[must_use]
    pub fn custom_names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.custom.keys().cloned().collect();
        v.sort();
        v
    }

    /// Number of custom animations.
    #[must_use]
    pub fn custom_count(&self) -> usize {
        self.custom.len()
    }

    /// Drops all cached sequences.
    pub fn clear_cache(&self) {
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clear();
    }

    /// Number of cached sequences.
    #[must_use]
    pub fn cache_len(&self) -> usize {
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Whether `name` is a known animation (custom files first, then the built-ins).
    #[must_use]
    pub fn knows(&self, name: &str) -> bool {
        self.resolve(name).is_some()
    }

    fn resolve(&self, name: &str) -> Option<Kind> {
        if let Some(c) = self.custom.get(name) {
            return Some(Kind::Custom(Arc::clone(c)));
        }
        Builtin::from_name(name).map(Kind::Builtin)
    }

    fn cache_name(kind: &Kind, name: &str) -> String {
        match kind {
            Kind::Builtin(b) => format!("b:{}", b.name()),
            Kind::Custom(_) => format!("c:{name}"),
        }
    }

    /// The (shared) sequence for a tag, built on first use. `None` for an unknown animation or
    /// a custom animation without steps.
    #[must_use]
    pub fn sequence(&self, name: &str, args: &[String], body: &str) -> Option<Arc<Sequence>> {
        let kind = self.resolve(name)?;
        let mut args = args.to_vec();
        while args.last().is_some_and(String::is_empty) {
            args.pop();
        }
        let key = (Self::cache_name(&kind, name), args, body.to_owned());
        {
            let cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(hit) = cache.get(&key) {
                return Some(Arc::clone(hit));
            }
        }
        let seq = Arc::new(Sequence::build(&kind, key.1.clone(), body)?);
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if cache.len() >= CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(key, Arc::clone(&seq));
        Some(seq)
    }

    fn tag_sequence(&self, tag: &AnimationTag, tick: u64, depth: usize) -> Option<Arc<Sequence>> {
        self.resolve(&tag.name)?;
        if depth < NESTING_LIMIT && contains_animations(&tag.body) {
            // The body changes with the tick: expand it first and skip the cache.
            let body = self.expand_depth(&tag.body, tick, depth + 1, None);
            let kind = self.resolve(&tag.name)?;
            let mut args = tag.args.clone();
            while args.last().is_some_and(String::is_empty) {
                args.pop();
            }
            return Sequence::build(&kind, args, &body).map(Arc::new);
        }
        self.sequence(&tag.name, &tag.args, &tag.body)
    }

    /// The frame text of one tag at `tick`; `None` for an unknown animation.
    #[must_use]
    pub fn tag_frame(&self, tag: &AnimationTag, tick: u64) -> Option<String> {
        self.tag_sequence(tag, tick, 0).map(|s| s.frame_at(tick))
    }

    /// Replaces every `&u` by the colours frame at `tick`.
    #[must_use]
    pub fn replace_rainbow(text: &str, tick: u64) -> String {
        if !text.contains("&u") {
            return text.to_owned();
        }
        let plain = Plain::new("");
        let step = step_at(tick, RAINBOW.timing(), RAINBOW.max_step(&plain, &[]));
        text.replace("&u", &RAINBOW.render("", &plain, &[], step))
    }

    /// Expands all tags and `&u` of `text` for `tick`; unknown animations stay as written.
    #[must_use]
    pub fn expand(&self, text: &str, tick: u64) -> String {
        self.expand_depth(text, tick, 0, None)
    }

    /// Like [`expand`](Self::expand), and runs `post` over every frame text (the engine passes
    /// the placeholder resolver for `allow-placeholders-inside-animations`).
    #[must_use]
    pub fn expand_with(&self, text: &str, tick: u64, post: &dyn Fn(&str) -> String) -> String {
        self.expand_depth(text, tick, 0, Some(post))
    }

    fn expand_depth(
        &self,
        text: &str,
        tick: u64,
        depth: usize,
        post: Option<&dyn Fn(&str) -> String>,
    ) -> String {
        let tags = find_tags(text);
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for m in tags {
            out.push_str(&text[last..m.range.start]);
            match self.tag_sequence(&m.tag, tick, depth) {
                Some(seq) => {
                    let frame = seq.frame_at(tick);
                    match post {
                        Some(f) => out.push_str(&f(&frame)),
                        None => out.push_str(&frame),
                    }
                }
                None => out.push_str(&text[m.range.clone()]),
            }
            last = m.range.end;
        }
        out.push_str(&text[last..]);
        Self::replace_rainbow(&out, tick)
    }

    /// The first tick after `tick` at which `expand(text, _)` can change, or `None` when the
    /// text is static (or every animation in it is constant).
    #[must_use]
    pub fn next_due(&self, text: &str, tick: u64) -> Option<u64> {
        self.next_due_depth(text, tick, 0)
    }

    fn next_due_depth(&self, text: &str, tick: u64, depth: usize) -> Option<u64> {
        let mut due: Option<u64> = None;
        let mut merge = |d: Option<u64>| {
            if let Some(d) = d {
                due = Some(due.map_or(d, |c| c.min(d)));
            }
        };
        if text.contains("&u") {
            let plain = Plain::new("");
            merge(next_due(
                tick,
                RAINBOW.timing(),
                RAINBOW.max_step(&plain, &[]),
            ));
        }
        for m in find_tags(text) {
            if let Some(seq) = self.tag_sequence(&m.tag, tick, depth) {
                merge(seq.next_due(tick));
            }
            if depth < NESTING_LIMIT && contains_animations(&m.tag.body) {
                merge(self.next_due_depth(&m.tag.body, tick, depth + 1));
            }
        }
        due
    }

    /// Parses `text` once for a display line: the tags are cut out and remembered with their
    /// position; [`CompiledLine::apply`] puts the frames back per tick. `&u` counts as a
    /// `colors` tag. Unknown animations stay in the text.
    #[must_use]
    pub fn compile(&self, text: &str) -> CompiledLine {
        let text = text.replace("&u", "<#ANIM:colors></#ANIM>");
        let mut cleaned = String::with_capacity(text.len());
        let mut anims = Vec::new();
        let mut last = 0;
        for m in find_tags(&text) {
            if !self.knows(&m.tag.name) {
                continue;
            }
            cleaned.push_str(&text[last..m.range.start]);
            anims.push((cleaned.len(), m.tag));
            last = m.range.end;
        }
        cleaned.push_str(&text[last..]);
        CompiledLine {
            text: cleaned,
            anims,
        }
    }
}

impl FrameSource for AnimationSet {
    fn frame(&self, tag: &AnimationTag, tick: u64) -> Option<String> {
        self.tag_frame(tag, tick)
    }

    fn expand(&self, text: &str, tick: u64, post: &dyn Fn(&str) -> String) -> String {
        self.expand_with(text, tick, post)
    }

    fn next_due(&self, text: &str, tick: u64) -> Option<u64> {
        AnimationSet::next_due(self, text, tick)
    }

    fn custom_names(&self) -> Vec<String> {
        AnimationSet::custom_names(self)
    }
}

/// A text line with its animation tags cut out (the display hologram form).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledLine {
    text: String,
    anims: Vec<(usize, AnimationTag)>,
}

impl CompiledLine {
    /// The static part of the line (tags removed).
    #[must_use]
    pub fn static_text(&self) -> &str {
        &self.text
    }

    /// Whether the line has any animation.
    #[must_use]
    pub fn is_animated(&self) -> bool {
        !self.anims.is_empty()
    }

    /// The line at `tick`: each frame inserted where its tag was, in source order.
    #[must_use]
    pub fn apply(&self, set: &AnimationSet, tick: u64) -> String {
        if self.anims.is_empty() {
            return self.text.clone();
        }
        let mut out = String::with_capacity(self.text.len() + 16);
        let mut last = 0;
        for (pos, tag) in &self.anims {
            let pos = (*pos).min(self.text.len());
            out.push_str(&self.text[last..pos]);
            if let Some(frame) = set.tag_frame(tag, tick) {
                out.push_str(&frame);
            }
            last = pos;
        }
        out.push_str(&self.text[last..]);
        out
    }

    /// The first tick after `tick` at which the line can change.
    #[must_use]
    pub fn next_due(&self, set: &AnimationSet, tick: u64) -> Option<u64> {
        self.anims
            .iter()
            .filter_map(|(_, tag)| set.tag_sequence(tag, tick, 0)?.next_due(tick))
            .min()
    }
}

/// Splits an argument string `a,b,c` the way the original does (Java `split`).
#[must_use]
pub fn split_args(args: &str) -> Vec<String> {
    java_split_commas(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_of(list: &[(&str, &str)]) -> AnimationSet {
        let (set, warnings) =
            AnimationSet::from_files(list.iter().map(|(n, c)| ((*n).to_owned(), (*c).to_owned())));
        assert!(warnings.is_empty(), "{warnings:?}");
        set
    }

    #[test]
    fn expand_builtin_tags_golden() {
        let set = AnimationSet::new();
        let cases = [
            (0, "<#ANIM:colors>Hi</#ANIM>", "&cHi"),
            (4, "<#ANIM:colors>Hi</#ANIM>", "&6Hi"),
            (4, "<#ANIM:colours>Hi</#ANIM>", "&6Hi"),
            (8, "x <#ANIM:colors:&1,&2,&3>Hi</#ANIM> y", "x &3Hi y"),
            (6, "<#ANIM:typewriter>Hello</#ANIM>", "He"),
            (4, "{ANIM:wave:&7,&b}abcd{/ANIM}", "&7a&bb&7cd"),
            (2, "<#ANIM:burn:&f,&e>ab</#ANIM>!", "&ea&fb!"),
            (3, "<#ANIM:scroll>abcdef</#ANIM>", "bcde"),
            (0, "no animation &c here", "no animation &c here"),
            (0, "", ""),
        ];
        for (tick, input, want) in cases {
            assert_eq!(set.expand(input, tick), want, "tick {tick} input {input:?}");
        }
    }

    #[test]
    fn unknown_animation_leaves_the_tag_unchanged() {
        let set = AnimationSet::new();
        let t = "a <#ANIM:nope>x</#ANIM> b <#ANIM:colors>y</#ANIM>";
        assert_eq!(set.expand(t, 0), "a <#ANIM:nope>x</#ANIM> b &cy");
        let tag = AnimationTag {
            name: "nope".into(),
            args: vec![],
            body: "x".into(),
        };
        assert!(set.tag_frame(&tag, 0).is_none());
        assert!(!set.knows("nope"));
        assert!(set.knows("Wave"));
    }

    #[test]
    fn rainbow_code_follows_the_colors_cycle() {
        let set = AnimationSet::new();
        assert_eq!(set.expand("&uHello", 0), "&cHello");
        assert_eq!(set.expand("&uHello", 4), "&6Hello");
        assert_eq!(set.expand("&u&u", 20), "&d&d");
        assert_eq!(AnimationSet::replace_rainbow("a&ub", 8), "a&eb");
        assert_eq!(AnimationSet::replace_rainbow("none", 8), "none");
    }

    #[test]
    fn custom_file_steps_speed_and_pause() {
        let set = set_of(&[(
            "animation_spin.yml",
            "speed: 2\npause: 4\nsteps: ['A {text}', 'B', 'C']",
        )]);
        let at = |t| set.expand("<#ANIM:spin>x</#ANIM>", t);
        // max 2, pause 2 steps -> period 4: A B C C A
        assert_eq!(
            (0..10).step_by(2).map(at).collect::<Vec<_>>(),
            ["A x", "B", "C", "C", "A x"]
        );
        assert_eq!(at(1), "A x");
        assert_eq!(set.custom_names(), vec!["spin"]);
    }

    #[test]
    fn custom_steps_default_timing_and_text_substitution() {
        let set = set_of(&[("t.yml", "steps: ['<{text}>', '{text}{text}', 'z']")]);
        // speed 1, pause 1 -> period 2 + 1 = 3.
        let got: Vec<String> = (0..4)
            .map(|t| set.expand("<#ANIM:t>ab</#ANIM>", t))
            .collect();
        assert_eq!(got, ["<ab>", "abab", "z", "<ab>"]);
    }

    #[test]
    fn custom_animation_overrides_a_builtin_and_bad_files_are_skipped() {
        let (set, warnings) = AnimationSet::from_files(vec![
            ("colors.yml".to_owned(), "steps: ['&9{text}']".to_owned()),
            ("empty.yml".to_owned(), "speed: 2".to_owned()),
            ("broken.yml".to_owned(), "steps: [".to_owned()),
            ("readme.txt".to_owned(), "x".to_owned()),
        ]);
        assert_eq!(warnings.len(), 3, "{warnings:?}");
        assert_eq!(set.expand("<#ANIM:colors>Hi</#ANIM>", 100), "&9Hi");
        assert_eq!(
            set.expand("<#ANIM:empty>Hi</#ANIM>", 0),
            "<#ANIM:empty>Hi</#ANIM>"
        );
    }

    #[test]
    fn later_file_with_the_same_name_wins() {
        let (set, _) = AnimationSet::from_files(vec![
            ("a.yml".to_owned(), "steps: [one]".to_owned()),
            ("animation_a.yml".to_owned(), "steps: [two]".to_owned()),
        ]);
        assert_eq!(set.expand("<#ANIM:a></#ANIM>", 0), "two");
    }

    #[test]
    fn nested_animations_expand_inside_out() {
        let set = AnimationSet::new();
        let t = "<#ANIM:colors><#ANIM:typewriter>Hello</#ANIM></#ANIM>";
        assert_eq!(set.expand(t, 0), "&c");
        assert_eq!(set.expand(t, 4), "&6H");
        assert_eq!(set.expand(t, 6), "&6He");
    }

    #[test]
    fn nested_depth_is_bounded() {
        let set = AnimationSet::new();
        let mut t = "x".to_owned();
        for _ in 0..40 {
            t = format!("<#ANIM:colors>{t}</#ANIM>");
        }
        let out = set.expand(&t, 4);
        assert!(!out.is_empty());
    }

    #[test]
    fn placeholders_inside_frames_via_post_hook() {
        let set = set_of(&[("p.yml", "steps: ['%x% {text}']")]);
        let out = set.expand_with("<#ANIM:p>b</#ANIM> %y%", 0, &|f| f.replace("%x%", "X"));
        assert_eq!(out, "X b %y%");
        // Without the hook the placeholder stays untouched.
        assert_eq!(set.expand("<#ANIM:p>b</#ANIM>", 0), "%x% b");
    }

    #[test]
    fn frames_are_shared_per_distinct_tag() {
        let set = AnimationSet::new();
        let a = set.sequence("colors", &[], "Hi").unwrap();
        let b = set.sequence("colours", &[], "Hi").unwrap();
        assert!(Arc::ptr_eq(&a, &b));
        let c = set.sequence("colors", &["&1".to_owned()], "Hi").unwrap();
        assert!(!Arc::ptr_eq(&a, &c));
        let d = set.sequence("colors", &[], "Ho").unwrap();
        assert!(!Arc::ptr_eq(&a, &d));
        assert_eq!(set.cache_len(), 3);
        // Trailing empty arguments do not make a new entry.
        let e = set.sequence("colors", &[String::new()], "Hi").unwrap();
        assert!(Arc::ptr_eq(&a, &e));
        set.clear_cache();
        assert_eq!(set.cache_len(), 0);
    }

    #[test]
    fn cache_is_bounded() {
        let set = AnimationSet::new();
        for i in 0..(CACHE_LIMIT * 2 + 5) {
            let _ = set.sequence("typewriter", &[], &format!("body{i}"));
        }
        assert!(set.cache_len() <= CACHE_LIMIT);
    }

    #[test]
    fn precomputed_frames_equal_on_demand_frames() {
        let set = AnimationSet::new();
        let bodies = [
            "",
            "a",
            "Hello World",
            "&c&lStyled &aText",
            "\u{4e16}\u{754c}\u{1f600}x",
        ];
        let argsets: [&[&str]; 3] = [&[], &["&1"], &["&1", "&2&l"]];
        for name in ["colors", "wave", "burn", "typewriter", "scroll"] {
            for body in bodies {
                for args in argsets {
                    let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
                    let seq = set.sequence(name, &args, body).unwrap();
                    assert!(seq.is_precomputed());
                    let mut lazy = Sequence::build(
                        &Kind::Builtin(Builtin::from_name(name).unwrap()),
                        args,
                        body,
                    )
                    .unwrap();
                    lazy.frames = None;
                    for tick in 0..400 {
                        assert_eq!(
                            seq.frame_at(tick),
                            lazy.frame_at(tick),
                            "{name} {body:?} tick {tick}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn huge_bodies_are_rendered_on_demand() {
        let set = AnimationSet::new();
        let body = "x".repeat(5000);
        let seq = set.sequence("typewriter", &[], &body).unwrap();
        assert!(!seq.is_precomputed());
        assert_eq!(seq.frame_at(30), "x".repeat(10));
        assert_eq!(seq.frame_at(3 * 5000), body);
    }

    #[test]
    fn frames_repeat_with_the_period() {
        let set = AnimationSet::new();
        for name in ["colors", "wave", "burn", "typewriter", "scroll"] {
            let seq = set
                .sequence(name, &["&1".to_owned(), "&2".to_owned()], "Hello World")
                .unwrap();
            let period = super::super::period_ticks(seq.timing(), seq.max_step());
            for tick in 0..period {
                assert_eq!(
                    seq.frame_at(tick),
                    seq.frame_at(tick + period),
                    "{name} {tick}"
                );
                assert_eq!(
                    seq.frame_at(tick),
                    seq.frame_at(tick + 7 * period),
                    "{name} {tick}"
                );
            }
        }
    }

    #[test]
    fn next_due_of_texts() {
        let set = AnimationSet::new();
        assert_eq!(set.next_due("plain", 0), None);
        assert_eq!(set.next_due("<#ANIM:colors>x</#ANIM>", 0), Some(4));
        assert_eq!(set.next_due("<#ANIM:colors>x</#ANIM>", 5), Some(8));
        assert_eq!(set.next_due("&uabc", 0), Some(4));
        assert_eq!(
            set.next_due("<#ANIM:colors>x</#ANIM><#ANIM:typewriter>abc</#ANIM>", 0),
            Some(3)
        );
        // Constant animations are never due: empty typewriter body, one colour.
        assert_eq!(set.next_due("<#ANIM:typewriter></#ANIM>", 0), None);
        assert_eq!(set.next_due("<#ANIM:colors:&1>x</#ANIM>", 0), None);
        // The text really changes at the due tick and not before.
        let t = "<#ANIM:wave:&7,&b>abcdefgh</#ANIM> <#ANIM:colors>x</#ANIM>";
        let mut tick = 0;
        for _ in 0..40 {
            let due = set.next_due(t, tick).unwrap();
            assert_eq!(set.expand(t, tick), set.expand(t, due - 1));
            assert_ne!(set.expand(t, tick), set.expand(t, due));
            tick = due;
        }
    }

    #[test]
    fn compiled_lines_insert_frames_at_the_tag_positions() {
        let set = AnimationSet::new();
        let c = set.compile("A <#ANIM:colors>x</#ANIM> B &u!");
        assert!(c.is_animated());
        assert_eq!(c.static_text(), "A  B !");
        assert_eq!(c.apply(&set, 0), "A &cx B &c!");
        assert_eq!(c.apply(&set, 4), "A &6x B &6!");
        assert_eq!(c.next_due(&set, 0), Some(4));
    }

    #[test]
    fn compiled_adjacent_tags_keep_source_order() {
        let set = AnimationSet::new();
        let c = set.compile("<#ANIM:colors>a</#ANIM><#ANIM:typewriter>bb</#ANIM>");
        assert_eq!(c.apply(&set, 6), "&6abb");
    }

    #[test]
    fn compiled_lines_keep_unknown_tags_and_static_text() {
        let set = AnimationSet::new();
        let c = set.compile("<#ANIM:zzz>q</#ANIM> plain");
        assert!(!c.is_animated());
        assert_eq!(c.apply(&set, 9), "<#ANIM:zzz>q</#ANIM> plain");
        assert_eq!(c.next_due(&set, 0), None);
        let c = set.compile("\u{4e16}<#ANIM:typewriter>ab</#ANIM>\u{754c}");
        assert_eq!(c.static_text(), "\u{4e16}\u{754c}");
        assert_eq!(c.apply(&set, 3), "\u{4e16}a\u{754c}");
    }

    #[test]
    fn compiled_line_survives_a_reload_to_a_smaller_set() {
        let set = set_of(&[("a.yml", "steps: [x]")]);
        let c = set.compile("<#ANIM:a></#ANIM>!");
        let fresh = AnimationSet::new();
        assert_eq!(c.apply(&fresh, 0), "!");
    }

    #[test]
    fn frame_source_trait_object() {
        let set: Arc<dyn FrameSource> = Arc::new(AnimationSet::new());
        let tag = AnimationTag {
            name: "colors".into(),
            args: vec!["&1".into(), "&2".into(), String::new()],
            body: "t".into(),
        };
        assert_eq!(set.frame(&tag, 4).as_deref(), Some("&2t"));
    }

    #[test]
    fn reload_builds_a_fresh_set() {
        let old = set_of(&[("a.yml", "steps: [old]")]);
        let new = set_of(&[("a.yml", "steps: [new]")]);
        assert_eq!(old.expand("<#ANIM:a></#ANIM>", 0), "old");
        assert_eq!(new.expand("<#ANIM:a></#ANIM>", 0), "new");
    }

    #[test]
    fn ticks_near_u64_max_do_not_panic() {
        let set = AnimationSet::new();
        for t in [u64::MAX, u64::MAX - 1, u64::MAX / 2] {
            let _ = set.expand("<#ANIM:wave:&7,&b>abcdefgh</#ANIM>&u", t);
            let _ = set.next_due("<#ANIM:burn:&1,&2>abc</#ANIM>", t);
        }
    }

    #[test]
    fn split_args_matches_java() {
        assert_eq!(split_args("&a,&b,"), vec!["&a", "&b"]);
        assert_eq!(split_args("&a,,&b"), vec!["&a", "", "&b"]);
    }
}
