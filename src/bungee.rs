//! BungeeCord plugin messages. The proxy channel is `bungeecord:main`; a message is a sequence
//! of Java `writeUTF` strings (big-endian u16 length, then the bytes in Java's modified UTF-8).

#[cfg(test)]
mod edge_e_bungee;

/// The plugin message channel.
pub const CHANNEL: &str = "bungeecord:main";

/// Largest encoded length of one `writeUTF` string.
const MAX_UTF: usize = 65_535;

/// Encodes a string as Java's `DataOutput.writeUTF` does: modified UTF-8 (U+0000 as `C0 80`,
/// characters above U+FFFF as two 3-byte surrogates), prefixed with the big-endian u16 length.
/// Strings that do not fit give `None`.
#[must_use]
pub fn write_utf(s: &str) -> Option<Vec<u8>> {
    let mut body = Vec::with_capacity(s.len());
    for unit in s.encode_utf16() {
        match unit {
            0x0001..=0x007f => body.push(unit as u8),
            0x0000 | 0x0080..=0x07ff => {
                body.push(0xc0 | (unit >> 6) as u8);
                body.push(0x80 | (unit & 0x3f) as u8);
            }
            _ => {
                body.push(0xe0 | (unit >> 12) as u8);
                body.push(0x80 | ((unit >> 6) & 0x3f) as u8);
                body.push(0x80 | (unit & 0x3f) as u8);
            }
        }
        if body.len() > MAX_UTF {
            return None;
        }
    }
    let len = u16::try_from(body.len()).ok()?;
    let mut out = Vec::with_capacity(2 + body.len());
    out.extend_from_slice(&len.to_be_bytes());
    out.extend_from_slice(&body);
    Some(out)
}

/// The payload of `Connect <server>`; `None` for an empty or oversized server name.
#[must_use]
pub fn connect_payload(server: &str) -> Option<Vec<u8>> {
    let server = server.trim();
    if server.is_empty() {
        return None;
    }
    let mut out = write_utf("Connect")?;
    out.extend_from_slice(&write_utf(server)?);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reader for `writeUTF` strings (`readUTF`), to prove the writer round trips.
    fn read_utf(bytes: &[u8]) -> Option<(String, &[u8])> {
        let len = usize::from(u16::from_be_bytes([*bytes.first()?, *bytes.get(1)?]));
        let body = bytes.get(2..2 + len)?;
        let mut units: Vec<u16> = Vec::new();
        let mut i = 0;
        while i < body.len() {
            let b = u16::from(body[i]);
            match b >> 4 {
                0..=7 => {
                    units.push(b);
                    i += 1;
                }
                12 | 13 => {
                    units.push(((b & 0x1f) << 6) | (u16::from(*body.get(i + 1)?) & 0x3f));
                    i += 2;
                }
                14 => {
                    units.push(
                        ((b & 0x0f) << 12)
                            | ((u16::from(*body.get(i + 1)?) & 0x3f) << 6)
                            | (u16::from(*body.get(i + 2)?) & 0x3f),
                    );
                    i += 3;
                }
                _ => return None,
            }
        }
        Some((String::from_utf16(&units).ok()?, &bytes[2 + len..]))
    }

    #[test]
    fn connect_message_layout() {
        let p = connect_payload("lobby").unwrap();
        assert_eq!(&p[..2], &[0, 7]);
        assert_eq!(&p[2..9], b"Connect");
        assert_eq!(&p[9..11], &[0, 5]);
        assert_eq!(&p[11..], b"lobby");
        assert_eq!(p.len(), 16);
    }

    #[test]
    fn connect_is_byte_exact() {
        assert_eq!(
            connect_payload("a").unwrap(),
            [0, 7, b'C', b'o', b'n', b'n', b'e', b'c', b't', 0, 1, b'a']
        );
    }

    #[test]
    fn refuses_bad_names() {
        assert!(connect_payload("  ").is_none());
        assert!(connect_payload("").is_none());
        assert!(connect_payload(&"x".repeat(70_000)).is_none());
        assert_eq!(connect_payload(" a ").unwrap().last(), Some(&b'a'));
    }

    #[test]
    fn length_boundary() {
        assert!(write_utf(&"x".repeat(MAX_UTF)).is_some());
        assert!(write_utf(&"x".repeat(MAX_UTF + 1)).is_none());
        // Two-byte characters double the encoded size.
        assert!(write_utf(&"\u{e9}".repeat(32_768)).is_none());
        assert!(write_utf(&"\u{e9}".repeat(32_767)).is_some());
    }

    #[test]
    fn modified_utf8_forms() {
        assert_eq!(write_utf("").unwrap(), [0, 0]);
        assert_eq!(write_utf("\0").unwrap(), [0, 2, 0xc0, 0x80]);
        assert_eq!(write_utf("\u{e9}").unwrap(), [0, 2, 0xc3, 0xa9]);
        assert_eq!(write_utf("\u{20ac}").unwrap(), [0, 3, 0xe2, 0x82, 0xac]);
        // U+1F600 is the surrogate pair D83D DE00, each as 3 bytes.
        assert_eq!(
            write_utf("\u{1f600}").unwrap(),
            [0, 6, 0xed, 0xa0, 0xbd, 0xed, 0xb8, 0x80]
        );
    }

    #[test]
    fn round_trips() {
        for s in [
            "lobby",
            "",
            "sk\u{fc}ll",
            "\u{4e2d}\u{6587}",
            "a\0b",
            "\u{1f600}x",
        ] {
            let enc = write_utf(s).unwrap();
            let (back, rest) = read_utf(&enc).unwrap();
            assert_eq!(back, s);
            assert!(rest.is_empty());
        }
        let p = connect_payload("m\u{fc}nchen").unwrap();
        let (first, rest) = read_utf(&p).unwrap();
        let (second, rest) = read_utf(rest).unwrap();
        assert_eq!(
            (first.as_str(), second.as_str()),
            ("Connect", "m\u{fc}nchen")
        );
        assert!(rest.is_empty());
    }
}
