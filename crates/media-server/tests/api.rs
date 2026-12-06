//! The REST API, the OpenAPI document, and another server used as a data
//! source through the API.

mod common;

use common::{PNG, TestServer, json, text};
use media_core::store::{Scope, Settings};
use media_server::api::{ROUTES, route_matches};
use media_server::http::Method;
use serde_json::{Value, json};

fn token(s: &mut TestServer, scope: Scope) -> String {
    let secret = media_core::token::new_token();
    s.app
        .settings
        .create_token("test", scope, &media_core::token::hash_token(&secret))
        .unwrap();
    secret
}

fn film_body() -> Value {
    json!({
        "category": "film_tv",
        "title": "Blade Runner",
        "year": 1982,
        "creators": ["Ridley Scott"],
        "kind": "film",
        "copies": [
            { "format": "dvd", "condition": "good" },
            { "format": "uhd_blu_ray", "sdh_subtitles": true, "hdr": true }
        ]
    })
}

#[test]
fn meta_and_categories_describe_the_server() {
    let mut s = TestServer::new();
    let r = s.api(Method::Get, "/meta", None, None);
    assert_eq!(r.status, 200);
    let meta = json(&r);
    assert_eq!(meta["api_version"], 1);
    assert_eq!(meta["capabilities"]["cover_generation"], false);

    let cats = json(&s.api(Method::Get, "/categories", None, None));
    let keys: Vec<&str> = cats["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        keys,
        ["film_tv", "book", "graphic_novel", "video_game", "other"]
    );
    let film = &cats["items"][0];
    let format = film["copy_fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["key"] == "format")
        .unwrap();
    let formats: Vec<&str> = format["kind"]["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["value"].as_str().unwrap())
        .collect();
    assert!(
        formats.contains(&"dvd")
            && formats.contains(&"blu_ray")
            && formats.contains(&"uhd_blu_ray")
    );
}

#[test]
fn works_crud_with_versions() {
    let mut s = TestServer::new();
    let r = s.api(Method::Post, "/works", None, Some(film_body()));
    assert_eq!(r.status, 201, "{}", text(&r));
    let work = json(&r);
    let id = work["id"].as_i64().unwrap();
    assert_eq!(
        r.header("Location"),
        Some(format!("/api/v1/works/{id}").as_str())
    );
    assert_eq!(work["copies"].as_array().unwrap().len(), 2);
    assert_eq!(work["copies"][1]["details"]["sdh_subtitles"], true);
    let etag = r.header("ETag").unwrap().to_owned();

    let r = s.api(Method::Get, &format!("/works/{id}"), None, None);
    assert_eq!(r.header("ETag"), Some(etag.as_str()));

    // PATCH changes only what is sent.
    let r = s.api_with(
        Method::Patch,
        &format!("/works/{id}"),
        None,
        Some(json!({ "year": 1992 })),
        &[("If-Match", &etag)],
    );
    assert_eq!(r.status, 200, "{}", text(&r));
    let patched = json(&r);
    assert_eq!(patched["year"], 1992);
    assert_eq!(patched["title"], "Blade Runner");

    // The old ETag is now stale.
    let r = s.api_with(
        Method::Patch,
        &format!("/works/{id}"),
        None,
        Some(json!({ "year": 2007 })),
        &[("If-Match", &etag)],
    );
    assert_eq!(r.status, 412);
    assert_eq!(json(&r)["current_version"], patched["version"]);

    // Category cannot change; unknown fields are rejected.
    let r = s.api(
        Method::Patch,
        &format!("/works/{id}"),
        None,
        Some(json!({ "category": "book" })),
    );
    assert_eq!(r.status, 422);
    let r = s.api(
        Method::Patch,
        &format!("/works/{id}"),
        None,
        Some(json!({ "colour": "blue" })),
    );
    assert_eq!(r.status, 422);
    assert_eq!(r.header("Content-Type"), Some("application/problem+json"));

    let r = s.api(Method::Delete, &format!("/works/{id}"), None, None);
    assert_eq!(r.status, 204);
    assert_eq!(
        s.api(Method::Get, &format!("/works/{id}"), None, None)
            .status,
        404
    );
}

#[test]
fn validation_errors_name_each_field() {
    let mut s = TestServer::new();
    let r = s.api(
        Method::Post,
        "/works",
        None,
        Some(json!({ "category": "book", "title": "", "year": "soon", "copies": [{ "format": "cartridge" }] })),
    );
    assert_eq!(r.status, 422);
    let problem = json(&r);
    let fields: Vec<&str> = problem["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["field"].as_str().unwrap())
        .collect();
    assert!(fields.contains(&"title"), "{fields:?}");
    assert!(fields.contains(&"year"), "{fields:?}");
    assert!(fields.contains(&"copies[0].format"), "{fields:?}");

    assert_eq!(
        s.api(Method::Post, "/works", None, Some(json!([1, 2])))
            .status,
        400
    );
    let r = s.request(
        Method::Post,
        "/api/v1/works",
        &[("Content-Type", "text/plain")],
        b"title=x".to_vec(),
    );
    assert_eq!(r.status, 415);
}

#[test]
fn list_filters_and_pages() {
    let mut s = TestServer::new();
    for title in ["Alien", "Aliens", "Heat", "Ran", "Ikiru"] {
        let r = s.api(Method::Post, "/works", None, Some(json!({ "category": "film_tv", "title": title, "copies": [{ "format": "blu_ray" }] })));
        assert_eq!(r.status, 201);
    }
    s.api(Method::Post, "/works", None, Some(json!({ "category": "book", "title": "Dune", "copies": [{ "format": "ebook", "storefront": "kindle" }] })));

    let page = json(&s.api(Method::Get, "/works?category=film_tv&limit=2", None, None));
    assert_eq!(page["total"], 5);
    assert_eq!(page["items"].as_array().unwrap().len(), 2);
    assert_eq!(page["items"][0]["title"], "Alien");
    let cursor = page["next_cursor"].as_str().unwrap().to_owned();
    let page = json(&s.api(
        Method::Get,
        &format!("/works?category=film_tv&limit=2&cursor={cursor}"),
        None,
        None,
    ));
    assert_eq!(page["items"][0]["title"], "Heat");

    let page = json(&s.api(Method::Get, "/works?q=dnue", None, None));
    assert_eq!(page["items"][0]["title"], "Dune");
    let page = json(&s.api(Method::Get, "/works?ownership=digital", None, None));
    assert_eq!(page["total"], 1);
    assert_eq!(s.api(Method::Get, "/works?limit=0", None, None).status, 422);

    let facets = json(&s.api(Method::Get, "/facets?category=book", None, None));
    assert_eq!(facets["total"], 6);
    assert_eq!(facets["storefronts"][0]["value"], "kindle");
}

#[test]
fn copies_photos_and_covers() {
    let mut s = TestServer::with(|c| c.cover_generator = "passthrough".into());
    let id = json(&s.api(Method::Post, "/works", None, Some(film_body())))["id"]
        .as_i64()
        .unwrap();

    let r = s.api(
        Method::Post,
        &format!("/works/{id}/copies"),
        None,
        Some(json!({ "format": "digital_video", "storefront": "apple_tv" })),
    );
    assert_eq!(r.status, 201, "{}", text(&r));
    let copy_id = json(&r)["id"].as_i64().unwrap();
    let r = s.api(
        Method::Put,
        &format!("/copies/{copy_id}"),
        None,
        Some(json!({ "format": "digital_video", "storefront": "prime_video" })),
    );
    assert_eq!(json(&r)["storefront"], "prime_video");

    let r = s.request(
        Method::Post,
        &format!("/api/v1/copies/{copy_id}/photos?name=front.png&alt=Front%20cover"),
        &[("Content-Type", "image/png")],
        PNG.to_vec(),
    );
    assert_eq!(r.status, 201, "{}", text(&r));
    let photo = json(&r);
    assert_eq!(photo["alt_text"], "Front cover");
    let photo_id = photo["id"].as_i64().unwrap();
    let r = s.api(Method::Get, &format!("/photos/{photo_id}/data"), None, None);
    assert_eq!(r.body(), PNG);
    let r = s.request(
        Method::Post,
        &format!("/api/v1/copies/{copy_id}/photos"),
        &[],
        b"not an image".to_vec(),
    );
    assert_eq!(r.status, 415);

    let r = s.api(
        Method::Post,
        &format!("/photos/{photo_id}/generate-cover"),
        None,
        None,
    );
    assert_eq!(r.status, 201, "{}", text(&r));
    let cover = json(&r);
    assert_eq!(cover["status"], "pending");
    let cover_id = cover["id"].as_i64().unwrap();
    let r = s.api(
        Method::Patch,
        &format!("/covers/{cover_id}"),
        None,
        Some(json!({ "status": "accepted" })),
    );
    assert_eq!(json(&r)["status"], "accepted");
    assert_eq!(
        s.api(Method::Get, &format!("/covers/{cover_id}/data"), None, None)
            .body(),
        PNG
    );

    assert_eq!(
        s.api(Method::Delete, &format!("/photos/{photo_id}"), None, None)
            .status,
        204
    );
    assert_eq!(
        s.api(Method::Delete, &format!("/copies/{copy_id}"), None, None)
            .status,
        204
    );
}

#[test]
fn tokens_and_scopes() {
    let mut s = TestServer::with(|c| {
        c.auth = Some(media_server::auth::Credentials::new("me".into(), "pw".into()).unwrap());
    });
    let r = s.api(Method::Get, "/works", None, None);
    assert_eq!(r.status, 401);
    assert_eq!(
        s.api(Method::Get, "/works", Some("mit_wrong"), None).status,
        401
    );

    let read = token(&mut s, Scope::Read);
    let write = token(&mut s, Scope::ReadWrite);
    assert_eq!(s.api(Method::Get, "/works", Some(&read), None).status, 200);
    let r = s.api(Method::Post, "/works", Some(&read), Some(film_body()));
    assert_eq!(r.status, 403);
    assert_eq!(
        s.api(Method::Post, "/works", Some(&write), Some(film_body()))
            .status,
        201
    );
}

#[test]
fn cors_is_limited_to_listed_origins() {
    let mut s = TestServer::with(|c| c.cors_origins = vec!["https://app.example".into()]);
    let r = s.api_with(
        Method::Options,
        "/works",
        None,
        None,
        &[("Origin", "https://app.example")],
    );
    assert_eq!(r.status, 204);
    assert_eq!(
        r.header("Access-Control-Allow-Origin"),
        Some("https://app.example")
    );
    let r = s.api_with(
        Method::Get,
        "/works",
        None,
        None,
        &[("Origin", "https://evil.example")],
    );
    assert!(r.header("Access-Control-Allow-Origin").is_none());
    let r = s.api_with(
        Method::Post,
        "/works",
        None,
        Some(film_body()),
        &[("Origin", "https://evil.example")],
    );
    assert_eq!(r.status, 403);
    let r = s.api_with(
        Method::Post,
        "/works",
        None,
        Some(film_body()),
        &[("Origin", "https://app.example")],
    );
    assert_eq!(r.status, 201);
}

#[test]
fn every_documented_route_is_handled_and_documented() {
    let doc = media_server::api::openapi();
    let mut s = TestServer::new();
    let work = json(&s.api(Method::Post, "/works", None, Some(film_body())));
    let id = work["id"].as_i64().unwrap();
    for route in ROUTES {
        let op = &doc["paths"][route.path][route.method.to_ascii_lowercase()];
        assert!(
            op.is_object(),
            "{} {} missing from OpenAPI",
            route.method,
            route.path
        );
        let path = route.path.replace("{id}", &id.to_string());
        let method = match route.method {
            "GET" => Method::Get,
            "POST" => Method::Post,
            "PUT" => Method::Put,
            "PATCH" => Method::Patch,
            "DELETE" => continue,
            other => panic!("{other}"),
        };
        let r = s.api(method, &path, None, None);
        assert_ne!(r.status, 405, "{} {} not routed", route.method, route.path);
        if r.status == 404 {
            assert!(
                path.contains("photos")
                    || path.contains("covers")
                    || path.contains("integrations")
                    || path.contains("copies"),
                "{} {} gave 404",
                route.method,
                path
            );
        }
    }
    assert!(route_matches("/works/{id}", &["works", "3"]));
    assert!(!route_matches("/works/{id}", &["works"]));
    assert_eq!(s.api(Method::Put, "/meta", None, None).status, 405);
}

/// Needs outbound HTTP, so only with the `net` feature.
#[cfg(feature = "net")]
mod remote {
    use super::*;
    use common::TempDir;
    use media_core::model::{Category, CoverStatus};
    use media_core::store::remote::RemoteStore;
    use media_core::store::sqlite::SqliteStore;
    use media_core::store::{NewImage, Store};

    #[test]
    fn another_server_is_a_data_source() {
        // A real server on a socket, used through RemoteStore.
        let dir = TempDir::new();
        let config = media_server::Config::local(dir.0.clone());
        let server = media_server::run(config).unwrap();
        let mut remote = RemoteStore::connect(&server.url(), None).unwrap();

        let draft = film_body();
        let input = media_core::model::validate_work(
            Category::FilmTv,
            draft.as_object().unwrap(),
            "",
            false,
        )
        .unwrap();
        let copy = media_core::model::validate_copy(
            Category::FilmTv,
            draft["copies"][0].as_object().unwrap(),
            "",
            false,
        )
        .unwrap();
        let work = remote.create_work(&input, &[copy]).unwrap();
        let photo = remote
            .add_photo(
                work.copies[0].id,
                &NewImage {
                    alt_text: Some("Box"),
                    ..NewImage::new(PNG, media_core::photos::ImageKind::Png)
                },
            )
            .unwrap();
        assert_eq!(photo.alt_text.as_deref(), Some("Box"));
        let cover = remote
            .add_cover(
                work.id,
                &NewImage::new(PNG, media_core::photos::ImageKind::Png),
                &media_core::store::NewCover {
                    source: media_core::model::CoverSource::Upload,
                    source_photo_id: None,
                    generator: None,
                    status: CoverStatus::Pending,
                },
            )
            .unwrap();
        remote
            .set_cover_status(cover.id, CoverStatus::Accepted)
            .unwrap();

        // Stale versions are refused through the API too.
        let work = remote.get_work(work.id).unwrap().unwrap();
        let renamed = remote
            .update_work(work.id, &input, Some(work.version))
            .unwrap();
        assert!(matches!(
            remote.update_work(work.id, &input, Some(work.version)),
            Err(media_core::store::StoreError::Conflict { current_version }) if current_version == renamed.version
        ));

        // Migrate everything from the remote server into a local database.
        let local_dir = TempDir::new();
        let mut local = SqliteStore::open(&local_dir.0.join("media.sqlite3")).unwrap();
        let report = media_core::archive::migrate(&mut remote, &mut local, false).unwrap();
        assert_eq!(
            (report.works, report.copies, report.photos, report.covers),
            (1, 1, 1, 1)
        );
        let copied = local.list_works().unwrap();
        assert_eq!(copied[0].title, "Blade Runner");
        assert_eq!(
            copied[0].cover().map(|c| c.status),
            Some(CoverStatus::Accepted)
        );

        server.stop();
    }
}
