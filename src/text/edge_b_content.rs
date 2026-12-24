//! Edge-case tests of item and entity content: SNBT, NBT, head values, names, resolver.

use std::time::{Duration, Instant};

use super::content::head::{HeadTable, HeadValue, classify, parse_uuid, profile_snbt, uuid_ints};
use super::content::names;
use super::content::nbt::translate;
use super::content::resolver::{ContentResolver, hand_content};
use super::content::snbt::{self, MAX_DEPTH, Snbt, quote};
use super::content::{
    Content, ItemResolver, ItemSpec, is_blacklisted_entity, parse_content, parse_entity, parse_item,
};

fn within<R>(name: &str, f: impl FnOnce() -> R) -> R {
    let start = Instant::now();
    let r = f();
    let took = start.elapsed();
    assert!(took < Duration::from_secs(10), "{name} took {took:?}");
    r
}

// ---- SNBT ----

#[test]
fn snbt_never_hangs_or_panics_on_junk() {
    let pieces = [
        "{",
        "}",
        "[",
        "]",
        ":",
        ",",
        "\"",
        "'",
        "\\",
        "a",
        "1",
        "-",
        "[I;",
        "[B;",
        "[L;",
        ";",
        " ",
        "\n",
        "\u{1f600}",
        "true",
        "1b",
        "\\\"",
        "::",
        ",,",
        "{a:",
        "[:",
        "[}",
    ];
    within("snbt junk", || {
        for a in pieces {
            for b in pieces {
                let _ = snbt::parse(&format!("{a}{b}"));
                for c in pieces {
                    let _ = snbt::parse(&format!("{a}{b}{c}"));
                    let _ = snbt::parse(&format!("{{{a}{b}{c}"));
                    let _ = snbt::parse(&format!("[{a}{b}{c}"));
                }
            }
        }
    });
}

#[test]
fn snbt_list_with_stray_colon_or_brace_is_an_error_not_a_loop() {
    for s in ["[:]", "[}]", "[1,:]", "{a:[:]}", "[,:", "[a}"] {
        assert!(snbt::parse(s).is_err(), "{s}");
    }
}

#[test]
fn snbt_deep_nesting_is_limited() {
    for open in ["{a:", "[", "{a:["] {
        let close = match open {
            "{a:" => "}",
            "[" => "]",
            _ => "]}",
        };
        let deep = open.repeat(100_000) + &close.repeat(100_000);
        assert!(snbt::parse(&deep).is_err());
    }
    let ok = "[".repeat(MAX_DEPTH) + &"]".repeat(MAX_DEPTH);
    assert!(snbt::parse(&ok).is_ok());
    let too = "[".repeat(MAX_DEPTH + 2) + &"]".repeat(MAX_DEPTH + 2);
    assert!(snbt::parse(&too).is_err());
}

#[test]
fn snbt_strings_and_escapes() {
    let v = snbt::parse(r#"{a:"x\"y\\z\n\q",b:'it\'s'}"#).unwrap();
    assert_eq!(v.get("a").unwrap().as_str(), Some("x\"y\\z\nq"));
    assert_eq!(v.get("b").unwrap().as_str(), Some("it's"));
    assert!(snbt::parse(r#"{a:"unterminated}"#).is_err());
    assert!(snbt::parse(r#"{a:"x\"#).is_err());
    assert!(snbt::parse("{a:'\\").is_err());
    // Round trip of hostile strings.
    for s in [
        "",
        "\"",
        "\\",
        "\\\"",
        "a\nb\tc\rd",
        "\u{1f600}",
        "{}[],:",
        "\0",
    ] {
        let text = quote(s);
        let back = snbt::parse(&text).unwrap();
        assert_eq!(back.as_str(), Some(s), "{s:?}");
    }
}

#[test]
fn snbt_trailing_garbage_and_odd_tokens() {
    assert!(snbt::parse("{a:1} x").is_err());
    assert!(snbt::parse("{a:1}}").is_err());
    assert!(snbt::parse("").is_err());
    assert!(snbt::parse("   ").is_err());
    assert_eq!(snbt::parse("{}").unwrap(), Snbt::Compound(vec![]));
    assert_eq!(snbt::parse("{,,,}").unwrap(), Snbt::Compound(vec![]));
    assert_eq!(snbt::parse("[,]").unwrap(), Snbt::List(vec![]));
    assert!(snbt::parse("{a}").is_err());
    assert!(snbt::parse("{:1}").is_err());
    assert!(snbt::parse("{a:1 b:2}").is_err()); // the bare value "1 b" runs to the next colon
    assert_eq!(snbt::parse("[I;]").unwrap(), Snbt::Array('I', vec![]));
    assert!(snbt::parse("[I;1,2").is_err());
    assert!(snbt::parse("[I;:]").is_err());
}

#[test]
fn snbt_number_edges() {
    let v = snbt::parse("{a:99999999999999999999999,b:-0,c:1e5,d:.5,e:5.,f:+7,g:1.2.3,h:-,i:0x10}")
        .unwrap();
    assert_eq!(v.get("a").unwrap().as_i64(), Some(i64::MAX));
    assert_eq!(v.get("b").unwrap().as_i64(), Some(0));
    assert!(v.get("c").unwrap().as_str().is_some());
    assert_eq!(v.get("d").unwrap().as_f64(), Some(0.5));
    assert_eq!(v.get("e").unwrap().as_f64(), Some(5.0));
    assert_eq!(v.get("f").unwrap().as_i64(), Some(7));
    assert!(v.get("g").unwrap().as_str().is_some());
    assert!(v.get("h").unwrap().as_str().is_some());
    assert!(v.get("i").unwrap().as_i64().is_none());
    // Huge floats are never infinite.
    let v = snbt::parse(&format!("{{a:{}}}", "9".repeat(400))).unwrap();
    assert!(v.get("a").unwrap().as_f64().is_none_or(f64::is_finite));
    assert!(v.get("a").unwrap().as_i64().is_none_or(|n| n == i64::MAX));
    // Flags.
    for (s, want) in [
        ("1", Some(true)),
        ("0", Some(false)),
        ("true", Some(true)),
        ("0.0", Some(false)),
        ("\"yes\"", None),
    ] {
        let v = snbt::parse(&format!("{{a:{s}}}")).unwrap();
        assert_eq!(v.get("a").unwrap().as_flag(), want, "{s}");
    }
}

#[test]
fn snbt_write_round_trip_for_odd_keys() {
    let v = Snbt::Compound(vec![
        (String::new(), Snbt::Num("1".into())),
        ("a b".into(), Snbt::Str("x".into())),
        ("k\"q".into(), Snbt::Bool(true)),
        ("\u{e9}".into(), Snbt::List(vec![Snbt::Num("2b".into())])),
    ]);
    let text = v.to_snbt();
    assert_eq!(snbt::parse(&text).unwrap(), v);
}

#[test]
fn snbt_huge_input() {
    let big = format!("{{a:[{}]}}", "1,".repeat(500_000));
    let v = within("huge list", || snbt::parse(&big)).unwrap();
    assert_eq!(v.get("a").unwrap().items().unwrap().len(), 500_000);
    let long = format!("{{a:\"{}\"}}", "x".repeat(2_000_000));
    assert!(snbt::parse(&long).is_ok());
}

// ---- NBT ----

#[test]
fn nbt_translate_hostile() {
    for s in [
        "",
        "{",
        "}",
        "[]",
        "\"x\"",
        "5",
        "{display:5}",
        "{display:{color:\"x\"}}",
        "{Enchantments:5}",
        "{Enchantments:[5]}",
        "{Enchantments:[{id:1,lvl:\"x\"}]}",
        "{Damage:-1}",
        "{Damage:9999999999999}",
        "{SkullOwner:{}}",
        "{SkullOwner:5}",
        "{components:5}",
        "{components:{\"\":1}}",
        "{CustomModelData:\"x\"}",
        "{CustomPotionColor:-5}",
        "{Unbreakable:\"maybe\"}",
        "{a:1,a:2}",
    ] {
        let _ = translate(s);
    }
    let t = translate("{Damage:9999999999999}").unwrap();
    assert_eq!(t.components[0].1, i32::MAX.to_string());
    let t = translate("{display:{color:-5}}").unwrap();
    assert_eq!(t.components[0].1, "0");
    let t = translate("{display:{color:99999999999}}").unwrap();
    assert_eq!(t.components[0].1, 0x00FF_FFFF.to_string());
}

#[test]
fn nbt_custom_model_data_never_writes_non_finite_floats() {
    for v in [
        "1e39",
        "99999999999999999999999999999999999999999",
        "340282350000000000000000000000000000000",
        "-5",
    ] {
        let t = translate(&format!("{{CustomModelData:{v}}}")).unwrap();
        for (_, value) in &t.components {
            assert!(
                !value.contains("inf") && !value.contains("NaN"),
                "{v}: {value}"
            );
        }
    }
    let t = translate("{CustomModelData:5}").unwrap();
    assert!(t.components[0].1.contains("5.0f"));
}

#[test]
fn nbt_enchantment_levels_are_clamped() {
    let t = translate("{Enchantments:[{id:\"sharpness\",lvl:99999999}]}").unwrap();
    assert!(t.components[0].1.contains("255"));
    let t = translate("{Enchantments:[{id:\"sharpness\",lvl:-4}]}").unwrap();
    assert!(t.components[0].1.contains(":1"));
    let t = translate("{Enchantments:[{id:\"x\"}]}").unwrap();
    assert!(t.components.is_empty() && !t.warnings.is_empty());
}

// ---- head values ----

#[test]
fn head_classification_table() {
    let long_b64 = "A".repeat(3000);
    let cases: Vec<(String, &str)> = vec![
        (String::new(), "empty"),
        ("   ".into(), "empty"),
        ("Notch".into(), "name"),
        ("a b".into(), "invalid"),
        ("\u{e9}\u{e9}\u{e9}".into(), "name"),
        ("x".repeat(16), "name"),
        ("x".repeat(17), "textures"),
        ("HEADDATABASE_".into(), "invalid"),
        ("headdatabase_123".into(), "headdb"),
        ("HEADDATABASE_\u{1f600}".into(), "headdb"),
        (
            "\u{1f600}\u{1f600}\u{1f600}\u{1f600}\u{1f600}\u{1f600}\u{1f600}".into(),
            "name",
        ),
        (long_b64.clone(), "textures"),
        (format!("{long_b64}\u{e9}"), "invalid"),
        ("ab cd ef gh ij kl mn op qr".into(), "invalid"),
        (
            "http://textures.minecraft.net/texture/abc123".into(),
            "textures",
        ),
        ("https://textures.minecraft.net/texture/".into(), "invalid"),
        ("https://evil.example/texture/abc".into(), "invalid"),
        ("123e4567-e89b-12d3-a456-426614174000".into(), "uuid"),
        ("123E4567-E89B-12D3-A456-426614174000".into(), "uuid"),
        ("123e4567-e89b-12d3-a456-42661417400".into(), "textures"),
        ("123e4567e89b12d3a456426614174000".into(), "textures"),
        ("123e4567-e89b-12d3-a456-42661417400g".into(), "textures"),
    ];
    for (input, kind) in cases {
        let got = classify(&input);
        let name = match got {
            HeadValue::Empty => "empty",
            HeadValue::Name(_) => "name",
            HeadValue::Uuid(_) => "uuid",
            HeadValue::Textures(_) => "textures",
            HeadValue::HeadDb(_) => "headdb",
            HeadValue::Invalid(_) => "invalid",
        };
        assert_eq!(name, kind, "{:?}", &input[..input.len().min(40)]);
    }
}

#[test]
fn head_profile_snbt_is_always_parseable() {
    for v in ["Notch", "a\"b", "q\\", "{}[]", "\u{1f600}"] {
        let p = profile_snbt(&HeadValue::Name(v.into())).unwrap();
        let parsed = snbt::parse(&p).unwrap();
        assert_eq!(parsed.get("name").unwrap().as_str(), Some(v));
    }
    let p = profile_snbt(&classify("123e4567-e89b-12d3-a456-426614174000")).unwrap();
    assert!(snbt::parse(&p).is_ok());
    assert_eq!(
        uuid_ints("ffffffff-ffff-ffff-ffff-ffffffffffff"),
        Some([-1, -1, -1, -1])
    );
    assert_eq!(
        uuid_ints("00000000-0000-0000-0000-000000000000"),
        Some([0; 4])
    );
    assert!(parse_uuid("\u{e9}3e4567-e89b-12d3-a456-426614174000").is_none());
    let big = "A".repeat(1_000_000);
    let p = profile_snbt(&classify(&big)).unwrap();
    assert!(snbt::parse(&p).is_ok());
}

#[test]
fn heads_yml_junk() {
    for text in [
        "",
        "# only a comment",
        "- a\n- b",
        "5",
        "\"str\"",
        "{{{",
        "a: [",
        "~",
        "null",
        "heads:",
        "heads: 5",
        "heads:\n  - x",
        "1: 2\n3: [x]",
        "? [a]\n: b",
        "true: x",
        "a: &x b\nc: *x",
        "\u{feff}a: b",
        "a: b\na: c",
        "1.5: AAAAAAAAAAAAAAAAAAAA",
    ] {
        let (t, _w) = HeadTable::from_yaml(text);
        let _ = t.len();
    }
    let (t, w) = HeadTable::from_yaml(
        "1: AAAAAAAAAAAAAAAAAAAAAA\nAbC: https://textures.minecraft.net/texture/ff\nbad: x y\n",
    );
    assert_eq!(t.len(), 2);
    assert_eq!(w.len(), 1);
    assert!(t.get(" 1 ").is_some());
    assert!(t.get("abc").is_some() && t.get("ABC").is_some());
    let (t, _) = HeadTable::from_yaml("heads:\n  7: AAAAAAAAAAAAAAAAAAAAAA\n");
    assert!(t.get("7").is_some());
    let (t, _) = HeadTable::from_yaml(&format!("1: {}\n", "A".repeat(2_000_000)));
    assert_eq!(t.len(), 1);
}

#[test]
fn heads_yml_alias_expansion_is_bounded() {
    // A "billion laughs" style document must not hang or exhaust memory.
    let mut doc = String::from("a: &a [x,x,x,x,x,x,x,x,x]\n");
    for (i, prev) in ["a", "b", "c", "d", "e", "f", "g", "h"].iter().enumerate() {
        let name = ["b", "c", "d", "e", "f", "g", "h", "i"][i];
        doc.push_str(&format!("{name}: &{name} [*{prev},*{prev},*{prev},*{prev},*{prev},*{prev},*{prev},*{prev},*{prev}]\n"));
    }
    within("yaml bomb", || HeadTable::from_yaml(&doc));
}

// ---- names and item/entity content ----

#[test]
fn item_names_edge_cases() {
    for n in [
        "",
        " ",
        "\u{1f600}",
        "minecraft:",
        "minecraft:minecraft:stone",
        ":",
        "::",
        "a:b:c",
        "-_ ",
        "STONE\0",
    ] {
        let _ = names::item_id(n, None);
        let _ = names::entity_id(n);
    }
    assert!(names::item_id("minecraft:STONE", None).is_some());
    assert!(names::item_id("  stone  ", None).is_some());
    assert!(names::item_id("S_T-O N E", None).is_some());
    assert!(names::item_id("mymod:thing/x", None).is_some());
    assert!(names::item_id("MyMod:Thing", None).is_some());
    assert!(names::item_id("bad ns:thing", None).is_none());
    assert!(names::item_id("minecraft:nope_item", None).is_none());
    // Legacy data values far out of range clamp or fall back; never panic.
    for d in ["0", "15", "16", "99999999999999999999999", "-1", "x", ""] {
        assert!(
            names::item_id("WOOL", Some(d)).unwrap().ends_with("_wool"),
            "{d}"
        );
    }
    // Turkish dotted capital I and other lowercase expansions.
    let _ = names::item_id("\u{130}RON_SWORD", None);
}

#[test]
fn entity_edge_cases() {
    for bad in [
        "",
        "   ",
        "\u{1f600}",
        "minecraft:",
        "nope",
        "PLAYER",
        "player",
        "minecraft:player",
        "ITEM_FRAME",
        "oak_boat",
        "OAK_CHEST_BOAT",
        "bamboo_raft",
        "PRIMED_TNT",
        "tnt",
        "minecart",
        "minecraft:Marker",
    ] {
        assert!(
            parse_entity(bad).is_err(),
            "{bad:?} should be refused or unknown"
        );
    }
    for good in [
        "PIG",
        "pig",
        "minecraft:pig",
        "Pig ",
        "ZOMBIE_VILLAGER",
        "PIGZOMBIE",
        "mushroom-cow",
    ] {
        let e = parse_entity(good).unwrap();
        assert!(
            e.width > 0.0 && e.height > 0.0 && e.id.starts_with("minecraft:"),
            "{good}"
        );
    }
    assert!(is_blacklisted_entity("OAK_BOAT"));
    assert!(!is_blacklisted_entity(""));
    assert!(!is_blacklisted_entity("pig"));
    assert_eq!(
        names::entity_size("minecraft:no_such_entity"),
        names::FALLBACK_SIZE
    );
}

#[test]
fn parse_item_hostile_inputs() {
    for s in [
        "",
        "(",
        ")",
        "{",
        "}",
        "((((",
        "))))",
        "{{{{",
        "}}}}",
        "(}{)",
        "STONE (",
        "STONE {",
        "STONE {a:\"}",
        "STONE (a {b) c}",
        ":::",
        "STONE:",
        ":5",
        "STONE:5:6",
        "(())",
        "{}{}",
        "\u{1f600} (\u{1f600}) {\u{1f600}}",
        "STONE ( ) { }",
        "!ENCHANTED",
        "!enchanted !ENCHANTED",
        "{'",
        "{\"\\",
        "{a:'x\\'}",
    ] {
        let _ = parse_item(s);
    }
    let s = parse_item("PLAYER_HEAD (a {b) c}");
    assert_eq!(s.material, "PLAYER_HEAD");
    assert_eq!(s.head_value.as_deref(), Some("a {b"));
    let s = parse_item("STONE (");
    assert_eq!(s.material, "STONE");
    let s = parse_item("STONE {a:1");
    assert_eq!(s.nbt.as_deref(), Some("{a:1"));
    let s = parse_item("STONE:0 !enchanted");
    assert!(s.enchanted && s.data.as_deref() == Some("0"));
    let s = parse_item("(x) STONE");
    assert_eq!(
        (s.material.as_str(), s.head_value.as_deref()),
        ("STONE", Some("x"))
    );
    // Nested braces and quotes inside the NBT.
    let s = parse_item("STONE {a:{b:\"}\"}} tail");
    assert_eq!(s.nbt.as_deref(), Some("{a:{b:\"}\"}}"));
    // Big input in bounded time.
    within("parse_item big", || {
        let _ = parse_item(&format!("STONE {}", "(".repeat(200_000)));
        let _ = parse_item(&format!("STONE {}", "{".repeat(200_000)));
        let _ = parse_item(&format!("STONE ({}x", "(".repeat(100_000)));
    });
}

#[test]
fn parse_content_prefix_edges() {
    assert!(matches!(parse_content("#ICON:"), Content::Icon(_)));
    assert!(matches!(parse_content("   #ICON: STONE"), Content::Icon(_)));
    assert!(matches!(parse_content("#ENTITY:"), Content::Entity(e) if e.is_empty()));
    assert!(matches!(
        parse_content("#icon: stone"),
        Content::Text(_) | Content::Icon(_)
    ));
    assert!(matches!(parse_content(""), Content::Text(_)));
    assert!(matches!(parse_content("#\u{1f600}"), Content::Text(_)));
    assert!(matches!(
        parse_content("#SMALLHEAD:\u{1f600}"),
        Content::SmallHead(_)
    ));
}

// ---- resolver ----

#[test]
fn resolver_survives_hostile_specs() {
    let r = ContentResolver::new();
    let specs = [
        ItemSpec::default(),
        ItemSpec {
            material: "PLAYER_HEAD".into(),
            head_value: Some("{player}".into()),
            ..ItemSpec::default()
        },
        ItemSpec {
            material: "PLAYER_HEAD".into(),
            head_value: Some("%x%".into()),
            ..ItemSpec::default()
        },
        ItemSpec {
            material: "PLAYER_HEAD".into(),
            head_value: Some("HEADDATABASE_1".into()),
            ..ItemSpec::default()
        },
        ItemSpec {
            material: "STONE".into(),
            nbt: Some("{{{".into()),
            ..ItemSpec::default()
        },
        ItemSpec {
            material: "STONE".into(),
            data: Some("zz".into()),
            enchanted: true,
            ..ItemSpec::default()
        },
        ItemSpec {
            material: "PLAYER_HEAD".into(),
            nbt: Some("{SkullOwner:{Properties:{textures:[{Value:\"x\"}]}}}".into()),
            ..ItemSpec::default()
        },
    ];
    for s in &specs {
        for viewer in [None, Some(""), Some("{player}"), Some("a\"b")] {
            let item = r.resolve(s, viewer).unwrap();
            assert!(item.id.contains(':'));
            for (name, value) in &item.components {
                assert!(name.starts_with("minecraft:") || name.contains(':'));
                assert!(!value.is_empty(), "{name}");
            }
        }
    }
    // Viewer name that looks like a token is substituted once.
    let item = r.resolve(&specs[1], Some("{player}")).unwrap();
    let profile = &item
        .components
        .iter()
        .find(|(n, _)| n == "minecraft:profile")
        .unwrap()
        .1;
    assert!(snbt::parse(profile).is_ok(), "{profile}");
}

#[test]
fn resolver_warning_dedup_is_bounded() {
    use std::sync::{Arc, Mutex};
    let seen = Arc::new(Mutex::new(0usize));
    let s2 = Arc::clone(&seen);
    let r = ContentResolver::new().with_warn(Arc::new(move |_| *s2.lock().unwrap() += 1));
    for i in 0..3000 {
        let spec = ItemSpec {
            material: format!("NOPE{i}"),
            ..ItemSpec::default()
        };
        let _ = r.resolve(&spec, None);
    }
    assert_eq!(*seen.lock().unwrap(), 3000);
    let spec = ItemSpec {
        material: "NOPE".into(),
        ..ItemSpec::default()
    };
    let before = *seen.lock().unwrap();
    for _ in 0..10 {
        let _ = r.resolve(&spec, None);
    }
    assert_eq!(*seen.lock().unwrap(), before + 1);
}

#[test]
fn hand_content_hostile_stacks() {
    for s in [
        "",
        "{",
        "5",
        "{}",
        "{id:5}",
        "{id:\"\"}",
        "{id:\"minecraft:air\"}",
        "{id:\"minecraft:\"}",
        "{id:\"minecraft:stone\",components:5}",
        "{id:\"minecraft:player_head\",components:{profile:5}}",
        "{id:\"minecraft:player_head\",components:{profile:{properties:[5]}}}",
    ] {
        let out = hand_content(s);
        assert!(out.starts_with("#ICON: "), "{s}: {out}");
        // What it writes parses back as an item content.
        let back = parse_content(&out);
        assert!(matches!(back, Content::Icon(_)), "{out}");
    }
    assert_eq!(hand_content("{id:\"minecraft:air\"}"), "#ICON: STONE");
    let out = hand_content(
        "{id:\"minecraft:diamond_sword\",components:{\"minecraft:enchantments\":{sharpness:3},\"minecraft:lore\":[\"x\"]}}",
    );
    assert!(
        out.starts_with("#ICON: DIAMOND_SWORD {components:{"),
        "{out}"
    );
    assert!(!out.contains("lore"));
}
