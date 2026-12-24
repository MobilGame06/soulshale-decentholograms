//! Parsing of the Mojang version manifest and version json.

use serde_json::Value;

use super::hosts::{DATA_HOSTS, META_HOSTS, allowed_url};

/// Largest client jar that is downloaded.
pub const MAX_JAR: u64 = 64 * 1024 * 1024;

/// The manifest entry that was picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    /// The version id.
    pub id: String,
    /// The URL of its version json (host checked).
    pub url: String,
    /// The wanted version was not in the manifest and the newest release was taken.
    pub fallback: bool,
}

/// The `downloads.client` entry of a version json.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientDownload {
    /// The jar URL (host checked).
    pub url: String,
    /// Lower case SHA-1, 40 hex digits.
    pub sha1: String,
    /// Size in bytes, `1..=MAX_JAR`.
    pub size: u64,
}

fn entry(versions: &[Value], id: &str) -> Option<Pick> {
    let v = versions
        .iter()
        .find(|v| v.get("id").and_then(Value::as_str) == Some(id))?;
    let url = v.get("url").and_then(Value::as_str)?;
    allowed_url(url, META_HOSTS).then(|| Pick {
        id: id.to_owned(),
        url: url.to_owned(),
        fallback: false,
    })
}

/// Picks the entry for `wanted`; an unknown id takes the newest release.
///
/// # Errors
/// A message when the manifest is not usable or the entry's URL is not on an allowed host.
pub fn pick_version(manifest: &[u8], wanted: &str) -> Result<Pick, String> {
    let root: Value =
        serde_json::from_slice(manifest).map_err(|_| "the version manifest is not JSON")?;
    let versions = root
        .get("versions")
        .and_then(Value::as_array)
        .ok_or("the version manifest has no versions")?;
    if let Some(p) = entry(versions, wanted) {
        return Ok(p);
    }
    if versions
        .iter()
        .any(|v| v.get("id").and_then(Value::as_str) == Some(wanted))
    {
        return Err(format!(
            "the manifest entry of {wanted} points at a host that is not allowed"
        ));
    }
    let latest = root
        .get("latest")
        .and_then(|l| l.get("release"))
        .and_then(Value::as_str)
        .ok_or("the version manifest names no latest release")?;
    let mut p = entry(versions, latest)
        .ok_or_else(|| format!("the latest release {latest} is not usable"))?;
    p.fallback = true;
    Ok(p)
}

/// Reads `downloads.client` of a version json.
///
/// # Errors
/// A message when a field is missing, the SHA-1 is not 40 hex digits, the size is outside
/// `1..=MAX_JAR` or the URL is not on the allowed host.
pub fn parse_client(version_json: &[u8]) -> Result<ClientDownload, String> {
    let root: Value =
        serde_json::from_slice(version_json).map_err(|_| "the version file is not JSON")?;
    let client = root
        .get("downloads")
        .and_then(|d| d.get("client"))
        .ok_or("the version file has no client download")?;
    let url = client
        .get("url")
        .and_then(Value::as_str)
        .ok_or("the client download has no url")?;
    if !allowed_url(url, DATA_HOSTS) {
        return Err("the client download is on a host that is not allowed".to_owned());
    }
    let sha1 = client
        .get("sha1")
        .and_then(Value::as_str)
        .ok_or("the client download has no sha1")?
        .to_ascii_lowercase();
    if sha1.len() != 40 || !sha1.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("the client sha1 is not 40 hex digits".to_owned());
    }
    let size = client
        .get("size")
        .and_then(Value::as_u64)
        .ok_or("the client download has no size")?;
    if size == 0 || size > MAX_JAR {
        return Err(format!("the client jar size {size} is not acceptable"));
    }
    Ok(ClientDownload {
        url: url.to_owned(),
        sha1,
        size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn manifest() -> Vec<u8> {
        json!({
            "latest": {"release": "1.21.4", "snapshot": "1.21.5-pre1"},
            "versions": [
                {"id": "1.21.5-pre1", "type": "snapshot", "url": "https://piston-meta.mojang.com/v1/packages/a/1.21.5-pre1.json"},
                {"id": "1.21.4", "type": "release", "url": "https://piston-meta.mojang.com/v1/packages/b/1.21.4.json"},
                {"id": "1.20", "type": "release", "url": "https://launchermeta.mojang.com/v1/packages/c/1.20.json"},
                {"id": "evil", "type": "release", "url": "https://evil.example/x.json"},
                {"id": "port", "type": "release", "url": "https://piston-meta.mojang.com:444/x.json"},
            ]
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn picks_the_wanted_version() {
        let p = pick_version(&manifest(), "1.20").unwrap();
        assert_eq!(p.id, "1.20");
        assert!(p.url.starts_with("https://launchermeta.mojang.com/"));
        assert!(!p.fallback);
    }

    #[test]
    fn an_unknown_version_takes_the_newest_release() {
        let p = pick_version(&manifest(), "9.9").unwrap();
        assert_eq!(p.id, "1.21.4");
        assert!(p.fallback);
    }

    #[test]
    fn a_manifest_url_on_another_host_is_refused() {
        assert!(pick_version(&manifest(), "evil").is_err());
        assert!(pick_version(&manifest(), "port").is_err());
    }

    #[test]
    fn broken_manifests_are_errors() {
        assert!(pick_version(b"nope", "1.20").is_err());
        assert!(pick_version(b"{}", "1.20").is_err());
        assert!(pick_version(br#"{"versions":[]}"#, "1.20").is_err());
        assert!(pick_version(br#"{"versions":[],"latest":{"release":"x"}}"#, "1.20").is_err());
    }

    fn version(url: &str, sha1: &str, size: u64) -> Vec<u8> {
        json!({"downloads": {"client": {"url": url, "sha1": sha1, "size": size}}})
            .to_string()
            .into_bytes()
    }

    const SHA: &str = "0123456789abcdef0123456789ABCDEF01234567";

    #[test]
    fn parses_the_client_download() {
        let d = parse_client(&version(
            "https://piston-data.mojang.com/v1/objects/x/client.jar",
            SHA,
            1234,
        ))
        .unwrap();
        assert_eq!(d.size, 1234);
        assert_eq!(d.sha1, SHA.to_ascii_lowercase());
    }

    #[test]
    fn refuses_bad_client_downloads() {
        let ok = "https://piston-data.mojang.com/v1/objects/x/client.jar";
        for (u, s, n) in [
            ("https://evil.example/client.jar", SHA, 10),
            ("http://piston-data.mojang.com/client.jar", SHA, 10),
            ("https://piston-data.mojang.com@evil.example/c.jar", SHA, 10),
            ("https://piston-meta.mojang.com/client.jar", SHA, 10),
            (ok, "zz", 10),
            (ok, "0123456789abcdef0123456789abcdef0123456", 10),
            (ok, "0123456789abcdef0123456789abcdef012345gg", 10),
            (ok, SHA, 0),
            (ok, SHA, MAX_JAR + 1),
        ] {
            assert!(parse_client(&version(u, s, n)).is_err(), "{u} {s} {n}");
        }
        assert!(parse_client(b"{}").is_err());
        assert!(parse_client(b"[").is_err());
        assert!(parse_client(br#"{"downloads":{"client":{"url":"https://piston-data.mojang.com/x","sha1":"0123456789abcdef0123456789abcdef01234567"}}}"#).is_err());
    }
}
