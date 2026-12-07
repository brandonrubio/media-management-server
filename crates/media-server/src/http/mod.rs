//! A deliberately small HTTP/1.1 implementation built on `std::net`.
//!
//! It supports exactly what this application needs: one request per
//! connection, `Content-Length` request bodies, and URL-encoded or multipart
//! form submissions. It does not speak TLS; when the server is reachable from
//! the internet, put a TLS-terminating reverse proxy (e.g. Caddy) in front.

pub mod cache;
pub mod form;
pub mod multipart;
pub mod server;

use std::fmt;
use std::io::{self, BufRead, Read, Write};

pub use form::Form;

/// Longest request line or header line we accept.
const MAX_LINE_BYTES: u64 = 8 * 1024;
/// Most header lines we accept in one request.
const MAX_HEADERS: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Head,
    Post,
    Put,
    Patch,
    Delete,
    Options,
    Other(String),
}

impl Method {
    fn parse(token: &str) -> Self {
        match token {
            "GET" => Self::Get,
            "HEAD" => Self::Head,
            "POST" => Self::Post,
            "PUT" => Self::Put,
            "PATCH" => Self::Patch,
            "DELETE" => Self::Delete,
            "OPTIONS" => Self::Options,
            other => Self::Other(other.to_owned()),
        }
    }
}

impl fmt::Display for Method {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Get => "GET",
            Self::Head => "HEAD",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Options => "OPTIONS",
            Self::Other(other) => other,
        })
    }
}

/// A fully read HTTP request.
#[derive(Debug)]
pub struct Request {
    pub method: Method,
    /// Percent-decoded path, without the query string.
    pub path: String,
    /// Decoded query-string pairs, in order.
    pub query: Vec<(String, String)>,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// Builds a request directly (tests, and the embedded desktop server).
    pub fn new(method: Method, target: &str, headers: &[(&str, &str)], body: Vec<u8>) -> Self {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        Self {
            method,
            path: form::percent_decode(path, false),
            query: form::parse_urlencoded(query),
            headers: headers
                .iter()
                .map(|(n, v)| ((*n).to_owned(), (*v).to_owned()))
                .collect(),
            body,
        }
    }

    /// Returns the first header with this (case-insensitive) name.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// Returns the first query-string value for `name`.
    pub fn query_param(&self, name: &str) -> Option<&str> {
        self.query
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// The value of a cookie sent by the browser.
    pub fn cookie(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .filter(|(n, _)| n.eq_ignore_ascii_case("cookie"))
            .flat_map(|(_, v)| v.split(';'))
            .filter_map(|pair| pair.trim().split_once('='))
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v)
    }

    /// The media type of the body, lower-cased, without parameters.
    pub fn content_type(&self) -> String {
        self.header("content-type")
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase()
    }

    /// Parses the body as a URL-encoded or multipart form.
    pub fn form(&self) -> Result<Form, HttpError> {
        Form::from_request(self)
    }
}

/// A client error detected while reading or decoding a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HttpError {
    pub status: u16,
    pub message: &'static str,
}

impl HttpError {
    pub const fn new(status: u16, message: &'static str) -> Self {
        Self { status, message }
    }

    const fn bad_request(message: &'static str) -> Self {
        Self::new(400, message)
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.status, self.message)
    }
}

impl std::error::Error for HttpError {}

/// Why a request could not be read.
#[derive(Debug)]
pub enum ReadError {
    /// The peer closed the connection before sending a request.
    Closed,
    /// A socket error, including read timeouts.
    Io(io::Error),
    /// The request was malformed; answer with this status.
    Invalid(HttpError),
    /// The declared body is larger than the configured limit.
    BodyTooLarge { declared: u64 },
}

impl From<HttpError> for ReadError {
    fn from(err: HttpError) -> Self {
        Self::Invalid(err)
    }
}

/// Reads one request (head and body) from `reader`.
pub fn read_request<R: BufRead>(reader: &mut R, max_body: usize) -> Result<Request, ReadError> {
    let mut line = Vec::new();

    // RFC 9112 §2.2: ignore a few empty lines before the request line.
    let mut blank_lines = 0;
    loop {
        if !read_line(reader, &mut line)? {
            return Err(ReadError::Closed);
        }
        if !line.is_empty() {
            break;
        }
        blank_lines += 1;
        if blank_lines > 4 {
            return Err(HttpError::bad_request("expected a request line").into());
        }
    }

    let request_line = std::str::from_utf8(&line)
        .map_err(|_| HttpError::bad_request("request line is not valid UTF-8"))?;
    let mut parts = request_line.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(HttpError::bad_request("malformed request line").into());
    };
    if !version.starts_with("HTTP/1.") {
        return Err(HttpError::new(505, "only HTTP/1.x is supported").into());
    }
    if !target.starts_with('/') {
        return Err(HttpError::bad_request("request target must be an absolute path").into());
    }
    let method = Method::parse(method);
    let (raw_path, raw_query) = target.split_once('?').unwrap_or((target, ""));
    let path = form::percent_decode(raw_path, false);
    let query = form::parse_urlencoded(raw_query);

    let mut headers = Vec::new();
    loop {
        if !read_line(reader, &mut line)? {
            return Err(HttpError::bad_request("connection closed inside headers").into());
        }
        if line.is_empty() {
            break;
        }
        if headers.len() >= MAX_HEADERS {
            return Err(HttpError::new(431, "too many header fields").into());
        }
        let text = std::str::from_utf8(&line)
            .map_err(|_| HttpError::bad_request("header is not valid UTF-8"))?;
        let (name, value) = text
            .split_once(':')
            .ok_or(HttpError::bad_request("malformed header field"))?;
        if name.is_empty() || name.contains(char::is_whitespace) {
            return Err(HttpError::bad_request("malformed header name").into());
        }
        headers.push((name.to_owned(), value.trim().to_owned()));
    }

    let mut request = Request {
        method,
        path,
        query,
        headers,
        body: Vec::new(),
    };

    if request.header("transfer-encoding").is_some() {
        return Err(HttpError::new(501, "chunked request bodies are not supported").into());
    }
    let declared = match request.header("content-length") {
        None => 0,
        Some(value) => value
            .parse::<u64>()
            .map_err(|_| HttpError::bad_request("invalid Content-Length"))?,
    };
    if declared > max_body as u64 {
        return Err(ReadError::BodyTooLarge { declared });
    }
    if declared > 0 {
        // `declared <= max_body`, so this fits in usize.
        let mut body = Vec::with_capacity(declared as usize);
        reader
            .take(declared)
            .read_to_end(&mut body)
            .map_err(ReadError::Io)?;
        if body.len() as u64 != declared {
            return Err(HttpError::bad_request("request body ended early").into());
        }
        request.body = body;
    }
    Ok(request)
}

/// Reads a CRLF- (or LF-) terminated line into `buf`, without the terminator.
/// Returns `Ok(false)` at end of stream.
fn read_line<R: BufRead>(reader: &mut R, buf: &mut Vec<u8>) -> Result<bool, ReadError> {
    buf.clear();
    let n = reader
        .take(MAX_LINE_BYTES)
        .read_until(b'\n', buf)
        .map_err(ReadError::Io)?;
    if n == 0 {
        return Ok(false);
    }
    if buf.last() != Some(&b'\n') {
        return Err(if n as u64 >= MAX_LINE_BYTES {
            HttpError::new(431, "header line too long").into()
        } else {
            HttpError::bad_request("unexpected end of request").into()
        });
    }
    buf.pop();
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    Ok(true)
}

/// An HTTP response. Every response closes the connection afterwards.
#[derive(Debug)]
pub struct Response {
    pub status: u16,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

/// Headers added to every response unless the handler set them already.
const DEFAULT_HEADERS: &[(&str, &str)] = &[
    ("Cache-Control", "private, no-cache"),
    (
        "Content-Security-Policy",
        "default-src 'none'; img-src 'self'; style-src 'self'; form-action 'self'; \
         frame-ancestors 'none'; base-uri 'none'",
    ),
    ("X-Content-Type-Options", "nosniff"),
    ("X-Frame-Options", "DENY"),
    ("Referrer-Policy", "same-origin"),
];

impl Response {
    pub fn new(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    pub fn html(status: u16, body: String) -> Self {
        Self::new(status)
            .with_header("Content-Type", "text/html; charset=utf-8")
            .with_body(body.into_bytes())
    }

    /// A JSON response.
    pub fn json(status: u16, value: &impl serde::Serialize) -> Self {
        let body = serde_json::to_vec_pretty(value).unwrap_or_else(|_| b"null".to_vec());
        Self::new(status)
            .with_header("Content-Type", "application/json")
            .with_body(body)
    }

    /// An RFC 9457 problem response.
    pub fn problem(status: u16, title: &str, detail: &str, extra: serde_json::Value) -> Self {
        let mut body = serde_json::json!({
            "type": "about:blank",
            "status": status,
            "title": title,
            "detail": detail,
        });
        if let (Some(map), serde_json::Value::Object(extra)) = (body.as_object_mut(), extra) {
            map.extend(extra);
        }
        let bytes = serde_json::to_vec_pretty(&body).unwrap_or_default();
        Self::new(status)
            .with_header("Content-Type", "application/problem+json")
            .with_body(bytes)
    }

    pub fn text(status: u16, body: &str) -> Self {
        Self::new(status)
            .with_header("Content-Type", "text/plain; charset=utf-8")
            .with_body(body.as_bytes().to_vec())
    }

    /// `303 See Other`: the redirect to use after a successful form POST.
    pub fn see_other(location: &str) -> Self {
        Self::new(303).with_header("Location", location)
    }

    #[must_use]
    pub fn with_header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    #[must_use]
    pub fn with_body(mut self, body: Vec<u8>) -> Self {
        self.body = body;
        self
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// Serialises the response. `include_body` is false for `HEAD` requests.
    pub fn write_to<W: Write>(&self, out: &mut W, include_body: bool) -> io::Result<()> {
        let mut head = format!(
            "HTTP/1.1 {} {}\r\n",
            self.status,
            reason_phrase(self.status)
        );
        let own = self.headers.iter().map(|(n, v)| (*n, v.as_str()));
        let defaults = DEFAULT_HEADERS
            .iter()
            .copied()
            .filter(|(name, _)| self.header(name).is_none());
        for (name, value) in own.chain(defaults) {
            // Header values come from our own code, but never let one split the head.
            let value: String = value
                .chars()
                .filter(|c| !matches!(c, '\r' | '\n'))
                .collect();
            head.push_str(name);
            head.push_str(": ");
            head.push_str(&value);
            head.push_str("\r\n");
        }
        head.push_str(&format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n",
            self.body.len()
        ));
        out.write_all(head.as_bytes())?;
        if include_body {
            out.write_all(&self.body)?;
        }
        out.flush()
    }
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved Permanently",
        303 => "See Other",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        412 => "Precondition Failed",
        413 => "Content Too Large",
        415 => "Unsupported Media Type",
        422 => "Unprocessable Content",
        428 => "Precondition Required",
        502 => "Bad Gateway",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        503 => "Service Unavailable",
        505 => "HTTP Version Not Supported",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn read(raw: &str) -> Result<Request, ReadError> {
        read_request(&mut Cursor::new(raw.as_bytes().to_vec()), 1024)
    }

    #[test]
    fn parses_get_with_query() {
        let req = read("GET /items%2Fx?q=zelda+breath&type=video_game HTTP/1.1\r\nHost: a\r\n\r\n")
            .unwrap();
        assert_eq!(req.method, Method::Get);
        assert_eq!(req.path, "/items/x");
        assert_eq!(req.query_param("q"), Some("zelda breath"));
        assert_eq!(req.query_param("type"), Some("video_game"));
        assert_eq!(req.header("HOST"), Some("a"));
    }

    #[test]
    fn reads_body_by_content_length() {
        let req = read("POST / HTTP/1.1\r\nContent-Length: 5\r\n\r\nhelloEXTRA").unwrap();
        assert_eq!(req.body, b"hello");
    }

    #[test]
    fn rejects_oversized_body() {
        let err = read("POST / HTTP/1.1\r\nContent-Length: 5000\r\n\r\n").unwrap_err();
        assert!(matches!(err, ReadError::BodyTooLarge { declared: 5000 }));
    }

    #[test]
    fn rejects_malformed_requests() {
        for raw in [
            "GET\r\n\r\n",
            "GET / HTTP/1.1\r\nbad header\r\n\r\n",
            "GET http://x/ HTTP/1.1\r\n\r\n",
            "POST / HTTP/1.1\r\nContent-Length: 10\r\n\r\nshort",
        ] {
            assert!(matches!(read(raw), Err(ReadError::Invalid(_))), "{raw:?}");
        }
        assert!(matches!(read(""), Err(ReadError::Closed)));
    }

    #[test]
    fn response_includes_security_headers() {
        let mut out = Vec::new();
        Response::html(200, "<p>hi</p>".into())
            .write_to(&mut out, true)
            .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(text.contains("X-Content-Type-Options: nosniff\r\n"));
        assert!(text.contains("Content-Length: 9\r\n"));
        assert!(text.ends_with("\r\n\r\n<p>hi</p>"));
    }
}
