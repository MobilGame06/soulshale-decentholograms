//! The request and the answer of the editor's routes, as plain data.
//!
//! Soul2Web does the HTTP: the login, the limits and the headers. The adapter (`host/web.rs`)
//! turns its request into a [`Request`] and an [`Response`] back into its answer, so everything
//! behind the routes is unit tested without a server.

use super::Owner;

/// The request methods the routes tell apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// `GET`.
    Get,
    /// `POST`.
    Post,
    /// Anything else (always refused).
    Other,
}

impl Method {
    /// The method of a request line.
    #[must_use]
    pub fn parse(text: &str) -> Method {
        match text {
            "GET" => Method::Get,
            "POST" => Method::Post,
            _ => Method::Other,
        }
    }
}

/// A request below the plugin's page (`/p/<id>/`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// The method.
    pub method: Method,
    /// The path below the plugin, decoded, starting with `/`.
    pub path: String,
    /// The raw query without the `?`.
    pub query: String,
    /// Whether the body is declared `application/json`.
    pub json: bool,
    /// The body.
    pub body: Vec<u8>,
    /// Who is logged in.
    pub owner: Owner,
}

impl Request {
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
    /// A server-sent events stream on this channel instead of a body.
    pub events: Option<&'static str>,
}

impl Response {
    fn plain(status: u16, content_type: &'static str, body: Vec<u8>) -> Response {
        Response {
            status,
            content_type,
            body,
            retry_after: None,
            private_cache: false,
            events: None,
        }
    }

    /// A JSON answer.
    #[must_use]
    pub fn json(status: u16, value: &serde_json::Value) -> Response {
        Response::plain(
            status,
            "application/json; charset=utf-8",
            serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec()),
        )
    }

    /// A binary answer; `cache` lets the browser keep it for an hour (asset files).
    #[must_use]
    pub fn bytes(content_type: &'static str, body: Vec<u8>, cache: bool) -> Response {
        Response {
            private_cache: cache,
            ..Response::plain(200, content_type, body)
        }
    }

    /// An answer without a body.
    #[must_use]
    pub fn empty(status: u16) -> Response {
        Response::plain(status, "", Vec::new())
    }

    /// `{"error": code, "message": message}`.
    #[must_use]
    pub fn error(status: u16, code: &str, message: &str) -> Response {
        Response::json(
            status,
            &serde_json::json!({"error": code, "message": message}),
        )
    }

    /// The stream of the live channel.
    #[must_use]
    pub fn events(channel: &'static str) -> Response {
        Response {
            events: Some(channel),
            ..Response::empty(200)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(query: &str) -> Request {
        Request {
            method: Method::Get,
            path: "/api/poll".to_owned(),
            query: query.to_owned(),
            json: false,
            body: Vec::new(),
            owner: Owner::Console,
        }
    }

    #[test]
    fn methods_are_told_apart() {
        assert_eq!(Method::parse("GET"), Method::Get);
        assert_eq!(Method::parse("POST"), Method::Post);
        for m in ["get", "PUT", "DELETE", "HEAD", ""] {
            assert_eq!(Method::parse(m), Method::Other, "{m}");
        }
    }

    #[test]
    fn query_parameters_are_found_by_name() {
        let r = request("a=1&since=7&flag&since=8");
        assert_eq!(r.query_param("since"), Some("7"));
        assert_eq!(r.query_param("a"), Some("1"));
        assert_eq!(r.query_param("flag"), None);
        assert_eq!(r.query_param("x"), None);
        assert_eq!(request("").query_param("since"), None);
    }

    #[test]
    fn answers_carry_their_shape() {
        let e = Response::error(400, "bad_request", "no");
        assert_eq!(e.status, 400);
        assert!(String::from_utf8_lossy(&e.body).contains("\"error\":\"bad_request\""));
        assert!(Response::bytes("image/png", vec![1], true).private_cache);
        assert!(!Response::empty(404).private_cache);
        assert_eq!(Response::events("dh").events, Some("dh"));
        assert!(Response::json(200, &serde_json::json!({})).events.is_none());
    }
}
