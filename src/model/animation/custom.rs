//! Custom animation files (`animations/*.yml`).

use serde_yaml_ng::Value;

use super::CustomAnimation;

fn int_of(v: &Value) -> Option<i64> {
    v.as_i64()
        .or_else(|| v.as_u64().map(|u| i64::try_from(u).unwrap_or(i64::MAX)))
}

fn string_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Parses an animation file the way the original reads it: `speed` and `pause` must be integers
/// (anything else means the default 1), `steps` a list whose scalar entries are used as text.
/// A speed below 1 is raised to 1 (the original would divide by zero), a negative pause is 0.
///
/// # Errors
/// Returns the YAML error text when the file is not valid YAML.
pub fn parse_custom(yaml: &str) -> Result<CustomAnimation, String> {
    let root: Value = serde_yaml_ng::from_str(yaml).map_err(|e| e.to_string())?;
    let get = |key: &str| root.get(key);
    let clamp = |v: i64, min: i64| u32::try_from(v.max(min)).unwrap_or(u32::MAX);
    let speed = get("speed").and_then(int_of).map_or(1, |v| clamp(v, 1));
    let pause = get("pause").and_then(int_of).map_or(1, |v| clamp(v, 0));
    let steps = get("steps")
        .and_then(Value::as_sequence)
        .map(|seq| seq.iter().filter_map(string_of).collect())
        .unwrap_or_default();
    Ok(CustomAnimation {
        speed,
        pause,
        steps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_file() {
        let a = parse_custom("speed: 2\npause: 20\nsteps:\n  - 'A {text}'\n  - B\n").unwrap();
        assert_eq!((a.speed, a.pause), (2, 20));
        assert_eq!(a.steps, vec!["A {text}", "B"]);
    }

    #[test]
    fn defaults_and_lenient_values() {
        let a = parse_custom("steps: [x]").unwrap();
        assert_eq!((a.speed, a.pause), (1, 1));
        // Non-integers fall back to the default.
        let a = parse_custom("speed: fast\npause: 1.5\nsteps: [x]").unwrap();
        assert_eq!((a.speed, a.pause), (1, 1));
        // Out of range values are clamped.
        let a = parse_custom("speed: 0\npause: -5\nsteps: [x]").unwrap();
        assert_eq!((a.speed, a.pause), (1, 0));
        let a = parse_custom("speed: -3\nsteps: [x]").unwrap();
        assert_eq!(a.speed, 1);
        let a = parse_custom("speed: 99999999999\nsteps: [x]").unwrap();
        assert_eq!(a.speed, u32::MAX);
    }

    #[test]
    fn steps_scalars_are_stringified_and_others_skipped() {
        let a = parse_custom("steps: [1, true, 'x', {a: b}, [1], null, 2.5]").unwrap();
        assert_eq!(a.steps, vec!["1", "true", "x", "2.5"]);
        assert!(parse_custom("steps: nope").unwrap().steps.is_empty());
        assert!(parse_custom("").unwrap().steps.is_empty());
        assert!(parse_custom("- a\n- b").unwrap().steps.is_empty());
    }

    #[test]
    fn invalid_yaml_is_an_error() {
        assert!(parse_custom("steps: [unclosed").is_err());
        assert!(parse_custom("a: b: c: [").is_err());
    }
}
