//! Player skins for `#HEAD:` lines. The only thing fetched from user input is a name, a UUID, a
//! texture hash or a Base64 texture value, and the only URL that is ever requested for a texture
//! is `https://textures.minecraft.net/texture/<hex>` (built or validated here, size capped, PNG
//! checked, no redirects). Results are cached on disk by texture hash.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde_json::Value;

use super::Clock;
use super::fetch::{FetchError, Fetcher};
use super::hosts::{API_HOSTS, SESSION_HOSTS, TEXTURE_HOSTS, allowed_url};

/// Largest skin file.
pub const MAX_SKIN: u64 = 64 * 1024;
/// How long a cached skin and a name lookup stay valid.
pub const TTL_SECS: u64 = 24 * 60 * 60;
/// Network lookups per minute.
pub const LOOKUPS_PER_MIN: usize = 10;
/// Lookups running at once.
const MAX_INFLIGHT: usize = 3;
/// Largest JSON answer of a profile lookup.
const MAX_JSON: u64 = 64 * 1024;
/// Largest Base64 value in the URL.
const MAX_VALUE: usize = 4096;
/// Names remembered in memory.
const MAX_NAMES: usize = 512;

/// What the route asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A player name.
    Name(String),
    /// A UUID, 32 lower case hex digits.
    Uuid(String),
    /// A texture hash (64 hex digits, lower case).
    Hash(String),
    /// A Base64 texture value (URL-safe alphabet, no padding).
    Value(String),
}

/// Why a skin could not be given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkinError {
    /// The input is none of the accepted forms, or a value that points elsewhere.
    Bad(&'static str),
    /// No such player or no skin.
    NotFound,
    /// Too many lookups; retry after this many seconds.
    RateLimited(u64),
    /// Too many lookups running now.
    Busy,
    /// Mojang did not give a usable answer.
    Upstream,
}

fn is_hex(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Tells what an input is.
#[must_use]
pub fn classify(input: &str) -> Option<Target> {
    if (1..=16).contains(&input.len())
        && input
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Some(Target::Name(input.to_owned()));
    }
    if input.len() == 32 && is_hex(input) {
        return Some(Target::Uuid(input.to_ascii_lowercase()));
    }
    if input.len() == 36 {
        let parts: Vec<&str> = input.split('-').collect();
        if parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12]) && parts.iter().all(|p| is_hex(p)) {
            return Some(Target::Uuid(input.replace('-', "").to_ascii_lowercase()));
        }
    }
    if input.len() == 64 && is_hex(input) {
        return Some(Target::Hash(input.to_ascii_lowercase()));
    }
    if (17..=MAX_VALUE).contains(&input.len())
        && input
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'+' | b'/' | b'='))
    {
        let normal: String = input
            .trim_end_matches('=')
            .chars()
            .map(|c| match c {
                '+' => '-',
                '/' => '_',
                c => c,
            })
            .collect();
        if !normal.contains('=') {
            return Some(Target::Value(normal));
        }
    }
    None
}

/// The hash of a texture URL `https://textures.minecraft.net/texture/<hex>`; `None` for any other
/// URL. An `http://` URL on exactly that host (what Mojang puts in profiles) is upgraded first.
#[must_use]
pub fn texture_hash(url: &str) -> Option<String> {
    let upgraded;
    let url = match url.strip_prefix("http://textures.minecraft.net/") {
        Some(rest) => {
            upgraded = format!("https://textures.minecraft.net/{rest}");
            upgraded.as_str()
        }
        None => url,
    };
    if !allowed_url(url, TEXTURE_HOSTS) {
        return None;
    }
    let hash = url.strip_prefix("https://textures.minecraft.net/texture/")?;
    (!hash.is_empty() && hash.len() <= 128 && is_hex(hash)).then(|| hash.to_ascii_lowercase())
}

fn texture_url(hash: &str) -> String {
    format!("https://textures.minecraft.net/texture/{hash}")
}

/// The skin URL inside a decoded texture JSON (`textures.SKIN.url`).
#[must_use]
pub fn skin_url_of_json(json: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(json).ok()?;
    v.get("textures")?
        .get("SKIN")?
        .get("url")?
        .as_str()
        .map(str::to_owned)
}

/// Decodes a Base64 texture value (any alphabet, padding optional) and returns the texture hash
/// of its skin URL, after validating the host.
///
/// # Errors
/// [`SkinError::Bad`] when it does not decode, has no skin URL or points to another host.
pub fn hash_of_value(value: &str) -> Result<String, SkinError> {
    let normal: String = value
        .trim_end_matches('=')
        .chars()
        .map(|c| match c {
            '+' => '-',
            '/' => '_',
            c => c,
        })
        .collect();
    let bytes = URL_SAFE_NO_PAD
        .decode(normal.as_bytes())
        .map_err(|_| SkinError::Bad("the texture value is not Base64"))?;
    if bytes.len() > 8192 {
        return Err(SkinError::Bad("the texture value is too large"));
    }
    let url = skin_url_of_json(&bytes).ok_or(SkinError::Bad("the texture value has no skin"))?;
    texture_hash(&url).ok_or(SkinError::Bad("the skin is not on textures.minecraft.net"))
}

/// The `id` of a `users/profiles/minecraft/<name>` answer (32 hex digits).
#[must_use]
pub fn profile_id(json: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(json).ok()?;
    let id = v.get("id")?.as_str()?;
    (id.len() == 32 && is_hex(id)).then(|| id.to_ascii_lowercase())
}

/// The `textures` property value of a session server profile.
#[must_use]
pub fn profile_texture_value(json: &[u8]) -> Option<String> {
    let v: Value = serde_json::from_slice(json).ok()?;
    v.get("properties")?
        .as_array()?
        .iter()
        .find(|p| p.get("name").and_then(Value::as_str) == Some("textures"))?
        .get("value")?
        .as_str()
        .map(str::to_owned)
}

/// Whether the bytes are a PNG of 64x64 or 64x32 pixels.
#[must_use]
pub fn valid_skin_png(bytes: &[u8]) -> bool {
    const MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.len() < 33 || bytes.len() as u64 > MAX_SKIN || bytes[..8] != MAGIC {
        return false;
    }
    if bytes[8..12] != [0, 0, 0, 13] || &bytes[12..16] != b"IHDR" {
        return false;
    }
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    w == 64 && (h == 64 || h == 32)
}

/// A sliding window rate limit.
#[derive(Debug)]
pub struct Window {
    limit: usize,
    span: Duration,
    hits: VecDeque<Instant>,
}

impl Window {
    /// `limit` hits per `span`.
    #[must_use]
    pub fn new(limit: usize, span: Duration) -> Window {
        Window {
            limit,
            span,
            hits: VecDeque::new(),
        }
    }

    /// Records a hit; `Err(seconds to wait)` when the limit is reached.
    ///
    /// # Errors
    /// The wait in seconds.
    pub fn hit(&mut self, now: Instant) -> Result<(), u64> {
        while self
            .hits
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= self.span)
        {
            self.hits.pop_front();
        }
        if self.hits.len() >= self.limit {
            let wait = self.hits.front().map_or(1, |t| {
                self.span
                    .saturating_sub(now.saturating_duration_since(*t))
                    .as_secs()
                    .max(1)
            });
            return Err(wait);
        }
        self.hits.push_back(now);
        Ok(())
    }
}

/// The skin resolver.
pub struct Skins {
    fetcher: Arc<dyn Fetcher>,
    clock: Arc<dyn Clock>,
    names: Mutex<HashMap<String, (String, u64)>>,
    limiter: Mutex<Window>,
    inflight: AtomicUsize,
}

struct InflightGuard<'a>(&'a AtomicUsize);

impl Drop for InflightGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Skins {
    /// A resolver.
    #[must_use]
    pub fn new(fetcher: Arc<dyn Fetcher>, clock: Arc<dyn Clock>) -> Skins {
        Skins {
            fetcher,
            clock,
            names: Mutex::new(HashMap::new()),
            limiter: Mutex::new(Window::new(LOOKUPS_PER_MIN, Duration::from_secs(60))),
            inflight: AtomicUsize::new(0),
        }
    }

    fn cache_path(dir: &Path, hash: &str) -> PathBuf {
        dir.join("skins").join(format!("{hash}.png"))
    }

    fn cached(&self, dir: &Path, hash: &str) -> Option<Vec<u8>> {
        let path = Self::cache_path(dir, hash);
        let age = std::fs::metadata(&path)
            .ok()?
            .modified()
            .ok()
            .and_then(|m| m.elapsed().ok());
        // A file from the future (clock change) counts as fresh once; expired files are replaced.
        if age.is_some_and(|a| a.as_secs() >= TTL_SECS) {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        valid_skin_png(&bytes).then_some(bytes)
    }

    fn store(dir: &Path, hash: &str, bytes: &[u8]) {
        let path = Self::cache_path(dir, hash);
        let Some(parent) = path.parent() else { return };
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
        let tmp = parent.join(format!("{hash}.tmp{}", std::process::id()));
        if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }

    /// Takes one lookup out of the budget (once per request).
    fn permit(&self, got: &mut bool) -> Result<(), SkinError> {
        if *got {
            return Ok(());
        }
        let now = self.clock.now();
        self.limiter
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .hit(now)
            .map_err(SkinError::RateLimited)?;
        *got = true;
        Ok(())
    }

    fn json_get(&self, url: &str, hosts: &[&str]) -> Result<Vec<u8>, SkinError> {
        if !allowed_url(url, hosts) {
            return Err(SkinError::Upstream);
        }
        match self.fetcher.get_quick(url, MAX_JSON) {
            Ok(b) => Ok(b),
            Err(FetchError::Status(204 | 404)) => Err(SkinError::NotFound),
            Err(_) => Err(SkinError::Upstream),
        }
    }

    fn fetch_texture(&self, dir: &Path, hash: &str, got: &mut bool) -> Result<Vec<u8>, SkinError> {
        if let Some(b) = self.cached(dir, hash) {
            return Ok(b);
        }
        self.permit(got)?;
        let url = texture_url(hash);
        if !allowed_url(&url, TEXTURE_HOSTS) {
            return Err(SkinError::Bad("the skin is not on textures.minecraft.net"));
        }
        let bytes = self
            .fetcher
            .get_quick(&url, MAX_SKIN)
            .map_err(|e| match e {
                FetchError::Status(404) => SkinError::NotFound,
                _ => SkinError::Upstream,
            })?;
        if !valid_skin_png(&bytes) {
            return Err(SkinError::Upstream);
        }
        Self::store(dir, hash, &bytes);
        Ok(bytes)
    }

    fn hash_of_uuid(&self, uuid: &str, got: &mut bool) -> Result<String, SkinError> {
        self.permit(got)?;
        let url = format!("https://sessionserver.mojang.com/session/minecraft/profile/{uuid}");
        let body = self.json_get(&url, SESSION_HOSTS)?;
        let value = profile_texture_value(&body).ok_or(SkinError::NotFound)?;
        hash_of_value(&value).map_err(|_| SkinError::Upstream)
    }

    fn hash_of_name(&self, name: &str, got: &mut bool) -> Result<String, SkinError> {
        let key = name.to_ascii_lowercase();
        let now = self.clock.unix();
        if let Some((hash, at)) = self
            .names
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&key)
            && now.saturating_sub(*at) < TTL_SECS
        {
            return Ok(hash.clone());
        }
        self.permit(got)?;
        let url = format!("https://api.mojang.com/users/profiles/minecraft/{name}");
        let body = self.json_get(&url, API_HOSTS)?;
        let id = profile_id(&body).ok_or(SkinError::NotFound)?;
        let hash = self.hash_of_uuid(&id, got)?;
        let mut names = self.names.lock().unwrap_or_else(PoisonError::into_inner);
        if names.len() >= MAX_NAMES {
            names.clear();
        }
        names.insert(key, (hash.clone(), now));
        Ok(hash)
    }

    /// The skin PNG for an input of the route.
    ///
    /// # Errors
    /// [`SkinError`].
    pub fn resolve(&self, cache_dir: &Path, input: &str) -> Result<Vec<u8>, SkinError> {
        let target = classify(input).ok_or(SkinError::Bad("not a name, UUID, hash or value"))?;
        if self.inflight.fetch_add(1, Ordering::SeqCst) >= MAX_INFLIGHT {
            self.inflight.fetch_sub(1, Ordering::SeqCst);
            return Err(SkinError::Busy);
        }
        let _guard = InflightGuard(&self.inflight);
        let mut got = false;
        let hash = match target {
            Target::Hash(h) => h,
            Target::Value(v) => hash_of_value(&v)?,
            Target::Name(n) => self.hash_of_name(&n, &mut got)?,
            Target::Uuid(u) => self.hash_of_uuid(&u, &mut got)?,
        };
        self.fetch_texture(cache_dir, &hash, &mut got)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::editor::assets::testkit::{FakeClock, FakeFetcher, temp_dir, tiny_png};
    use base64::engine::general_purpose::STANDARD;

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    pub(crate) fn value_for(url: &str) -> String {
        let json = format!(r#"{{"textures":{{"SKIN":{{"url":"{url}"}}}}}}"#);
        STANDARD.encode(json)
    }

    fn profile(url: &str) -> String {
        format!(
            r#"{{"id":"069a79f444e94726a5befca90e38aaf5","name":"Notch","properties":[{{"name":"textures","value":"{}"}}]}}"#,
            value_for(url)
        )
    }

    #[test]
    fn classifies_inputs() {
        assert_eq!(classify("Notch"), Some(Target::Name("Notch".into())));
        assert_eq!(classify("a_B9"), Some(Target::Name("a_B9".into())));
        assert_eq!(
            classify(&"a".repeat(16)),
            Some(Target::Name("a".repeat(16)))
        );
        assert!(matches!(classify(&"a".repeat(17)), Some(Target::Value(_))));
        let id = "069a79f444e94726a5befca90e38aaf5";
        assert_eq!(classify(id), Some(Target::Uuid(id.into())));
        assert_eq!(
            classify("069A79F4-44E9-4726-A5BE-FCA90E38AAF5"),
            Some(Target::Uuid(id.into()))
        );
        assert_eq!(classify(HASH), Some(Target::Hash(HASH.into())));
        for bad in [
            "",
            "a b",
            "../etc/passwd",
            "name.png",
            "Not;ch",
            "069a79f4-44e9-4726-a5be-fca90e38aaf",
            "069a79f4-44e9-4726-a5be-fca90e38aafg",
            "https://textures.minecraft.net/texture/ab",
            "a=b=c=d=e=f=g=h=i=j",
        ] {
            assert!(
                !matches!(
                    classify(bad),
                    Some(Target::Name(_) | Target::Uuid(_) | Target::Hash(_))
                ),
                "{bad:?}"
            );
        }
        assert_eq!(classify("%2e%2e%2f%2e%2e%2fxxxxxxxxxx"), None);
        assert_eq!(classify(&"a".repeat(MAX_VALUE + 1)), None);
    }

    #[test]
    fn texture_urls_are_strict() {
        let ok = format!("https://textures.minecraft.net/texture/{HASH}");
        assert_eq!(texture_hash(&ok), Some(HASH.into()));
        assert_eq!(
            texture_hash(&format!("http://textures.minecraft.net/texture/{HASH}")),
            Some(HASH.into())
        );
        for bad in [
            "https://evil.example/texture/ab",
            "http://evil.example/texture/ab",
            "http://textures.minecraft.net.evil.example/texture/ab",
            "http://textures.minecraft.net@evil.example/texture/ab",
            "https://textures.minecraft.net@evil.example/texture/ab",
            "https://textures.minecraft.net:444/texture/ab",
            "http://textures.minecraft.net:80/texture/ab",
            "https://textures.minecraft.net/other/ab",
            "https://textures.minecraft.net/texture/",
            "https://textures.minecraft.net/texture/../x",
            "https://textures.minecraft.net/texture/zz",
            "https://textures.minecraft.net/texture/ab?x=1",
            "https://textures.minecraft.net/texture/ab/c",
            "ftp://textures.minecraft.net/texture/ab",
            "file:///etc/passwd",
            "",
        ] {
            assert_eq!(texture_hash(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn decodes_texture_values() {
        let url = format!("http://textures.minecraft.net/texture/{HASH}");
        let v = value_for(&url);
        assert_eq!(hash_of_value(&v).unwrap(), HASH);
        let urlsafe = v.replace('+', "-").replace('/', "_").replace('=', "");
        assert_eq!(hash_of_value(&urlsafe).unwrap(), HASH);
        assert!(hash_of_value(&value_for("http://evil.example/texture/ab")).is_err());
        assert!(hash_of_value("!!!!").is_err());
        assert!(hash_of_value(&STANDARD.encode("{}")).is_err());
        assert!(hash_of_value(&STANDARD.encode("not json")).is_err());
        assert!(hash_of_value(&STANDARD.encode(r#"{"textures":{"CAPE":{"url":"x"}}}"#)).is_err());
    }

    #[test]
    fn png_check() {
        assert!(valid_skin_png(&tiny_png(64, 64)));
        assert!(valid_skin_png(&tiny_png(64, 32)));
        assert!(!valid_skin_png(&tiny_png(128, 128)));
        assert!(!valid_skin_png(&tiny_png(64, 16)));
        assert!(!valid_skin_png(b"GIF89a................................"));
        assert!(!valid_skin_png(b""));
        let mut big = tiny_png(64, 64);
        big.resize(MAX_SKIN as usize + 1, 0);
        assert!(!valid_skin_png(&big));
    }

    fn rig() -> (Skins, Arc<FakeFetcher>, Arc<FakeClock>, PathBuf) {
        let f = Arc::new(FakeFetcher::default());
        let c = Arc::new(FakeClock::default());
        let s = Skins::new(f.clone(), c.clone());
        (s, f, c, temp_dir("skin"))
    }

    fn mojang(f: &FakeFetcher) -> String {
        let url = format!("http://textures.minecraft.net/texture/{HASH}");
        f.on(
            "https://api.mojang.com/users/profiles/minecraft/Notch",
            Ok(br#"{"id":"069a79f444e94726a5befca90e38aaf5","name":"Notch"}"#.to_vec()),
        );
        f.on(
            "https://sessionserver.mojang.com/session/minecraft/profile/069a79f444e94726a5befca90e38aaf5",
            Ok(profile(&url).into_bytes()),
        );
        f.on(
            &format!("https://textures.minecraft.net/texture/{HASH}"),
            Ok(tiny_png(64, 64)),
        );
        HASH.to_owned()
    }

    #[test]
    fn resolves_a_name_and_caches_it() {
        let (s, f, _c, dir) = rig();
        mojang(&f);
        let png = s.resolve(&dir, "Notch").unwrap();
        assert!(valid_skin_png(&png));
        assert_eq!(f.calls().len(), 3);
        // Second time: memory name cache plus disk cache, no network.
        assert_eq!(s.resolve(&dir, "notch").unwrap(), png);
        assert_eq!(f.calls().len(), 3);
        assert!(dir.join("skins").join(format!("{HASH}.png")).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_fetched_url_is_on_an_allowed_host() {
        let (s, f, _c, dir) = rig();
        mojang(&f);
        s.resolve(&dir, "Notch").unwrap();
        for u in f.calls() {
            assert!(
                allowed_url(&u, API_HOSTS)
                    || allowed_url(&u, SESSION_HOSTS)
                    || allowed_url(&u, TEXTURE_HOSTS),
                "{u}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_value_with_a_foreign_host_fetches_nothing() {
        let (s, f, _c, dir) = rig();
        for url in [
            "http://evil.example/texture/ab",
            "https://textures.minecraft.net.evil.example/texture/ab",
            "https://textures.minecraft.net@evil.example/texture/ab",
            "http://127.0.0.1/texture/ab",
        ] {
            let v = value_for(url)
                .replace('+', "-")
                .replace('/', "_")
                .replace('=', "");
            assert!(
                matches!(s.resolve(&dir, &v), Err(SkinError::Bad(_))),
                "{url}"
            );
        }
        assert!(f.calls().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_hash_and_a_value_resolve_directly() {
        let (s, f, _c, dir) = rig();
        f.on(
            &format!("https://textures.minecraft.net/texture/{HASH}"),
            Ok(tiny_png(64, 32)),
        );
        assert!(s.resolve(&dir, HASH).is_ok());
        let v = value_for(&format!("http://textures.minecraft.net/texture/{HASH}"));
        let v = v.replace('+', "-").replace('/', "_");
        assert!(s.resolve(&dir, &v).is_ok());
        assert_eq!(f.calls().len(), 1, "the second one comes from the cache");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upstream_problems_map_to_errors() {
        let (s, f, _c, dir) = rig();
        assert_eq!(s.resolve(&dir, "Nobody"), Err(SkinError::Upstream));
        f.on(
            "https://api.mojang.com/users/profiles/minecraft/Ghost",
            Err(FetchError::Status(404)),
        );
        assert_eq!(s.resolve(&dir, "Ghost"), Err(SkinError::NotFound));
        f.on(
            "https://api.mojang.com/users/profiles/minecraft/Empty",
            Err(FetchError::Status(204)),
        );
        assert_eq!(s.resolve(&dir, "Empty"), Err(SkinError::NotFound));
        assert!(matches!(s.resolve(&dir, "a b"), Err(SkinError::Bad(_))));
        // A texture that is not a skin-sized PNG.
        let other = "f".repeat(64);
        f.on(
            &format!("https://textures.minecraft.net/texture/{other}"),
            Ok(tiny_png(10, 10)),
        );
        assert_eq!(s.resolve(&dir, &other), Err(SkinError::Upstream));
        f.on(
            &format!("https://textures.minecraft.net/texture/{}", "e".repeat(64)),
            Err(FetchError::TooLarge),
        );
        assert_eq!(s.resolve(&dir, &"e".repeat(64)), Err(SkinError::Upstream));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lookups_are_rate_limited_and_refill() {
        let (s, f, c, dir) = rig();
        for i in 0..LOOKUPS_PER_MIN {
            let hash = format!("{i:064x}");
            f.on(
                &format!("https://textures.minecraft.net/texture/{hash}"),
                Ok(tiny_png(64, 64)),
            );
            s.resolve(&dir, &hash).unwrap();
        }
        let extra = format!("{:064x}", 99);
        f.on(
            &format!("https://textures.minecraft.net/texture/{extra}"),
            Ok(tiny_png(64, 64)),
        );
        match s.resolve(&dir, &extra) {
            Err(SkinError::RateLimited(w)) => assert!((1..=60).contains(&w)),
            other => panic!("{other:?}"),
        }
        // A cached skin needs no lookup.
        assert!(s.resolve(&dir, &format!("{:064x}", 0)).is_ok());
        c.advance(Duration::from_secs(61));
        assert!(s.resolve(&dir, &extra).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_name_costs_one_lookup_not_three() {
        let (s, f, _c, dir) = rig();
        mojang(&f);
        s.resolve(&dir, "Notch").unwrap();
        assert_eq!(s.limiter.lock().unwrap().hits.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn expired_cache_files_are_refetched() {
        let (s, f, _c, dir) = rig();
        f.on(
            &format!("https://textures.minecraft.net/texture/{HASH}"),
            Ok(tiny_png(64, 64)),
        );
        s.resolve(&dir, HASH).unwrap();
        let path = dir.join("skins").join(format!("{HASH}.png"));
        let old = std::time::SystemTime::now() - Duration::from_secs(TTL_SECS + 60);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(old)
            .unwrap();
        s.resolve(&dir, HASH).unwrap();
        assert_eq!(f.calls().len(), 2);
        // A corrupt cache file is not served.
        std::fs::write(&path, b"junk").unwrap();
        s.resolve(&dir, HASH).unwrap();
        assert_eq!(f.calls().len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn window_counts() {
        let mut w = Window::new(2, Duration::from_secs(10));
        let t = Instant::now();
        assert!(w.hit(t).is_ok());
        assert!(w.hit(t).is_ok());
        assert!(w.hit(t + Duration::from_secs(1)).is_err());
        assert!(w.hit(t + Duration::from_secs(10)).is_ok());
    }
}
