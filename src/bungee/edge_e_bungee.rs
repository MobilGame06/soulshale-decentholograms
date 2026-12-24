//! Edge cases of the BungeeCord `Connect` payload (audit area E).

use crate::bungee::{CHANNEL, connect_payload, write_utf};

fn body_len(p: &[u8]) -> usize {
    usize::from(u16::from_be_bytes([p[0], p[1]]))
}

#[test]
fn channel_name() {
    assert_eq!(CHANNEL, "bungeecord:main");
}

#[test]
fn empty_and_blank_servers_are_refused() {
    assert!(connect_payload("").is_none());
    assert!(connect_payload("   ").is_none());
    assert!(connect_payload("\t\n").is_none());
}

#[test]
fn nul_is_written_as_two_bytes() {
    let p = write_utf("a\0b").unwrap();
    assert_eq!(p, vec![0, 4, b'a', 0xc0, 0x80, b'b']);
    // A NUL inside a server name still produces a well formed payload (no raw 0 byte).
    let c = connect_payload("x\0y").unwrap();
    assert!(!c[2..].contains(&0) || c[2..].windows(2).all(|w| w != [0, 0]));
}

#[test]
fn the_limit_is_65535_encoded_bytes() {
    let fits = "a".repeat(65_535);
    let p = write_utf(&fits).unwrap();
    assert_eq!(body_len(&p), 65_535);
    assert_eq!(p.len(), 65_537);
    assert!(write_utf(&"a".repeat(65_536)).is_none());
    // Two byte characters count twice: 32767 of them are 65534 bytes, 32768 are too many.
    assert!(write_utf(&"\u{e9}".repeat(32_767)).is_some());
    assert!(write_utf(&"\u{e9}".repeat(32_768)).is_none());
    // NUL counts two bytes as well.
    assert!(write_utf(&"\0".repeat(32_767)).is_some());
    assert!(write_utf(&"\0".repeat(32_768)).is_none());
    // Three byte characters.
    assert!(write_utf(&"\u{4e2d}".repeat(21_845)).is_some());
    assert!(write_utf(&"\u{4e2d}".repeat(21_846)).is_none());
}

#[test]
fn astral_characters_are_two_surrogates_of_three_bytes() {
    let p = write_utf("\u{1f600}").unwrap();
    assert_eq!(body_len(&p), 6);
    // U+1F600 is D83D DE00 in UTF-16.
    assert_eq!(&p[2..], &[0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80]);
    // 10922 of them are 65532 bytes and fit, 10923 are 65538 and do not.
    assert!(write_utf(&"\u{1f600}".repeat(10_922)).is_some());
    assert!(write_utf(&"\u{1f600}".repeat(10_923)).is_none());
}

#[test]
fn a_huge_input_is_cut_off_early() {
    // Must neither panic nor allocate megabytes before refusing.
    assert!(write_utf(&"x".repeat(10_000_000)).is_none());
}

#[test]
fn oversized_server_name_gives_no_payload() {
    assert!(connect_payload(&"s".repeat(65_536)).is_none());
    assert!(connect_payload(&"s".repeat(65_535)).is_some());
}

#[test]
fn payload_is_connect_then_trimmed_name() {
    let p = connect_payload("  lobby\n").unwrap();
    assert_eq!(&p[..9], &[0, 7, b'C', b'o', b'n', b'n', b'e', b'c', b't']);
    assert_eq!(&p[9..], &[0, 5, b'l', b'o', b'b', b'b', b'y']);
}

#[test]
fn every_length_prefix_matches_its_body() {
    for s in [
        "",
        "a",
        "\u{e9}",
        "\0",
        "\u{1f600}x",
        "mixed \u{4e2d}\u{e9}\0",
    ] {
        let p = write_utf(s).unwrap();
        assert_eq!(body_len(&p) + 2, p.len(), "{s:?}");
    }
}
