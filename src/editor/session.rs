//! Editor sessions: random tokens, constant-time lookup, idle expiry, a per-session rate limit.
//!
//! Pure data with an injected clock (`now` is a parameter), so every rule is unit tested.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Length of a token in characters (32 bytes, hex).
pub const TOKEN_LEN: usize = 64;
/// API requests a session may make per window.
pub const RATE_LIMIT: usize = 60;
/// Asset requests (preview files) a session may make per window.
pub const ASSET_RATE_LIMIT: usize = 600;
/// The rate limit window.
pub const RATE_WINDOW: Duration = Duration::from_secs(60);

/// Who a session belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Owner {
    /// The console.
    Console,
    /// A player, by name.
    Player(String),
}

impl Owner {
    /// The name shown in the editor (`console` for the console).
    #[must_use]
    pub fn name(&self) -> &str {
        match self {
            Owner::Console => "console",
            Owner::Player(n) => n,
        }
    }

    /// Whether two owners are the same sender (player names ignore case).
    #[must_use]
    pub fn same(&self, other: &Owner) -> bool {
        match (self, other) {
            (Owner::Console, Owner::Console) => true,
            (Owner::Player(a), Owner::Player(b)) => a.eq_ignore_ascii_case(b),
            _ => false,
        }
    }
}

/// Where tokens come from (the real source is the operating system's random generator).
pub trait TokenSource: Send + Sync {
    /// A new token: [`TOKEN_LEN`] lower case hex characters.
    fn next_token(&self) -> String;
}

/// Tokens from `getrandom`.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsTokens;

impl TokenSource for OsTokens {
    fn next_token(&self) -> String {
        let mut bytes = [0u8; 32];
        if getrandom::fill(&mut bytes).is_err() {
            // No entropy: a token must never be guessable, so fail closed with an unusable one.
            return String::new();
        }
        hex(&bytes)
    }
}

/// Lower case hex.
#[must_use]
pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(char::from(DIGITS[usize::from(b >> 4)]));
        out.push(char::from(DIGITS[usize::from(b & 15)]));
    }
    out
}

/// Whether two byte strings are equal, in time that depends only on their length.
#[must_use]
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

/// Whether a path segment looks like a token (so a lookup is worth doing).
#[must_use]
pub fn looks_like_token(s: &str) -> bool {
    s.len() == TOKEN_LEN
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// One session.
#[derive(Debug, Clone)]
pub struct Session {
    /// The token (secret).
    pub token: String,
    /// The owner.
    pub owner: Owner,
    /// Last request.
    pub last_active: Instant,
    /// Times of the requests inside the rate window.
    hits: VecDeque<Instant>,
    /// Times of the asset requests inside the rate window.
    asset_hits: VecDeque<Instant>,
}

/// Which rate limit a request counts against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bucket {
    /// The API: [`RATE_LIMIT`] per window.
    Api,
    /// The asset files of the preview: [`ASSET_RATE_LIMIT`] per window.
    Assets,
}

/// What a lookup tells the caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Touch {
    /// The session is valid; carries the owner.
    Ok(Owner),
    /// Too many requests; retry after this many seconds.
    Limited(u64),
}

/// Why a session could not be created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreateError {
    /// `max-sessions` reached.
    Limit,
    /// No token could be made.
    NoEntropy,
}

/// All sessions.
#[derive(Debug)]
pub struct SessionStore {
    sessions: Vec<Session>,
    max: usize,
    idle: Duration,
}

impl SessionStore {
    /// An empty store.
    #[must_use]
    pub fn new(max: usize, idle: Duration) -> SessionStore {
        SessionStore {
            sessions: Vec::new(),
            max: max.max(1),
            idle,
        }
    }

    /// Changes the limits (a reload of the configuration); existing sessions stay.
    pub fn set_limits(&mut self, max: usize, idle: Duration) {
        self.max = max.max(1);
        self.idle = idle;
    }

    /// Number of live sessions.
    #[must_use]
    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    /// Whether there is none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// Drops the sessions idle for longer than the limit; returns how many.
    pub fn expire(&mut self, now: Instant) -> usize {
        let idle = self.idle;
        let before = self.sessions.len();
        self.sessions
            .retain(|s| now.saturating_duration_since(s.last_active) < idle);
        before - self.sessions.len()
    }

    /// Creates a session.
    ///
    /// # Errors
    /// [`CreateError`] at the limit or without entropy.
    pub fn create(
        &mut self,
        owner: Owner,
        tokens: &dyn TokenSource,
        now: Instant,
    ) -> Result<String, CreateError> {
        self.expire(now);
        if self.sessions.len() >= self.max {
            return Err(CreateError::Limit);
        }
        let token = tokens.next_token();
        if !looks_like_token(&token) || self.sessions.iter().any(|s| s.token == token) {
            return Err(CreateError::NoEntropy);
        }
        self.sessions.push(Session {
            token: token.clone(),
            owner,
            last_active: now,
            hits: VecDeque::new(),
            asset_hits: VecDeque::new(),
        });
        Ok(token)
    }

    fn position(&self, token: &str) -> Option<usize> {
        if !looks_like_token(token) {
            return None;
        }
        // Every session is compared, with no early exit, so the time says nothing about which
        // token (or how much of one) matched.
        let mut found = None;
        for (i, s) in self.sessions.iter().enumerate() {
            if ct_eq(s.token.as_bytes(), token.as_bytes()) {
                found = Some(i);
            }
        }
        found
    }

    /// Whether the token belongs to a live session (no activity is recorded).
    #[must_use]
    pub fn contains(&self, token: &str, now: Instant) -> bool {
        self.position(token).is_some_and(|i| {
            now.saturating_duration_since(self.sessions[i].last_active) < self.idle
        })
    }

    /// Looks a token up and records one request: refreshes the idle time and applies the rate
    /// limit. `None` for an unknown or expired token.
    pub fn touch(&mut self, token: &str, now: Instant) -> Option<Touch> {
        self.touch_in(token, now, Bucket::Api)
    }

    /// Like [`SessionStore::touch`], counting against the limit of `bucket`.
    pub fn touch_in(&mut self, token: &str, now: Instant, bucket: Bucket) -> Option<Touch> {
        let i = self.position(token)?;
        if now.saturating_duration_since(self.sessions[i].last_active) >= self.idle {
            self.sessions.remove(i);
            return None;
        }
        let s = &mut self.sessions[i];
        let (hits, limit) = match bucket {
            Bucket::Api => (&mut s.hits, RATE_LIMIT),
            Bucket::Assets => (&mut s.asset_hits, ASSET_RATE_LIMIT),
        };
        while hits
            .front()
            .is_some_and(|t| now.saturating_duration_since(*t) >= RATE_WINDOW)
        {
            hits.pop_front();
        }
        if hits.len() >= limit {
            let wait = hits.front().map_or(1, |t| {
                RATE_WINDOW
                    .saturating_sub(now.saturating_duration_since(*t))
                    .as_secs()
                    .max(1)
            });
            return Some(Touch::Limited(wait));
        }
        hits.push_back(now);
        s.last_active = now;
        Some(Touch::Ok(s.owner.clone()))
    }

    /// Ends the session with this token; returns whether there was one.
    pub fn close(&mut self, token: &str) -> bool {
        match self.position(token) {
            Some(i) => {
                self.sessions.remove(i);
                true
            }
            None => false,
        }
    }

    /// Ends every session of an owner; returns how many.
    pub fn close_owner(&mut self, owner: &Owner) -> usize {
        let before = self.sessions.len();
        self.sessions.retain(|s| !s.owner.same(owner));
        before - self.sessions.len()
    }

    /// Ends every session.
    pub fn close_all(&mut self) -> usize {
        let n = self.sessions.len();
        self.sessions.clear();
        n
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Counting tokens: `000..01`, `000..02`, ...
    #[derive(Default)]
    pub struct Counting(pub AtomicU64);

    impl TokenSource for Counting {
        fn next_token(&self) -> String {
            let n = self.0.fetch_add(1, Ordering::SeqCst) + 1;
            format!("{n:064x}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::Counting;
    use super::*;

    fn store() -> SessionStore {
        SessionStore::new(2, Duration::from_secs(60))
    }

    fn me() -> Owner {
        Owner::Player("Steve".into())
    }

    #[test]
    fn os_tokens_are_64_hex_and_differ() {
        let a = OsTokens.next_token();
        let b = OsTokens.next_token();
        assert!(looks_like_token(&a) && looks_like_token(&b));
        assert_ne!(a, b);
    }

    #[test]
    fn hex_and_constant_time_compare() {
        assert_eq!(hex(&[0, 15, 16, 255]), "000f10ff");
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"ab"));
        assert!(ct_eq(b"", b""));
    }

    #[test]
    fn token_shape() {
        assert!(looks_like_token(&"a".repeat(64)));
        assert!(!looks_like_token(&"A".repeat(64)));
        assert!(!looks_like_token(&"a".repeat(63)));
        assert!(!looks_like_token(&"g".repeat(64)));
        assert!(!looks_like_token(""));
    }

    #[test]
    fn create_and_find() {
        let mut s = store();
        let now = Instant::now();
        let t = s.create(me(), &Counting::default(), now).unwrap();
        assert_eq!(s.touch(&t, now), Some(Touch::Ok(me())));
        assert_eq!(s.touch(&"b".repeat(64), now), None);
        assert_eq!(s.touch("short", now), None);
        assert_eq!(s.len(), 1);
    }

    #[test]
    fn the_session_limit_applies_and_frees_up() {
        let mut s = store();
        let c = Counting::default();
        let now = Instant::now();
        let a = s.create(me(), &c, now).unwrap();
        s.create(Owner::Console, &c, now).unwrap();
        assert_eq!(s.create(me(), &c, now), Err(CreateError::Limit));
        assert!(s.close(&a));
        assert!(!s.close(&a));
        assert!(s.create(me(), &c, now).is_ok());
    }

    #[test]
    fn idle_sessions_expire_and_activity_keeps_them() {
        let mut s = store();
        let now = Instant::now();
        let t = s.create(me(), &Counting::default(), now).unwrap();
        let later = now + Duration::from_secs(59);
        assert!(s.touch(&t, later).is_some());
        let much_later = later + Duration::from_secs(59);
        assert!(
            s.touch(&t, much_later).is_some(),
            "touch refreshed the idle time"
        );
        let gone = much_later + Duration::from_secs(60);
        assert!(!s.contains(&t, gone));
        assert_eq!(s.touch(&t, gone), None);
        assert!(s.is_empty());
    }

    #[test]
    fn expire_drops_only_the_idle_ones() {
        let mut s = SessionStore::new(5, Duration::from_secs(10));
        let c = Counting::default();
        let t0 = Instant::now();
        s.create(me(), &c, t0).unwrap();
        let fresh = s
            .create(Owner::Console, &c, t0 + Duration::from_secs(8))
            .unwrap();
        assert_eq!(s.expire(t0 + Duration::from_secs(12)), 1);
        assert!(s.contains(&fresh, t0 + Duration::from_secs(12)));
    }

    #[test]
    fn the_rate_limit_is_60_per_minute_per_session() {
        let mut s = SessionStore::new(4, Duration::from_secs(600));
        let c = Counting::default();
        let now = Instant::now();
        let a = s.create(me(), &c, now).unwrap();
        let b = s.create(Owner::Console, &c, now).unwrap();
        for _ in 0..RATE_LIMIT {
            assert!(matches!(s.touch(&a, now), Some(Touch::Ok(_))));
        }
        assert!(matches!(s.touch(&a, now), Some(Touch::Limited(w)) if (1..=60).contains(&w)));
        // Another session is not affected.
        assert!(matches!(s.touch(&b, now), Some(Touch::Ok(_))));
        // After the window the session works again.
        assert!(matches!(
            s.touch(&a, now + RATE_WINDOW + Duration::from_secs(1)),
            Some(Touch::Ok(_))
        ));
    }

    #[test]
    fn a_limited_request_does_not_extend_the_session() {
        let mut s = SessionStore::new(4, Duration::from_secs(100));
        let now = Instant::now();
        let a = s.create(me(), &Counting::default(), now).unwrap();
        for _ in 0..RATE_LIMIT {
            s.touch(&a, now);
        }
        assert!(matches!(
            s.touch(&a, now + Duration::from_secs(50)),
            Some(Touch::Limited(_))
        ));
        assert_eq!(s.touch(&a, now + Duration::from_secs(101)), None);
    }

    #[test]
    fn close_owner_ignores_name_case_and_keeps_others() {
        let mut s = SessionStore::new(5, Duration::from_secs(60));
        let c = Counting::default();
        let now = Instant::now();
        s.create(me(), &c, now).unwrap();
        s.create(Owner::Player("steve".into()), &c, now).unwrap();
        s.create(Owner::Console, &c, now).unwrap();
        s.create(Owner::Player("Alex".into()), &c, now).unwrap();
        assert_eq!(s.close_owner(&me()), 2);
        assert_eq!(s.len(), 2);
        assert_eq!(s.close_owner(&Owner::Console), 1);
        assert_eq!(s.close_all(), 1);
    }

    #[test]
    fn a_bad_token_source_creates_nothing() {
        struct Empty;
        impl TokenSource for Empty {
            fn next_token(&self) -> String {
                String::new()
            }
        }
        let mut s = store();
        assert_eq!(
            s.create(me(), &Empty, Instant::now()),
            Err(CreateError::NoEntropy)
        );
        assert!(s.is_empty());
    }

    #[test]
    fn owner_names() {
        assert_eq!(Owner::Console.name(), "console");
        assert_eq!(me().name(), "Steve");
        assert!(!Owner::Console.same(&me()));
    }
}
