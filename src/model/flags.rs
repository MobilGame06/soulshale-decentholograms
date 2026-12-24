//! Hologram, page and line flags.

use std::fmt;

/// One flag (`EnumFlag` of the original).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Flag {
    /// No placeholder and no animation refresh.
    DisableUpdating,
    /// Skip the built-in and the host placeholders.
    DisablePlaceholders,
    /// Skip animations.
    DisableAnimations,
    /// Clicks run no actions (the click event still fires).
    DisableActions,
}

impl Flag {
    /// Every flag in declaration order.
    pub const ALL: [Flag; 4] = [
        Flag::DisableUpdating,
        Flag::DisablePlaceholders,
        Flag::DisableAnimations,
        Flag::DisableActions,
    ];

    /// The file / command name (`DISABLE_UPDATING`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Flag::DisableUpdating => "DISABLE_UPDATING",
            Flag::DisablePlaceholders => "DISABLE_PLACEHOLDERS",
            Flag::DisableAnimations => "DISABLE_ANIMATIONS",
            Flag::DisableActions => "DISABLE_ACTIONS",
        }
    }

    /// Parses a name, ignoring case.
    #[must_use]
    pub fn parse(text: &str) -> Option<Flag> {
        let t = text.trim();
        Flag::ALL
            .into_iter()
            .find(|f| f.name().eq_ignore_ascii_case(t))
    }

    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

impl fmt::Display for Flag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A set of flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub struct FlagSet(u8);

impl FlagSet {
    /// The empty set.
    #[must_use]
    pub const fn empty() -> Self {
        Self(0)
    }

    /// Adds a flag; returns whether it was new.
    pub fn insert(&mut self, flag: Flag) -> bool {
        let had = self.contains(flag);
        self.0 |= flag.bit();
        !had
    }

    /// Removes a flag; returns whether it was set.
    pub fn remove(&mut self, flag: Flag) -> bool {
        let had = self.contains(flag);
        self.0 &= !flag.bit();
        had
    }

    /// Whether a flag is set.
    #[must_use]
    pub const fn contains(&self, flag: Flag) -> bool {
        self.0 & flag.bit() != 0
    }

    /// Whether no flag is set.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.0 == 0
    }

    /// The flags in declaration order.
    pub fn iter(&self) -> impl Iterator<Item = Flag> + '_ {
        Flag::ALL.into_iter().filter(|f| self.contains(*f))
    }

    /// The names in declaration order (the stored form).
    #[must_use]
    pub fn names(&self) -> Vec<String> {
        self.iter().map(|f| f.name().to_owned()).collect()
    }

    /// Reads names; unknown ones are returned so the caller can warn.
    #[must_use]
    pub fn from_names<S: AsRef<str>>(names: &[S]) -> (FlagSet, Vec<String>) {
        let mut set = FlagSet::empty();
        let mut unknown = Vec::new();
        for n in names {
            match Flag::parse(n.as_ref()) {
                Some(f) => {
                    set.insert(f);
                }
                None => unknown.push(n.as_ref().to_owned()),
            }
        }
        (set, unknown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_remove_contains() {
        let mut s = FlagSet::empty();
        assert!(s.insert(Flag::DisableActions));
        assert!(!s.insert(Flag::DisableActions));
        assert!(s.contains(Flag::DisableActions));
        assert!(!s.contains(Flag::DisableUpdating));
        assert!(s.remove(Flag::DisableActions));
        assert!(!s.remove(Flag::DisableActions));
        assert!(s.is_empty());
    }

    #[test]
    fn names_round_trip_and_ignore_case() {
        let (s, unknown) = FlagSet::from_names(&["disable_animations", "DISABLE_UPDATING", "nope"]);
        assert_eq!(unknown, vec!["nope".to_owned()]);
        assert_eq!(s.names(), vec!["DISABLE_UPDATING", "DISABLE_ANIMATIONS"]);
        let (again, none) = FlagSet::from_names(&s.names());
        assert_eq!(again, s);
        assert!(none.is_empty());
    }

    #[test]
    fn all_flags_have_distinct_bits() {
        let mut s = FlagSet::empty();
        for f in Flag::ALL {
            assert!(s.insert(f));
        }
        assert_eq!(s.iter().count(), 4);
    }
}
