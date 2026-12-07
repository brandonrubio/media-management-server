//! Conditional requests and compression, applied to every finished response.
//!
//! - `ETag` + `If-None-Match`: a page or JSON document that has not changed
//!   is answered with `304 Not Modified` and no body. Responses that already
//!   carry an `ETag` (API works and copies use their version) keep it.
//! - gzip for text when the client accepts it, which shrinks HTML and JSON
//!   to roughly a tenth: most of the gain on slow mobile connections.

use std::io::Write as _;

use flate2::Compression;
use flate2::write::GzEncoder;

use super::{Method, Request, Response};

/// `Cache-Control` for a page that shows a secret, such as a new API token.
/// Such pages are never compressed: compressing a secret next to text the
/// visitor typed could leak it through the response size (BREACH).
pub const SECRET: &str = "no-store";

/// Bodies smaller than this are not worth compressing.
const MIN_COMPRESS: usize = 1024;

/// Adds validators and compression to a finished response.
pub fn finish(req: &Request, response: Response) -> Response {
    if !matches!(req.method, Method::Get | Method::Head) || response.status != 200 {
        return response;
    }
    let immutable = response
        .header("cache-control")
        .is_some_and(|c| c.contains("immutable"));
    let mut response = response;
    let secret = response.header("cache-control") == Some(SECRET);
    if response.header("etag").is_none() && !immutable && !secret {
        let tag = format!("W/\"{:016x}\"", fnv1a(response.body()));
        response = response.with_header("ETag", tag);
    }
    if let (Some(tag), Some(wanted)) = (response.header("etag"), req.header("if-none-match"))
        && matches_any(wanted, tag)
    {
        return not_modified(&response);
    }
    compress(req, response)
}

/// A 304 keeps the headers that describe caching, and nothing else.
fn not_modified(full: &Response) -> Response {
    let mut out = Response::new(304);
    for name in ["ETag", "Cache-Control", "Vary", "Content-Location"] {
        if let Some(value) = full.header(name) {
            out = out.with_header(name, value.to_owned());
        }
    }
    out
}

/// `If-None-Match` uses weak comparison: `W/"x"` matches `"x"`.
fn matches_any(header: &str, tag: &str) -> bool {
    let opaque = |t: &str| t.trim().trim_start_matches("W/").to_owned();
    let tag = opaque(tag);
    header
        .split(',')
        .any(|candidate| candidate.trim() == "*" || opaque(candidate) == tag)
}

fn compressible(content_type: &str) -> bool {
    let base = content_type.split(';').next().unwrap_or("").trim();
    base.starts_with("text/")
        || matches!(
            base,
            "application/json" | "application/problem+json" | "image/svg+xml"
        )
}

/// True when `Accept-Encoding` allows gzip (and does not set its q to 0).
fn accepts_gzip(req: &Request) -> bool {
    req.header("accept-encoding").is_some_and(|header| {
        header.split(',').any(|part| {
            let mut pieces = part.split(';');
            let coding = pieces.next().unwrap_or("").trim();
            let refused = pieces.any(|p| {
                p.trim()
                    .strip_prefix("q=")
                    .and_then(|q| q.trim().parse::<f32>().ok())
                    == Some(0.0)
            });
            (coding.eq_ignore_ascii_case("gzip") || coding == "*") && !refused
        })
    })
}

fn compress(req: &Request, response: Response) -> Response {
    let Some(content_type) = response.header("content-type") else {
        return response;
    };
    if !compressible(content_type)
        || response.header("content-encoding").is_some()
        || response.header("cache-control") == Some(SECRET)
    {
        return response;
    }
    // Caches must keep compressed and plain copies apart.
    let response = response.with_header("Vary", "Accept-Encoding");
    if response.body().len() < MIN_COMPRESS || !accepts_gzip(req) {
        return response;
    }
    // Level 5 compresses nearly as well as the maximum at a fraction of the time.
    let mut encoder = GzEncoder::new(
        Vec::with_capacity(response.body().len() / 4),
        Compression::new(5),
    );
    if encoder.write_all(response.body()).is_err() {
        return response;
    }
    match encoder.finish() {
        Ok(gzipped) if gzipped.len() < response.body().len() => response
            .with_header("Content-Encoding", "gzip")
            .with_body(gzipped),
        _ => response,
    }
}

/// 64-bit FNV-1a: fast, and plenty for telling versions of a page apart.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weak_and_strong_tags_compare_weakly() {
        assert!(matches_any("W/\"abc\"", "\"abc\""));
        assert!(matches_any("\"x\", W/\"abc\"", "W/\"abc\""));
        assert!(matches_any("*", "\"abc\""));
        assert!(!matches_any("\"abd\"", "\"abc\""));
    }

    #[test]
    fn content_types() {
        assert!(compressible("text/html; charset=utf-8"));
        assert!(compressible("application/problem+json"));
        assert!(!compressible("image/jpeg"));
        assert!(!compressible("application/x-tar"));
    }

    #[test]
    fn fnv_vectors() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }
}
