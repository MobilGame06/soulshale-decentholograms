//! Reading the `animations/` directory.

use std::fs;
use std::path::Path;

use super::AnimationSet;

/// `[a-zA-Z0-9_-]+\.yml`: the file names the original loads.
fn is_animation_file_name(name: &str) -> bool {
    name.strip_suffix(".yml").is_some_and(|stem| {
        !stem.is_empty()
            && stem
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    })
}

fn walk(
    root: &Path,
    dir: &Path,
    out: &mut Vec<(String, String)>,
    warnings: &mut Vec<String>,
    depth: usize,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<_> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            if depth < 16 {
                walk(root, &path, out, warnings, depth + 1);
            }
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !is_animation_file_name(file_name) {
            continue;
        }
        let Ok(rel) = path.strip_prefix(root) else {
            continue;
        };
        let rel = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        match crate::store::repo::read_text(&path) {
            Ok(content) => out.push((rel, content)),
            Err(e) => warnings.push(format!("Failed to read animation file '{rel}': {e}")),
        }
    }
}

/// Reads all `*.yml` files below `dir` (recursively, sorted by path) as `(relative path, content)`.
/// A missing directory yields no files.
#[must_use]
pub fn read_custom_files(dir: &Path) -> (Vec<(String, String)>, Vec<String>) {
    let mut files = Vec::new();
    let mut warnings = Vec::new();
    walk(dir, dir, &mut files, &mut warnings, 0);
    (files, warnings)
}

/// Loads the custom animations of `dir` into a fresh [`AnimationSet`] (the `/dh reload` step:
/// install the result in the runtime slot). Returns the warnings to log.
#[must_use]
pub fn load_custom_dir(dir: &Path) -> (AnimationSet, Vec<String>) {
    let (files, mut warnings) = read_custom_files(dir);
    let (set, more) = AnimationSet::from_files(files);
    warnings.extend(more);
    (set, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_name_filter() {
        assert!(is_animation_file_name("a.yml"));
        assert!(is_animation_file_name("animation_My-Anim_2.yml"));
        assert!(!is_animation_file_name(".yml"));
        assert!(!is_animation_file_name("a.yaml"));
        assert!(!is_animation_file_name("a b.yml"));
        assert!(!is_animation_file_name("a.yml.bak"));
        assert!(!is_animation_file_name("\u{e9}.yml"));
    }

    #[test]
    fn missing_directory_is_empty() {
        let (set, warnings) = load_custom_dir(Path::new("this/does/not/exist"));
        assert_eq!(set.custom_count(), 0);
        assert!(warnings.is_empty());
    }

    #[test]
    fn reads_nested_files_and_ignores_others() {
        let base = std::env::temp_dir().join(format!("dh-wp8-anim-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("sub")).unwrap();
        fs::write(base.join("animation_a.yml"), "steps: ['A {text}']").unwrap();
        fs::write(base.join("b.yml"), "speed: 2\nsteps: [x, y]").unwrap();
        fs::write(base.join("sub").join("c.yml"), "steps: [z]").unwrap();
        fs::write(base.join("bad.yml"), "steps: [").unwrap();
        fs::write(base.join("empty.yml"), "speed: 3").unwrap();
        fs::write(base.join("notes.txt"), "x").unwrap();
        let (set, warnings) = load_custom_dir(&base);
        let _ = fs::remove_dir_all(&base);
        assert_eq!(set.custom_names(), vec!["a", "b", "sub/c"]);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
    }
}
