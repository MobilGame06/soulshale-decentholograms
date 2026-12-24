//! The client jar: an index of the entries below `assets/minecraft/` that may be served, and the
//! path allowlist. A path that passes [`allowed_path`] is only ever used as a key of the index,
//! never as a file name.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use zip::ZipArchive;

/// Where the served files are inside the jar.
const ROOT: &str = "assets/minecraft/";
/// The served prefixes, relative to [`ROOT`].
pub const PREFIXES: &[&str] = &[
    "textures/",
    "models/",
    "items/",
    "blockstates/",
    "font/",
    "atlases/",
    "texts/",
];
/// The one served single file.
const LANG: &str = "lang/en_us.json";
/// Largest entry that is served.
pub const MAX_ENTRY: u64 = 8 * 1024 * 1024;
/// Most names `assets/index` returns.
pub const MAX_INDEX: usize = 20_000;

/// A readable, seekable thing (a file or, in tests, memory).
pub trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}

/// Why a read failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
    /// Not served or not in the jar.
    NotFound,
    /// Over [`MAX_ENTRY`].
    TooLarge,
    /// The archive could not be read.
    Broken,
}

/// Whether a path below `assets/minecraft/` may be served: plain relative names of
/// `[A-Za-z0-9_.+-]` segments (no empty, `.` or `..` segment, no `%`, backslash, NUL or
/// absolute path) under one of the served prefixes.
#[must_use]
pub fn allowed_path(path: &str) -> bool {
    if path.is_empty() || path.len() > 240 {
        return false;
    }
    if !path
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'+' | b'/'))
    {
        return false;
    }
    if path
        .split('/')
        .any(|s| s.is_empty() || s == "." || s == "..")
    {
        return false;
    }
    path == LANG || PREFIXES.iter().any(|p| path.starts_with(p))
}

/// Whether `prefix` (for `assets/index`) is inside the served area.
#[must_use]
pub fn allowed_prefix(prefix: &str) -> bool {
    if prefix.is_empty() || prefix.len() > 240 || prefix.starts_with('/') {
        return false;
    }
    if !prefix
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b'+' | b'/'))
    {
        return false;
    }
    if prefix.split('/').any(|s| s == "." || s == "..") || prefix.contains("//") {
        return false;
    }
    PREFIXES.iter().any(|p| prefix.starts_with(p)) || (LANG.starts_with(prefix) && prefix.len() > 2)
}

/// The content type of a served file.
#[must_use]
pub fn content_type(path: &str) -> &'static str {
    let ext = path.rsplit_once('.').map_or("", |(_, e)| e);
    match ext.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "json" | "mcmeta" => "application/json",
        "txt" | "properties" => "text/plain; charset=utf-8",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => "application/octet-stream",
    }
}

/// An opened client jar.
pub struct Jar {
    archive: Mutex<ZipArchive<Box<dyn ReadSeek>>>,
    /// Relative name -> (entry index, size).
    index: HashMap<String, (usize, u64)>,
    names: Vec<String>,
}

impl std::fmt::Debug for Jar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Jar({} entries)", self.names.len())
    }
}

impl Jar {
    /// Opens a jar file and indexes it.
    ///
    /// # Errors
    /// A message when the file is not a zip or has nothing to serve.
    pub fn open(path: &Path) -> Result<Jar, String> {
        let file = File::open(path).map_err(|e| format!("the jar cannot be opened: {e}"))?;
        Jar::from_reader(Box::new(file))
    }

    /// Indexes a jar from a reader.
    ///
    /// # Errors
    /// A message when it is not a zip or has nothing to serve.
    pub fn from_reader(reader: Box<dyn ReadSeek>) -> Result<Jar, String> {
        let mut archive =
            ZipArchive::new(reader).map_err(|e| format!("the jar is not a zip file: {e}"))?;
        let mut index = HashMap::new();
        for i in 0..archive.len() {
            let Ok(entry) = archive.by_index_raw(i) else {
                continue;
            };
            if entry.is_dir() {
                continue;
            }
            let Ok(name) = entry.name() else { continue };
            let Some(rel) = name.strip_prefix(ROOT) else {
                continue;
            };
            if allowed_path(rel) {
                index.insert(rel.to_owned(), (i, entry.size()));
            }
        }
        if index.is_empty() {
            return Err("the jar has no Minecraft assets".to_owned());
        }
        let mut names: Vec<String> = index.keys().cloned().collect();
        names.sort();
        Ok(Jar {
            archive: Mutex::new(archive),
            index,
            names,
        })
    }

    /// Number of served files.
    #[must_use]
    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// Whether nothing is served (never true for an opened jar).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// The sorted names that start with `prefix`, at most [`MAX_INDEX`].
    #[must_use]
    pub fn list(&self, prefix: &str) -> Vec<&str> {
        let start = self.names.partition_point(|n| n.as_str() < prefix);
        self.names[start..]
            .iter()
            .take_while(|n| n.starts_with(prefix))
            .take(MAX_INDEX)
            .map(String::as_str)
            .collect()
    }

    /// Reads one served file.
    ///
    /// # Errors
    /// [`ReadError`].
    pub fn read(&self, path: &str) -> Result<Vec<u8>, ReadError> {
        if !allowed_path(path) {
            return Err(ReadError::NotFound);
        }
        let &(i, size) = self.index.get(path).ok_or(ReadError::NotFound)?;
        if size > MAX_ENTRY {
            return Err(ReadError::TooLarge);
        }
        let mut archive = self.archive.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = archive.by_index(i).map_err(|_| ReadError::Broken)?;
        let mut out = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
        entry
            .take(MAX_ENTRY + 1)
            .read_to_end(&mut out)
            .map_err(|_| ReadError::Broken)?;
        if out.len() as u64 > MAX_ENTRY {
            return Err(ReadError::TooLarge);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::assets::testkit::make_jar;
    use std::io::Cursor;

    fn jar(entries: &[(&str, &[u8])]) -> Jar {
        Jar::from_reader(Box::new(Cursor::new(make_jar(entries)))).unwrap()
    }

    #[test]
    fn path_allowlist() {
        for ok in [
            "textures/item/diamond_sword.png",
            "models/item/diamond_sword.json",
            "items/stick.json",
            "blockstates/stone.json",
            "font/default.json",
            "atlases/blocks.json",
            "lang/en_us.json",
            "texts/splashes.txt",
            "textures/block/a+b-c.png",
        ] {
            assert!(allowed_path(ok), "{ok}");
        }
        for bad in [
            "",
            "sounds/x.ogg",
            "lang/de_de.json",
            "lang/en_us.json/x",
            "../textures/x.png",
            "textures/../../x",
            "textures/..",
            "textures/./x.png",
            "textures//x.png",
            "/textures/x.png",
            "textures/x.png/",
            "textures\\x.png",
            "textures/x%2e%2e/y",
            "textures/%2e%2e/y",
            "textures/a\0.png",
            "textures/a b.png",
            "C:/textures/x.png",
            "textures/ä.png",
            "texturesX/x.png",
            "assets/minecraft/textures/x.png",
            "META-INF/MANIFEST.MF",
            "net/minecraft/Main.class",
            "version.json",
        ] {
            assert!(!allowed_path(bad), "{bad:?}");
        }
        assert!(!allowed_path(&format!("textures/{}", "a".repeat(300))));
    }

    #[test]
    fn prefix_allowlist() {
        for ok in [
            "textures/",
            "textures/item/",
            "models/item/dia",
            "lang/en_us.json",
            "lang/en",
        ] {
            assert!(allowed_prefix(ok), "{ok}");
        }
        for bad in [
            "",
            "/",
            "textures/../",
            "..",
            "sounds/",
            "l",
            "textures//",
            "tex",
            "textures\\",
        ] {
            assert!(!allowed_prefix(bad), "{bad:?}");
        }
    }

    #[test]
    fn content_types() {
        assert_eq!(content_type("textures/a.png"), "image/png");
        assert_eq!(content_type("textures/a.png.mcmeta"), "application/json");
        assert_eq!(content_type("models/a.json"), "application/json");
        assert_eq!(content_type("texts/a.txt"), "text/plain; charset=utf-8");
        assert_eq!(content_type("font/a.ttf"), "font/ttf");
        assert_eq!(content_type("font/a.otf"), "font/otf");
        assert_eq!(content_type("font/a.hex"), "application/octet-stream");
        assert_eq!(content_type("noext"), "application/octet-stream");
    }

    #[test]
    fn serves_only_allowed_entries() {
        let j = jar(&[
            ("assets/minecraft/textures/item/a.png", b"png-a"),
            ("assets/minecraft/models/item/a.json", b"{}"),
            ("assets/minecraft/sounds/x.ogg", b"ogg"),
            ("assets/minecraft/lang/en_us.json", b"{}"),
            ("assets/minecraft/lang/de_de.json", b"{}"),
            ("assets/other/textures/b.png", b"no"),
            ("net/minecraft/Main.class", b"class"),
            ("assets/minecraft/textures/../../../secret.png", b"s"),
            ("assets/minecraft/textures/dir/", b""),
        ]);
        assert_eq!(j.len(), 3);
        assert_eq!(j.read("textures/item/a.png").unwrap(), b"png-a");
        assert_eq!(j.read("models/item/a.json").unwrap(), b"{}");
        assert_eq!(j.read("lang/en_us.json").unwrap(), b"{}");
        for p in [
            "sounds/x.ogg",
            "lang/de_de.json",
            "textures/missing.png",
            "../secret.png",
            "textures/../../../secret.png",
            "net/minecraft/Main.class",
            "assets/other/textures/b.png",
            "textures/dir/",
        ] {
            assert_eq!(j.read(p), Err(ReadError::NotFound), "{p}");
        }
    }

    #[test]
    fn index_lists_by_prefix_sorted() {
        let j = jar(&[
            ("assets/minecraft/textures/item/b.png", b"1"),
            ("assets/minecraft/textures/item/a.png", b"1"),
            ("assets/minecraft/textures/block/c.png", b"1"),
            ("assets/minecraft/textures/items/z.png", b"1"),
        ]);
        assert_eq!(
            j.list("textures/item/"),
            ["textures/item/a.png", "textures/item/b.png"]
        );
        assert_eq!(j.list("textures/").len(), 4);
        assert!(j.list("models/").is_empty());
        assert_eq!(
            j.list("textures/item"),
            [
                "textures/item/a.png",
                "textures/item/b.png",
                "textures/items/z.png"
            ]
        );
    }

    #[test]
    fn oversize_entries_are_not_served() {
        let big = vec![0u8; (MAX_ENTRY + 1) as usize];
        let j = jar(&[
            ("assets/minecraft/textures/big.png", &big),
            ("assets/minecraft/textures/small.png", b"x"),
        ]);
        assert_eq!(j.read("textures/big.png"), Err(ReadError::TooLarge));
        assert_eq!(j.read("textures/small.png").unwrap(), b"x");
    }

    #[test]
    fn rejects_non_jars() {
        assert!(Jar::from_reader(Box::new(Cursor::new(b"not a zip".to_vec()))).is_err());
        let empty = make_jar(&[("net/minecraft/Main.class", b"x")]);
        assert!(Jar::from_reader(Box::new(Cursor::new(empty))).is_err());
        assert!(Jar::open(Path::new("definitely/not/here.jar")).is_err());
    }
}
