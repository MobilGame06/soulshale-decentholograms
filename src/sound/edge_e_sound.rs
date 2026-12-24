//! Edge cases of sound name resolution (audit area E).

use crate::sound::{SoundTable, vanilla_id};

#[test]
fn odd_names_do_not_panic_and_resolve_to_nothing() {
    let t = SoundTable::from_vanilla_ids(["entity.creeper.primed"]);
    for n in [
        "",
        " ",
        "\0",
        ":",
        "::",
        ".",
        "..",
        "minecraft:",
        "\u{1f600}",
        "A:B:C",
        "BLOCK_NOTE_",
        "BLOCK_NOTE_BLOCK_",
        "ENTITY CREEPER PRIMED",
        "\u{131}",
        &"X".repeat(100_000),
    ] {
        let _ = t.resolve(n);
        let _ = vanilla_id(n);
    }
    assert_eq!(t.resolve(""), None);
    assert_eq!(t.resolve("   "), None);
    assert_eq!(t.resolve("NOT_A_SOUND"), None);
}

#[test]
fn vanilla_ids_are_lowercased_and_namespaced() {
    assert_eq!(
        vanilla_id("Entity.Creeper.Primed").as_deref(),
        Some("minecraft:entity.creeper.primed")
    );
    assert_eq!(
        vanilla_id("MyMod:Some.Sound").as_deref(),
        Some("mymod:some.sound")
    );
    assert_eq!(vanilla_id("ENTITY_CREEPER_PRIMED"), None);
}

#[test]
fn table_ignores_empty_ids_and_keeps_the_first_collision() {
    let mut t = SoundTable::default();
    t.insert_vanilla("");
    t.insert_vanilla("   ");
    t.insert_vanilla("minecraft:");
    assert!(t.is_empty());
    t.insert_vanilla("a.b_c");
    t.insert_vanilla("a_b.c");
    assert_eq!(t.len(), 1);
    assert_eq!(t.resolve("A_B_C").as_deref(), Some("minecraft:a.b_c"));
}

#[test]
fn legacy_names_work_without_a_table_and_note_prefix_does_not_loop() {
    let t = SoundTable::default();
    assert_eq!(
        t.resolve("LEVEL_UP").as_deref(),
        Some("minecraft:entity.player.levelup")
    );
    assert_eq!(
        t.resolve("level_up").as_deref(),
        Some("minecraft:entity.player.levelup")
    );
    assert_eq!(t.resolve("BLOCK_NOTE_BLOCK_X"), None);
    assert_eq!(t.resolve("BLOCK_NOTE_"), None);
}
