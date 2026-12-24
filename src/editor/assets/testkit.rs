//! Fakes for the asset tests: a fetcher without a network, a clock you wind by hand, a tiny jar
//! and a tiny PNG built in memory (no Mojang files anywhere), and temporary folders.

use std::collections::HashMap;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::Clock;
use super::fetch::{FetchError, Fetcher};

/// A zip with the given entries (deflated).
pub fn make_jar(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (name, data) in entries {
        w.start_file(*name, opts).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// A PNG signature and header of the given size (not a decodable image; the checks read only
/// the header).
pub fn tiny_png(w: u32, h: u32) -> Vec<u8> {
    let mut v = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13];
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&w.to_be_bytes());
    v.extend_from_slice(&h.to_be_bytes());
    v.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
    v.extend_from_slice(&[0, 0, 0, 0]);
    v.extend_from_slice(b"IEND");
    v
}

static DIRS: AtomicU64 = AtomicU64::new(0);

/// A new empty folder in the system temp folder (the test removes it).
pub fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!(
        "dh-assets-test-{tag}-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// A clock that only moves when told to.
pub struct FakeClock {
    base: Instant,
    offset: Mutex<Duration>,
}

impl Default for FakeClock {
    fn default() -> Self {
        FakeClock {
            base: Instant::now(),
            offset: Mutex::new(Duration::ZERO),
        }
    }
}

impl FakeClock {
    pub fn advance(&self, d: Duration) {
        *self.offset.lock().unwrap() += d;
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Instant {
        self.base + *self.offset.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn unix(&self) -> u64 {
        1_800_000_000 + self.offset.lock().unwrap().as_secs()
    }
}

/// A fetcher that answers from a table and records every URL it was asked for.
#[derive(Default)]
pub struct FakeFetcher {
    routes: Mutex<HashMap<String, Result<Vec<u8>, FetchError>>>,
    calls: Mutex<Vec<String>>,
    downloads: AtomicUsize,
    delay: Mutex<Duration>,
}

impl FakeFetcher {
    pub fn on(&self, url: &str, answer: Result<Vec<u8>, FetchError>) {
        self.routes.lock().unwrap().insert(url.to_owned(), answer);
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    pub fn downloads(&self) -> usize {
        self.downloads.load(Ordering::SeqCst)
    }

    pub fn set_delay(&self, d: Duration) {
        *self.delay.lock().unwrap() = d;
    }

    fn answer(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        self.calls.lock().unwrap().push(url.to_owned());
        self.routes
            .lock()
            .unwrap()
            .get(url)
            .cloned()
            .unwrap_or_else(|| Err(FetchError::Failed("no route in the fake".to_owned())))
    }
}

impl Fetcher for FakeFetcher {
    fn get(&self, url: &str, max: u64) -> Result<Vec<u8>, FetchError> {
        let b = self.answer(url)?;
        if b.len() as u64 > max {
            return Err(FetchError::TooLarge);
        }
        Ok(b)
    }

    fn download(
        &self,
        url: &str,
        max: u64,
        dest: &Path,
        progress: &(dyn Fn(u64) + Sync),
        cancel: &AtomicBool,
    ) -> Result<(), FetchError> {
        self.downloads.fetch_add(1, Ordering::SeqCst);
        let delay = *self.delay.lock().unwrap();
        if !delay.is_zero() {
            progress(1);
            std::thread::sleep(delay);
        }
        if cancel.load(Ordering::SeqCst) {
            return Err(FetchError::Cancelled);
        }
        let b = self.answer(url)?;
        if b.len() as u64 > max {
            return Err(FetchError::TooLarge);
        }
        std::fs::write(dest, &b).map_err(|e| FetchError::Failed(e.to_string()))?;
        progress(b.len() as u64);
        Ok(())
    }
}
