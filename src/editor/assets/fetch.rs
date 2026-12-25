//! Fetching over HTTPS through the system `curl`, like the update checker (the plugin has no TLS
//! client of its own). Behind the [`Fetcher`] trait so everything above it is tested without a
//! network. Callers check the host with `hosts::allowed_url` first; curl is also told to speak
//! https only and never to follow a redirect.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Why a fetch failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// The server answered with another status than 200 (redirects included).
    Status(u16),
    /// The answer was larger than the cap.
    TooLarge,
    /// The operation was cancelled.
    Cancelled,
    /// `curl` is missing, failed or timed out (text).
    Failed(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::Status(s) => write!(f, "the server answered {s}"),
            FetchError::TooLarge => f.write_str("the answer is larger than allowed"),
            FetchError::Cancelled => f.write_str("cancelled"),
            FetchError::Failed(m) => f.write_str(m),
        }
    }
}

/// An HTTPS client.
pub trait Fetcher: Send + Sync {
    /// `GET`s a small answer into memory (`200` only, at most `max` bytes).
    ///
    /// # Errors
    /// [`FetchError`].
    fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, FetchError>;

    /// Like [`Fetcher::get`], for answers a visitor waits for (skins): it gives up after a few
    /// seconds, because Soul2Web gives a route ten seconds in all.
    ///
    /// # Errors
    /// [`FetchError`].
    fn get_quick(&self, url: &str, max: u64) -> Result<Vec<u8>, FetchError> {
        self.get(url, max)
    }

    /// `GET`s a large answer into the file `dest` (`200` only, at most `max` bytes), calling
    /// `progress` with the bytes received so far. The file is removed on failure.
    ///
    /// # Errors
    /// [`FetchError`].
    fn download(
        &self,
        url: &str,
        max: u64,
        dest: &Path,
        progress: &(dyn Fn(u64) + Sync),
        cancel: &AtomicBool,
    ) -> Result<(), FetchError>;
}

/// The real fetcher: system `curl`.
#[derive(Debug, Default, Clone, Copy)]
pub struct Curl;

fn base_command(max: u64, total_secs: u64) -> Command {
    let mut c = Command::new("curl");
    c.arg("-q") // no curlrc; must be the first argument
        .args(["--silent", "--proto", "=https", "--max-redirs", "0"])
        .args(["--connect-timeout", "10"])
        .args(["--max-time", &total_secs.to_string()])
        .args(["--max-filesize", &max.to_string()])
        .args(["-H", "User-Agent: soulshale-decentholograms"])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    c
}

fn exit_error(code: Option<i32>) -> FetchError {
    match code {
        Some(63) => FetchError::TooLarge,
        Some(28) => FetchError::Failed("the request timed out".to_owned()),
        Some(c) => FetchError::Failed(format!("curl failed with exit code {c}")),
        None => FetchError::Failed("curl was stopped".to_owned()),
    }
}

impl Curl {
    fn get_within(url: &str, max: u64, seconds: u64) -> Result<Vec<u8>, FetchError> {
        // The body is followed by "\n<status>" (curl's write-out), so the status is known
        // without `--fail` treating a redirect as success.
        let mut child = base_command(max, seconds)
            .args(["--connect-timeout", &seconds.min(10).to_string()])
            .args(["-w", "\n%{http_code}"])
            .arg(url)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| FetchError::Failed(format!("curl cannot be started: {e}")))?;
        let mut body = Vec::new();
        if let Some(out) = child.stdout.take() {
            let _ = out.take(max + 16).read_to_end(&mut body);
        }
        if body.len() as u64 > max + 8 {
            let _ = child.kill();
            let _ = child.wait();
            return Err(FetchError::TooLarge);
        }
        let status = child
            .wait()
            .map_err(|e| FetchError::Failed(e.to_string()))?;
        if !status.success() {
            return Err(exit_error(status.code()));
        }
        let cut = body.len().saturating_sub(4);
        let code: u16 = std::str::from_utf8(&body[cut..])
            .ok()
            .and_then(|t| t.strip_prefix('\n'))
            .and_then(|t| t.parse().ok())
            .ok_or_else(|| FetchError::Failed("no status from curl".to_owned()))?;
        if code != 200 {
            return Err(FetchError::Status(code));
        }
        body.truncate(cut);
        if body.len() as u64 > max {
            return Err(FetchError::TooLarge);
        }
        Ok(body)
    }
}

impl Fetcher for Curl {
    fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, FetchError> {
        Curl::get_within(url, max, 30)
    }

    fn get_quick(&self, url: &str, max: u64) -> Result<Vec<u8>, FetchError> {
        Curl::get_within(url, max, 3)
    }

    fn download(
        &self,
        url: &str,
        max: u64,
        dest: &Path,
        progress: &(dyn Fn(u64) + Sync),
        cancel: &AtomicBool,
    ) -> Result<(), FetchError> {
        let mut child = base_command(max, 120)
            .args(["-w", "%{http_code}", "-o"])
            .arg(dest)
            .arg(url)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| FetchError::Failed(format!("curl cannot be started: {e}")))?;
        let started = Instant::now();
        let result = loop {
            let len = std::fs::metadata(dest).map_or(0, |m| m.len());
            progress(len);
            if cancel.load(Ordering::SeqCst) {
                break Err(FetchError::Cancelled);
            }
            if len > max {
                break Err(FetchError::TooLarge);
            }
            if started.elapsed() > Duration::from_secs(130) {
                break Err(FetchError::Failed("the download took too long".to_owned()));
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    let mut code = String::new();
                    if let Some(mut out) = child.stdout.take() {
                        let _ = out.read_to_string(&mut code);
                    }
                    break if !status.success() {
                        Err(exit_error(status.code()))
                    } else {
                        match code.trim().parse::<u16>() {
                            Ok(200) => Ok(()),
                            Ok(c) => Err(FetchError::Status(c)),
                            Err(_) => Err(FetchError::Failed("no status from curl".to_owned())),
                        }
                    };
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                Err(e) => break Err(FetchError::Failed(e.to_string())),
            }
        };
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(dest);
        } else {
            progress(std::fs::metadata(dest).map_or(0, |m| m.len()));
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Needs the network and `curl`; run with `cargo test -- --ignored curl_`.
    #[test]
    #[ignore = "needs the network"]
    fn curl_get_and_download_work_against_mojang() {
        let url = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
        let body = Curl.get(url, 8 * 1024 * 1024).unwrap();
        assert!(body.starts_with(b"{"));
        assert_eq!(Curl.get(url, 100), Err(FetchError::TooLarge));
        let dest = std::env::temp_dir().join(format!("dh-curl-test-{}", std::process::id()));
        Curl.download(
            url,
            8 * 1024 * 1024,
            &dest,
            &|_| {},
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), body);
        let _ = std::fs::remove_file(&dest);
        assert!(
            Curl.download(url, 100, &dest, &|_| {}, &AtomicBool::new(false))
                .is_err()
        );
        assert!(!dest.exists());
        assert!(matches!(
            Curl.get("https://piston-meta.mojang.com/nope", 1000),
            Err(FetchError::Status(404 | 403))
        ));
    }
}
