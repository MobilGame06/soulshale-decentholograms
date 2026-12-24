//! Sound names. Actions use Bukkit enum names (`ENTITY_CREEPER_PRIMED`); the host takes vanilla
//! ids (`minecraft:entity.creeper.primed`). Vanilla ids pass through; Bukkit names go through
//! the table, which the adapter fills from the host's `sound_event` registry. A few names of the
//! pre-1.13 enum (`LEVEL_UP`, `NOTE_PLING`) are accepted too, because hologram files written for
//! old servers still use them.

use std::collections::HashMap;

#[cfg(test)]
mod edge_e_sound;

/// Maps upper-case Bukkit names to vanilla ids.
#[derive(Debug, Clone, Default)]
pub struct SoundTable {
    map: HashMap<String, String>,
}

/// Names of the pre-1.13 Bukkit `Sound` enum that were renamed, with their vanilla ids.
const LEGACY: &[(&str, &str)] = &[
    ("ANVIL_LAND", "block.anvil.land"),
    ("ANVIL_USE", "block.anvil.use"),
    ("BURP", "entity.player.burp"),
    ("CHEST_CLOSE", "block.chest.close"),
    ("CHEST_OPEN", "block.chest.open"),
    ("CLICK", "ui.button.click"),
    ("DOOR_CLOSE", "block.wooden_door.close"),
    ("DOOR_OPEN", "block.wooden_door.open"),
    ("ENDERMAN_TELEPORT", "entity.enderman.teleport"),
    ("EXPLODE", "entity.generic.explode"),
    ("FIREWORK_BLAST", "entity.firework_rocket.blast"),
    ("FIZZ", "block.fire.extinguish"),
    ("ITEM_PICKUP", "entity.item.pickup"),
    ("LEVEL_UP", "entity.player.levelup"),
    ("NOTE_BASS", "block.note_block.bass"),
    ("NOTE_BASS_DRUM", "block.note_block.basedrum"),
    ("NOTE_BASS_GUITAR", "block.note_block.guitar"),
    ("NOTE_PIANO", "block.note_block.harp"),
    ("NOTE_PLING", "block.note_block.pling"),
    ("NOTE_SNARE_DRUM", "block.note_block.snare"),
    ("NOTE_STICKS", "block.note_block.hat"),
    ("ORB_PICKUP", "entity.experience_orb.pickup"),
    ("PORTAL_TRAVEL", "block.portal.travel"),
    ("VILLAGER_HAGGLE", "entity.villager.trade"),
    ("VILLAGER_NO", "entity.villager.no"),
    ("VILLAGER_YES", "entity.villager.yes"),
];

/// The vanilla id for a name that already is one (`entity.creeper.primed`,
/// `minecraft:entity.creeper.primed`), lower-cased and namespaced. `None` for Bukkit names.
#[must_use]
pub fn vanilla_id(name: &str) -> Option<String> {
    let n = name.trim().to_ascii_lowercase();
    if n.is_empty() || !(n.contains('.') || n.contains(':')) {
        return None;
    }
    Some(if n.contains(':') {
        n
    } else {
        format!("minecraft:{n}")
    })
}

impl SoundTable {
    /// Adds a vanilla id (`entity.creeper.primed`); its Bukkit name is derived by replacing `.`
    /// with `_` and upper-casing. Names that would collide keep the first id.
    pub fn insert_vanilla(&mut self, id: &str) {
        let bare = id
            .trim()
            .strip_prefix("minecraft:")
            .unwrap_or_else(|| id.trim());
        if bare.is_empty() {
            return;
        }
        let key = bare.replace('.', "_").to_ascii_uppercase();
        self.map
            .entry(key)
            .or_insert_with(|| format!("minecraft:{bare}"));
    }

    /// Builds a table from vanilla ids.
    pub fn from_vanilla_ids<I, S>(ids: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut t = Self::default();
        for id in ids {
            t.insert_vanilla(id.as_ref());
        }
        t
    }

    /// Resolves a Bukkit or vanilla name. Names the table does not know and that are not vanilla
    /// ids give `None`.
    #[must_use]
    pub fn resolve(&self, name: &str) -> Option<String> {
        if let Some(id) = vanilla_id(name) {
            return Some(id);
        }
        let key = name.trim().to_ascii_uppercase();
        if key.is_empty() {
            return None;
        }
        if let Some(id) = self.map.get(&key) {
            return Some(id.clone());
        }
        // The 1.12 names `BLOCK_NOTE_PLING` became `BLOCK_NOTE_BLOCK_PLING`.
        if let Some(rest) = key.strip_prefix("BLOCK_NOTE_")
            && !rest.starts_with("BLOCK_")
            && let Some(id) = self.map.get(&format!("BLOCK_NOTE_BLOCK_{rest}"))
        {
            return Some(id.clone());
        }
        LEGACY
            .iter()
            .find(|(legacy, _)| *legacy == key)
            .map(|(_, id)| format!("minecraft:{id}"))
    }

    /// Number of known names.
    #[must_use]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Whether the table is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_names_pass_through() {
        assert_eq!(
            vanilla_id("Entity.Creeper.Primed").as_deref(),
            Some("minecraft:entity.creeper.primed")
        );
        assert_eq!(vanilla_id("mod:x").as_deref(), Some("mod:x"));
        assert_eq!(vanilla_id("ENTITY_CREEPER_PRIMED"), None);
    }

    #[test]
    fn bukkit_names_use_the_table() {
        let mut t = SoundTable::default();
        t.insert_vanilla("entity.creeper.primed");
        t.insert_vanilla("minecraft:block.note_block.bell");
        assert_eq!(
            t.resolve("entity_creeper_primed").as_deref(),
            Some("minecraft:entity.creeper.primed")
        );
        assert_eq!(
            t.resolve("BLOCK_NOTE_BLOCK_BELL").as_deref(),
            Some("minecraft:block.note_block.bell")
        );
        assert_eq!(t.resolve("NOPE"), None);
        assert_eq!(t.len(), 2);
    }

    #[test]
    fn legacy_and_old_note_names() {
        let t = SoundTable::from_vanilla_ids(["block.note_block.pling", "entity.player.levelup"]);
        assert_eq!(
            t.resolve("BLOCK_NOTE_PLING").as_deref(),
            Some("minecraft:block.note_block.pling")
        );
        assert_eq!(
            t.resolve("block_note_block_pling").as_deref(),
            Some("minecraft:block.note_block.pling")
        );
        assert_eq!(
            t.resolve("LEVEL_UP").as_deref(),
            Some("minecraft:entity.player.levelup")
        );
        assert_eq!(
            t.resolve(" note_pling ").as_deref(),
            Some("minecraft:block.note_block.pling")
        );
        assert_eq!(t.resolve("BLOCK_NOTE_UNKNOWN"), None);
        assert_eq!(t.resolve(""), None);
        assert_eq!(t.resolve("   "), None);
    }

    #[test]
    fn table_edge_cases() {
        let mut t = SoundTable::default();
        assert!(t.is_empty());
        t.insert_vanilla("a.b");
        t.insert_vanilla("a_b"); // collides with the Bukkit form of a.b: the first id stays
        assert_eq!(t.len(), 1);
        assert_eq!(t.resolve("A_B").as_deref(), Some("minecraft:a.b"));
        t.insert_vanilla("");
        t.insert_vanilla("minecraft:");
        assert_eq!(t.len(), 1);
        assert_eq!(t.resolve("\u{e9}_x"), None);
        assert_eq!(vanilla_id(""), None);
        assert_eq!(vanilla_id("  "), None);
    }

    #[test]
    fn every_legacy_entry_is_well_formed() {
        let mut seen = std::collections::HashSet::new();
        for (legacy, id) in LEGACY {
            assert!(seen.insert(*legacy), "duplicate {legacy}");
            assert!(legacy.chars().all(|c| c.is_ascii_uppercase() || c == '_'));
            assert!(
                id.contains('.')
                    && id
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c == '.' || c == '_')
            );
        }
    }
}
