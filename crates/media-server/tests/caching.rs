//! HTTP caching, compression and paging.

mod common;

use std::io::Read as _;

use common::{PNG, TestServer, text};
use media_server::http::Method;

fn gunzip(bytes: &[u8]) -> String {
    let mut out = String::new();
    flate2::read::GzDecoder::new(bytes)
        .read_to_string(&mut out)
        .unwrap();
    out
}

#[test]
fn unchanged_pages_answer_304_and_changes_give_a_new_tag() {
    let mut s = TestServer::new();
    s.add_film("Alien");
    let first = s.get("/");
    let tag = first
        .header("etag")
        .expect("pages carry an ETag")
        .to_owned();
    assert!(tag.starts_with("W/\""));

    let again = s.request(Method::Get, "/", &[("If-None-Match", &tag)], Vec::new());
    assert_eq!(again.status, 304);
    assert!(again.body().is_empty());
    assert_eq!(again.header("etag"), Some(tag.as_str()));

    s.add_film("Aliens");
    let changed = s.request(Method::Get, "/", &[("If-None-Match", &tag)], Vec::new());
    assert_eq!(changed.status, 200);
    assert_ne!(changed.header("etag"), Some(tag.as_str()));
}

#[test]
fn text_is_gzipped_when_accepted() {
    let mut s = TestServer::new();
    for n in 0..10 {
        s.add_film(&format!("Film number {n}"));
    }
    let plain = s.get("/");
    assert_eq!(plain.header("content-encoding"), None);
    assert_eq!(plain.header("vary"), Some("Accept-Encoding"));

    let zipped = s.request(
        Method::Get,
        "/",
        &[("Accept-Encoding", "br, gzip;q=0.8")],
        Vec::new(),
    );
    assert_eq!(zipped.header("content-encoding"), Some("gzip"));
    assert!(zipped.body().len() < plain.body().len() / 2);
    assert_eq!(gunzip(zipped.body()), text(&plain));

    let refused = s.request(
        Method::Get,
        "/",
        &[("Accept-Encoding", "gzip;q=0")],
        Vec::new(),
    );
    assert_eq!(refused.header("content-encoding"), None);

    // The API too.
    let api = s.api_with(
        Method::Get,
        "/works",
        None,
        None,
        &[("Accept-Encoding", "gzip")],
    );
    assert_eq!(api.header("content-encoding"), Some("gzip"));
    assert!(gunzip(api.body()).contains("Film number 3"));
}

#[test]
fn stylesheet_is_versioned_and_cached_for_good() {
    let mut s = TestServer::new();
    let page = text(&s.get("/"));
    let start = page.find("/static/style.css?v=").unwrap();
    let href: String = page[start..].chars().take_while(|c| *c != '"').collect();

    let css = s.get(&href);
    assert_eq!(css.status, 200);
    assert_eq!(
        css.header("cache-control"),
        Some("public, max-age=31536000, immutable")
    );
    // An old or missing version is still served, but must be revalidated.
    let stale = s.get("/static/style.css?v=00000000");
    // (The server's default "private, no-cache" is added when it is sent.)
    assert_eq!(stale.header("cache-control"), None);
}

#[test]
fn images_are_cached_through_the_api_too() {
    let mut s = TestServer::new();
    let id = s.add_film("Alien");
    let work = common::json(&s.api(Method::Get, &format!("/works/{id}"), None, None));
    let copy = work["copies"][0]["id"].as_i64().unwrap();
    let uploaded = s.request(
        Method::Post,
        &format!("/api/v1/copies/{copy}/photos"),
        &[("Content-Type", "image/png")],
        PNG.to_vec(),
    );
    assert_eq!(uploaded.status, 201, "{}", text(&uploaded));
    let photo_id = common::json(&uploaded)["id"].as_i64().unwrap();
    let data = s.api(Method::Get, &format!("/photos/{photo_id}/data"), None, None);
    assert_eq!(data.status, 200);
    let cache: Vec<_> = [data.header("cache-control")]
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(cache, ["private, max-age=31536000, immutable"]);
    // JSON stays uncached.
    let meta = s.api(Method::Get, "/meta", None, None);
    assert_eq!(meta.header("cache-control"), Some("private, no-store"));
}

#[test]
fn long_lists_are_paged() {
    let mut s = TestServer::new();
    for n in 0..120 {
        s.add_film(&format!("Film {n:03}"));
    }
    let first = text(&s.get("/"));
    assert!(first.contains("120 titles in your inventory. Showing 1–50, page 1 of 3."));
    assert!(first.contains("Film 000") && first.contains("Film 049"));
    assert!(!first.contains("Film 050"));
    assert!(first.contains("<nav class=\"pagination\" aria-label=\"Result pages\">"));
    assert!(first.contains("href=\"/?page=2\" rel=\"next\""));
    assert!(!first.contains("rel=\"prev\""));

    let last = text(&s.get("/?page=3"));
    assert!(last.contains("Showing 101–120, page 3 of 3."));
    assert!(last.contains("Film 119"));
    assert!(last.contains("rel=\"prev\""));
    assert!(!last.contains("rel=\"next\""));
    assert!(last.contains("<title>Inventory (120 titles), page 3 of 3"));

    // Filters are kept in page links, and a page past the end shows the last.
    let filtered = text(&s.get("/?category=film_tv&q=film&page=99"));
    assert!(filtered.contains("page 3 of 3"));
    assert!(filtered.contains("href=\"/?category=film_tv&amp;q=film&amp;page=2\""));
}
