//! The host allowlists. Every URL the asset service fetches is built from a constant or taken
//! from a Mojang answer, and goes through [`allowed_url`] before it reaches `curl`.

/// The version manifest.
pub const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
/// Hosts of the version manifest and the version json files.
pub const META_HOSTS: &[&str] = &["piston-meta.mojang.com", "launchermeta.mojang.com"];
/// Host of the client jar.
pub const DATA_HOSTS: &[&str] = &["piston-data.mojang.com"];
/// Host of the skin textures.
pub const TEXTURE_HOSTS: &[&str] = &["textures.minecraft.net"];
/// Host of the name to UUID lookup.
pub const API_HOSTS: &[&str] = &["api.mojang.com"];
/// Host of the profile lookup.
pub const SESSION_HOSTS: &[&str] = &["sessionserver.mojang.com"];

/// Whether `url` is an `https://` URL whose host is exactly one of `hosts`.
///
/// Strict on purpose: no user info (`@`), no port, no trailing dot, no backslash, no percent
/// escapes, no fragment, only printable ASCII, and the host must equal an entry (ignoring ASCII
/// case), so `host.evil`, `evil-host` and `host@evil` all fail.
#[must_use]
pub fn allowed_url(url: &str, hosts: &[&str]) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    if !url.bytes().all(|b| (0x21..0x7f).contains(&b)) {
        return false;
    }
    if url.contains(['\\', '%', '#', '@']) {
        return false;
    }
    let end = rest.find(['/', '?']).unwrap_or(rest.len());
    let authority = &rest[..end];
    hosts.iter().any(|h| authority.eq_ignore_ascii_case(h))
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: &[&str] = &["textures.minecraft.net"];

    #[test]
    fn accepts_the_exact_host() {
        assert!(allowed_url("https://textures.minecraft.net/texture/ab", H));
        assert!(allowed_url("https://TEXTURES.minecraft.net/texture/ab", H));
        assert!(allowed_url("https://textures.minecraft.net", H));
        assert!(allowed_url("https://textures.minecraft.net?x=1", H));
        assert!(allowed_url(MANIFEST_URL, META_HOSTS));
    }

    #[test]
    fn refuses_every_bypass() {
        let bad = [
            "http://textures.minecraft.net/texture/ab",
            "HTTPS://textures.minecraft.net/x",
            "ftp://textures.minecraft.net/x",
            "//textures.minecraft.net/x",
            "textures.minecraft.net/x",
            "https://textures.minecraft.net@evil.example/x",
            "https://evil.example@textures.minecraft.net/x",
            "https://textures.minecraft.net:443/x",
            "https://textures.minecraft.net:80@evil.example/x",
            "https://textures.minecraft.net:@evil.example/x",
            "https://textures.minecraft.net.evil.example/x",
            "https://textures.minecraft.net.evil/x",
            "https://evil-textures.minecraft.net/x",
            "https://eviltextures.minecraft.net/x",
            "https://sub.textures.minecraft.net/x",
            "https://textures.minecraft.net./x",
            "https://textures.minecraft.net\\@evil.example/x",
            "https://evil.example\\.textures.minecraft.net/x",
            "https://evil.example#.textures.minecraft.net/x",
            "https://evil.example%2f.textures.minecraft.net/x",
            "https://textures.minecraft.net%2eevil/x",
            "https://textures.minecraft.net /x",
            "https:// textures.minecraft.net/x",
            "https://textures.minecraft.net\t/x",
            "https://textures.minecraft.net\r\n/x",
            "https://textures.minecraft.net\u{0}/x",
            "https://textures\u{2024}minecraft.net/x",
            "https://textur\u{0435}s.minecraft.net/x",
            "https://textures.minecraft.net/x#frag",
            "https://[::1]/x",
            "https://127.0.0.1/x",
            "https://localhost/x",
            "",
            "https://",
            "https:///textures.minecraft.net/",
            "https://x/https://textures.minecraft.net/",
        ];
        for u in bad {
            assert!(!allowed_url(u, H), "{u:?}");
        }
    }

    #[test]
    fn host_lists_are_independent() {
        assert!(!allowed_url(
            "https://piston-data.mojang.com/v1/objects/x/client.jar",
            META_HOSTS
        ));
        assert!(allowed_url(
            "https://piston-data.mojang.com/v1/objects/x/client.jar",
            DATA_HOSTS
        ));
        assert!(allowed_url(
            "https://launchermeta.mojang.com/v1/packages/x/1.21.json",
            META_HOSTS
        ));
        assert!(!allowed_url("https://api.mojang.com/x", SESSION_HOSTS));
    }
}
