//! A minimal, strict HTTP/1.1 request reader and response writer over `std::io`.
//!
//! Only what the editor needs: `GET` and `POST`, `Content-Length` bodies, one request per
//! connection (`Connection: close`). Everything else is refused: chunked bodies, folded headers,
//! bare line feeds, control characters, duplicate or conflicting length headers, oversize heads
//! and bodies. The reader works on any [`Read`], so it is unit tested without sockets.

use std::io::{self, Read, Write};
use std::time::Instant;

/// Largest request line plus headers, in bytes.
pub const MAX_HEAD: usize = 16 * 1024;
/// Largest body, in bytes.
pub const MAX_BODY: usize = 2 * 1024 * 1024;
/// Longest request target, in bytes.
pub const MAX_TARGET: usize = 2048;
/// Most header lines.
pub const MAX_HEADERS: usize = 64;

/// The request methods the server knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// `GET`.
    Get,
    /// `POST`.
    Post,
}

/// A parsed request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The method.
    pub method: Method,
    /// The path of the target, without the query (not percent decoded).
    pub path: String,
    /// The raw query without the `?`.
    pub query: String,
    /// Header names (lower case) and values (trimmed).
    pub headers: Vec<(String, String)>,
    /// The body.
    pub body: Vec<u8>,
}

impl Request {
    /// The first header with this (lower case) name.
    #[must_use]
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    /// The value of a query parameter (`since=3`), not percent decoded (the asset index decodes `prefix` itself).
    #[must_use]
    pub fn query_param(&self, key: &str) -> Option<&str> {
        self.query
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v)
    }
}

/// Why a request was refused: the status the connection answers with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReqError {
    /// Malformed request (400).
    Bad(&'static str),
    /// A method other than `GET` or `POST` (405).
    Method,
    /// Head or body too large (413 for the body, 431 for the head).
    TooLarge,
    /// The head is larger than [`MAX_HEAD`] (431).
    HeadTooLarge,
    /// A protocol version other than 1.1 (505).
    Version,
    /// The client was too slow (408).
    Timeout,
    /// The client closed the connection before a full request arrived.
    Closed,
}

impl ReqError {
    /// The HTTP status of the answer.
    #[must_use]
    pub const fn status(self) -> u16 {
        match self {
            Self::Bad(_) | Self::Closed => 400,
            Self::Method => 405,
            Self::TooLarge => 413,
            Self::HeadTooLarge => 431,
            Self::Version => 505,
            Self::Timeout => 408,
        }
    }

    /// A short reason for the JSON answer.
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::Bad(m) => m,
            Self::Method => "only GET and POST are supported",
            Self::TooLarge => "the body is too large",
            Self::HeadTooLarge => "the request head is too large",
            Self::Version => "only HTTP/1.1 is supported",
            Self::Timeout => "the request took too long",
            Self::Closed => "the connection closed early",
        }
    }
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

fn read_some<R: Read>(r: &mut R, buf: &mut [u8], deadline: Instant) -> Result<usize, ReqError> {
    loop {
        if Instant::now() >= deadline {
            return Err(ReqError::Timeout);
        }
        match r.read(buf) {
            Ok(n) => return Ok(n),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) =>
            {
                return Err(ReqError::Timeout);
            }
            Err(_) => return Err(ReqError::Closed),
        }
    }
}

/// Reads one request. `deadline` bounds the whole read (slow clients get [`ReqError::Timeout`]).
///
/// # Errors
/// [`ReqError`] for anything that is not a well formed, small enough request.
pub fn read_request<R: Read>(r: &mut R, deadline: Instant) -> Result<Request, ReqError> {
    let mut buf: Vec<u8> = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    let head_end = loop {
        if let Some(pos) = find_head_end(&buf) {
            break pos;
        }
        if buf.len() > MAX_HEAD {
            return Err(ReqError::HeadTooLarge);
        }
        let n = read_some(r, &mut chunk, deadline)?;
        if n == 0 {
            return Err(ReqError::Closed);
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    if head_end + 4 > MAX_HEAD {
        return Err(ReqError::HeadTooLarge);
    }
    let mut req = parse_head(&buf[..head_end])?;
    let length = body_length(&req)?;
    let mut body: Vec<u8> = buf[head_end + 4..].to_vec();
    if body.len() > length {
        // Bytes after the body (pipelining) are never read: the connection closes after the answer.
        body.truncate(length);
    }
    while body.len() < length {
        let want = (length - body.len()).min(chunk.len());
        let n = read_some(r, &mut chunk[..want], deadline)?;
        if n == 0 {
            return Err(ReqError::Closed);
        }
        body.extend_from_slice(&chunk[..n]);
    }
    req.body = body;
    Ok(req)
}

fn find_head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn parse_head(head: &[u8]) -> Result<Request, ReqError> {
    if head
        .iter()
        .any(|b| *b == 0 || (*b < 0x20 && !matches!(*b, b'\r' | b'\n' | b'\t')) || *b == 0x7f)
    {
        return Err(ReqError::Bad("control character in the request head"));
    }
    let text = std::str::from_utf8(head).map_err(|_| ReqError::Bad("the head is not UTF-8"))?;
    if !text.is_ascii() {
        return Err(ReqError::Bad("the head must be ASCII"));
    }
    // Every line ends with CRLF: a bare CR or LF anywhere is refused.
    let mut lines = text.split("\r\n");
    let first = lines.next().unwrap_or("");
    let (method, path, query) = parse_request_line(first)?;
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        if line.contains('\r') || line.contains('\n') {
            return Err(ReqError::Bad("bare line break in the request head"));
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            return Err(ReqError::Bad("folded header lines are not supported"));
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(ReqError::Bad("malformed header line"));
        };
        if name.is_empty() || !name.bytes().all(is_token_char) {
            return Err(ReqError::Bad("malformed header name"));
        }
        if headers.len() >= MAX_HEADERS {
            return Err(ReqError::HeadTooLarge);
        }
        headers.push((
            name.to_ascii_lowercase(),
            value.trim_matches([' ', '\t']).to_owned(),
        ));
    }
    Ok(Request {
        method,
        path,
        query,
        headers,
        body: Vec::new(),
    })
}

fn parse_request_line(line: &str) -> Result<(Method, String, String), ReqError> {
    if line.contains('\r') || line.contains('\n') {
        return Err(ReqError::Bad("bare line break in the request line"));
    }
    let parts: Vec<&str> = line.split(' ').collect();
    let [method, target, version] = parts[..] else {
        return Err(ReqError::Bad("malformed request line"));
    };
    let method = match method {
        "GET" => Method::Get,
        "POST" => Method::Post,
        m if !m.is_empty() && m.bytes().all(is_token_char) => return Err(ReqError::Method),
        _ => return Err(ReqError::Bad("malformed request line")),
    };
    if version != "HTTP/1.1" {
        return if version.starts_with("HTTP/") {
            Err(ReqError::Version)
        } else {
            Err(ReqError::Bad("malformed request line"))
        };
    }
    if target.len() > MAX_TARGET {
        return Err(ReqError::Bad("the request target is too long"));
    }
    if !target.starts_with('/') || target.starts_with("//") || target.contains('#') {
        return Err(ReqError::Bad("unsupported request target"));
    }
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (target, ""),
    };
    if path.contains("..") || path.contains('\\') {
        return Err(ReqError::Bad("unsupported request target"));
    }
    Ok((method, path.to_owned(), query.to_owned()))
}

/// The body length from the headers: one `Host`, no `Transfer-Encoding`, at most one
/// `Content-Length` of digits, required (and a JSON type) for `POST`.
fn body_length(req: &Request) -> Result<usize, ReqError> {
    let count = |name: &str| req.headers.iter().filter(|(k, _)| k == name).count();
    if count("host") != 1 || req.header("host").is_none_or(str::is_empty) {
        return Err(ReqError::Bad("exactly one Host header is required"));
    }
    if count("transfer-encoding") > 0 {
        return Err(ReqError::Bad("Transfer-Encoding is not supported"));
    }
    if count("content-length") > 1 {
        return Err(ReqError::Bad("duplicate Content-Length"));
    }
    let length = match req.header("content-length") {
        None => None,
        Some(v) => {
            if v.is_empty() || v.len() > 10 || !v.bytes().all(|b| b.is_ascii_digit()) {
                return Err(ReqError::Bad("invalid Content-Length"));
            }
            Some(
                v.parse::<usize>()
                    .map_err(|_| ReqError::Bad("invalid Content-Length"))?,
            )
        }
    };
    match (req.method, length) {
        (Method::Get, None | Some(0)) => Ok(0),
        (Method::Get, Some(_)) => Err(ReqError::Bad("a GET request has no body")),
        (Method::Post, None) => Err(ReqError::Bad("a POST request needs a Content-Length")),
        (Method::Post, Some(n)) if n > MAX_BODY => Err(ReqError::TooLarge),
        (Method::Post, Some(n)) => {
            let json = req.header("content-type").is_some_and(|t| {
                t.split(';')
                    .next()
                    .is_some_and(|m| m.trim().eq_ignore_ascii_case("application/json"))
            });
            if n > 0 && !json {
                return Err(ReqError::Bad("the body must be application/json"));
            }
            Ok(n)
        }
    }
}

/// An answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    /// Status code.
    pub status: u16,
    /// `Content-Type`, empty for no body.
    pub content_type: &'static str,
    /// Body bytes.
    pub body: Vec<u8>,
    /// `Retry-After` seconds for 429.
    pub retry_after: Option<u64>,
    /// `Cache-Control: private, max-age=3600` instead of `no-store` (asset files only).
    pub private_cache: bool,
}

impl Response {
    /// A JSON answer.
    #[must_use]
    pub fn json(status: u16, value: &serde_json::Value) -> Response {
        Response {
            status,
            content_type: "application/json; charset=utf-8",
            body: serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec()),
            retry_after: None,
            private_cache: false,
        }
    }

    /// A static text answer (`text/html`, `text/css`, `text/javascript`).
    #[must_use]
    pub fn asset(content_type: &'static str, text: &'static str) -> Response {
        Response {
            status: 200,
            content_type,
            body: text.as_bytes().to_vec(),
            retry_after: None,
            private_cache: false,
        }
    }

    /// A binary answer; `cache` lets the browser keep it for an hour (asset files).
    #[must_use]
    pub fn bytes(content_type: &'static str, body: Vec<u8>, cache: bool) -> Response {
        Response {
            status: 200,
            content_type,
            body,
            retry_after: None,
            private_cache: cache,
        }
    }

    /// An answer without a body.
    #[must_use]
    pub fn empty(status: u16) -> Response {
        Response {
            status,
            content_type: "",
            body: Vec::new(),
            retry_after: None,
            private_cache: false,
        }
    }

    /// `{"error": code, "message": message}`.
    #[must_use]
    pub fn error(status: u16, code: &str, message: &str) -> Response {
        Response::json(
            status,
            &serde_json::json!({"error": code, "message": message}),
        )
    }
}

/// The reason phrase of a status.
#[must_use]
pub const fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        505 => "HTTP Version Not Supported",
        _ => "Status",
    }
}

/// The content security policy of every answer.
pub const CSP: &str =
    "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:";

/// The bytes of an answer, with the security headers.
#[must_use]
pub fn render(resp: &Response) -> Vec<u8> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nConnection: close\r\nCache-Control: {}\r\nX-Content-Type-Options: nosniff\r\nContent-Security-Policy: {CSP}\r\nReferrer-Policy: no-referrer\r\nX-Frame-Options: DENY\r\nContent-Length: {}\r\n",
        resp.status,
        reason(resp.status),
        if resp.private_cache && resp.status == 200 {
            "private, max-age=3600"
        } else {
            "no-store"
        },
        resp.body.len()
    );
    if !resp.content_type.is_empty() {
        head.push_str(&format!("Content-Type: {}\r\n", resp.content_type));
    }
    if let Some(s) = resp.retry_after {
        head.push_str(&format!("Retry-After: {s}\r\n"));
    }
    head.push_str("\r\n");
    let mut out = head.into_bytes();
    out.extend_from_slice(&resp.body);
    out
}

/// Writes an answer.
///
/// # Errors
/// The I/O error of the writer.
pub fn write_response<W: Write>(w: &mut W, resp: &Response) -> io::Result<()> {
    w.write_all(&render(resp))?;
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn far() -> Instant {
        Instant::now() + Duration::from_secs(5)
    }

    fn parse(text: &[u8]) -> Result<Request, ReqError> {
        let mut r = text;
        read_request(&mut r, far())
    }

    const GET: &[u8] =
        b"GET /e/abc/api/state?since=4&x=1 HTTP/1.1\r\nHost: localhost:8765\r\nAccept: */*\r\n\r\n";

    #[test]
    fn a_plain_get_parses() {
        let r = parse(GET).unwrap();
        assert_eq!(r.method, Method::Get);
        assert_eq!(r.path, "/e/abc/api/state");
        assert_eq!(r.query_param("since"), Some("4"));
        assert_eq!(r.query_param("nope"), None);
        assert_eq!(r.header("host"), Some("localhost:8765"));
        assert!(r.body.is_empty());
    }

    #[test]
    fn a_post_with_a_body_parses() {
        let r = parse(b"POST /x HTTP/1.1\r\nHost: h\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: 2\r\n\r\n{}").unwrap();
        assert_eq!(r.method, Method::Post);
        assert_eq!(r.body, b"{}");
    }

    #[test]
    fn bytes_after_the_body_are_dropped() {
        let r = parse(b"POST /x HTTP/1.1\r\nHost: h\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{}GET / HTTP/1.1\r\n\r\n").unwrap();
        assert_eq!(r.body, b"{}");
    }

    #[test]
    fn host_is_required_exactly_once() {
        assert!(matches!(
            parse(b"GET / HTTP/1.1\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
        assert!(matches!(
            parse(b"GET / HTTP/1.1\r\nHost: a\r\nHost: b\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
        assert!(matches!(
            parse(b"GET / HTTP/1.1\r\nHost:\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
    }

    #[test]
    fn request_smuggling_shapes_are_refused() {
        // Content-Length plus Transfer-Encoding.
        let both = b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 4\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n";
        assert!(matches!(parse(both), Err(ReqError::Bad(_))));
        // Chunked alone.
        assert!(matches!(
            parse(b"POST / HTTP/1.1\r\nHost: h\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
        // Two lengths, even equal ones.
        assert!(matches!(
            parse(b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 1\r\nContent-Length: 1\r\n\r\nx"),
            Err(ReqError::Bad(_))
        ));
        // Signs, spaces and hex in the length.
        for v in ["+1", "-1", "1 2", "0x1", "", "1,2", "99999999999"] {
            let text = format!(
                "POST / HTTP/1.1\r\nHost: h\r\nContent-Type: application/json\r\nContent-Length: {v}\r\n\r\nx"
            );
            assert!(parse(text.as_bytes()).is_err(), "{v}");
        }
        // Folded header, bare LF, bare CR, NUL, space before the colon.
        assert!(matches!(
            parse(b"GET / HTTP/1.1\r\nHost: h\r\nX: a\r\n b\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
        assert!(matches!(
            parse(b"GET / HTTP/1.1\r\nHost: h\nX: a\r\n\r\n"),
            Err(ReqError::Bad(_) | ReqError::Closed | ReqError::Timeout)
        ));
        assert!(matches!(
            parse(b"GET / HTTP/1.1\r\nHost: h\rX: a\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
        assert!(matches!(
            parse(b"GET / HTTP/1.1\r\nHost: h\r\nX: a\0b\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
        assert!(matches!(
            parse(b"GET / HTTP/1.1\r\nHost : h\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
        // A GET with a body.
        assert!(matches!(
            parse(b"GET / HTTP/1.1\r\nHost: h\r\nContent-Length: 1\r\n\r\nx"),
            Err(ReqError::Bad(_))
        ));
    }

    #[test]
    fn request_line_rules() {
        assert!(matches!(
            parse(b"GET / HTTP/1.0\r\nHost: h\r\n\r\n"),
            Err(ReqError::Version)
        ));
        assert!(matches!(
            parse(b"GET / HTTP/2\r\nHost: h\r\n\r\n"),
            Err(ReqError::Version)
        ));
        assert!(matches!(
            parse(b"GET / FTP/1.1\r\nHost: h\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
        assert!(matches!(
            parse(b"DELETE / HTTP/1.1\r\nHost: h\r\n\r\n"),
            Err(ReqError::Method)
        ));
        assert!(matches!(
            parse(b"get / HTTP/1.1\r\nHost: h\r\n\r\n"),
            Err(ReqError::Method)
        ));
        assert!(matches!(
            parse(b"GET  / HTTP/1.1\r\nHost: h\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
        assert!(matches!(
            parse(b"GET /a b HTTP/1.1\r\nHost: h\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
        assert!(matches!(
            parse(b"GET http://x/ HTTP/1.1\r\nHost: h\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
        assert!(matches!(
            parse(b"GET //x HTTP/1.1\r\nHost: h\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
        assert!(matches!(
            parse(b"GET /a/../b HTTP/1.1\r\nHost: h\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
        assert!(matches!(
            parse(b"GET /a#b HTTP/1.1\r\nHost: h\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
        let long = format!(
            "GET /{} HTTP/1.1\r\nHost: h\r\n\r\n",
            "a".repeat(MAX_TARGET)
        );
        assert!(matches!(parse(long.as_bytes()), Err(ReqError::Bad(_))));
    }

    #[test]
    fn non_ascii_and_invalid_utf8_heads_are_refused() {
        assert!(matches!(
            parse("GET / HTTP/1.1\r\nHost: h\r\nX: \u{e4}\r\n\r\n".as_bytes()),
            Err(ReqError::Bad(_))
        ));
        assert!(matches!(
            parse(b"GET / HTTP/1.1\r\nHost: h\r\nX: \xff\xfe\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
    }

    #[test]
    fn an_oversize_head_is_refused() {
        let big = format!(
            "GET / HTTP/1.1\r\nHost: h\r\nX: {}\r\n\r\n",
            "a".repeat(MAX_HEAD)
        );
        assert_eq!(parse(big.as_bytes()), Err(ReqError::HeadTooLarge));
        // A head that never ends is cut off at the limit, not buffered forever.
        let endless = "a".repeat(MAX_HEAD * 3);
        assert_eq!(parse(endless.as_bytes()), Err(ReqError::HeadTooLarge));
        let many: String = (0..MAX_HEADERS + 1)
            .map(|i| format!("X{i}: 1\r\n"))
            .collect();
        let text = format!("GET / HTTP/1.1\r\nHost: h\r\n{many}\r\n");
        assert_eq!(parse(text.as_bytes()), Err(ReqError::HeadTooLarge));
    }

    #[test]
    fn an_oversize_body_is_refused_before_it_is_read() {
        let text = format!(
            "POST / HTTP/1.1\r\nHost: h\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            MAX_BODY + 1
        );
        assert_eq!(parse(text.as_bytes()), Err(ReqError::TooLarge));
    }

    #[test]
    fn post_needs_a_length_and_a_json_type() {
        assert!(matches!(
            parse(b"POST / HTTP/1.1\r\nHost: h\r\n\r\n"),
            Err(ReqError::Bad(_))
        ));
        assert!(matches!(
            parse(b"POST / HTTP/1.1\r\nHost: h\r\nContent-Type: text/plain\r\nContent-Length: 1\r\n\r\nx"),
            Err(ReqError::Bad(_))
        ));
        assert!(matches!(
            parse(b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 1\r\n\r\nx"),
            Err(ReqError::Bad(_))
        ));
        assert!(parse(b"POST / HTTP/1.1\r\nHost: h\r\nContent-Length: 0\r\n\r\n").is_ok());
    }

    #[test]
    fn a_truncated_request_is_closed() {
        assert_eq!(parse(b"GET / HTT"), Err(ReqError::Closed));
        assert_eq!(
            parse(b"POST / HTTP/1.1\r\nHost: h\r\nContent-Type: application/json\r\nContent-Length: 10\r\n\r\n{}"),
            Err(ReqError::Closed)
        );
    }

    struct Slow {
        data: Vec<u8>,
        pos: usize,
    }

    impl Read for Slow {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            std::thread::sleep(Duration::from_millis(20));
            if self.pos >= self.data.len() {
                return Ok(0);
            }
            buf[0] = self.data[self.pos];
            self.pos += 1;
            Ok(1)
        }
    }

    #[test]
    fn a_slow_client_times_out() {
        let mut slow = Slow {
            data: GET.to_vec(),
            pos: 0,
        };
        let deadline = Instant::now() + Duration::from_millis(150);
        assert_eq!(read_request(&mut slow, deadline), Err(ReqError::Timeout));
    }

    struct TimedOut;

    impl Read for TimedOut {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::from(io::ErrorKind::TimedOut))
        }
    }

    #[test]
    fn a_socket_timeout_is_a_timeout() {
        assert_eq!(read_request(&mut TimedOut, far()), Err(ReqError::Timeout));
    }

    #[test]
    fn responses_carry_the_security_headers() {
        let bytes = render(&Response::json(200, &serde_json::json!({"a": 1})));
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        for h in [
            "Connection: close",
            "Cache-Control: no-store",
            "X-Content-Type-Options: nosniff",
            "Referrer-Policy: no-referrer",
            "Content-Security-Policy: default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:",
            "Content-Type: application/json; charset=utf-8",
            "Content-Length: 7",
        ] {
            assert!(text.contains(h), "{h}");
        }
        assert!(text.ends_with("\r\n\r\n{\"a\":1}"));
        assert!(!text.to_ascii_lowercase().contains("access-control"));
    }

    #[test]
    fn an_empty_answer_has_no_type_and_a_retry_after_is_written() {
        let text = String::from_utf8(render(&Response::empty(404))).unwrap();
        assert!(text.starts_with("HTTP/1.1 404 Not Found\r\n"));
        assert!(!text.contains("\r\nContent-Type"));
        assert!(text.contains("Content-Length: 0"));
        let mut r = Response::empty(429);
        r.retry_after = Some(7);
        assert!(
            String::from_utf8(render(&r))
                .unwrap()
                .contains("Retry-After: 7\r\n")
        );
    }
}
