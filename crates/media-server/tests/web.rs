//! The HTML interface, driven like a browser with JavaScript off: plain
//! links and form posts only.

mod common;

use common::{PNG, TestServer, location_id, text};
use media_server::http::Method;

fn assert_no_script(body: &str) {
    assert!(!body.contains("<script"), "pages must not use JavaScript");
}

#[test]
fn empty_inventory_renders_without_scripts() {
    let mut s = TestServer::new();
    let r = s.get("/");
    assert_eq!(r.status, 200);
    let body = text(&r);
    assert_no_script(&body);
    assert!(body.contains("<html lang=\"en\">"));
    assert!(body.contains("Skip to main content"));
    let mut raw = Vec::new();
    r.write_to(&mut raw, false).unwrap();
    let head = String::from_utf8(raw).unwrap();
    assert!(
        head.contains("Content-Security-Policy: default-src 'none'"),
        "{head}"
    );
}

#[test]
fn every_static_page_renders() {
    let mut s = TestServer::new();
    for path in [
        "/",
        "/works/new",
        "/works/new?category=book",
        "/works/new?category=video_game",
        "/settings",
        "/accessibility",
        "/api",
    ] {
        let r = s.get(path);
        assert_eq!(r.status, 200, "{path}");
        let body = text(&r);
        assert_no_script(&body);
        assert!(body.contains("<h1"), "{path} has a heading");
        assert!(
            body.contains("<main id=\"main\""),
            "{path} has a main landmark"
        );
    }
    assert_eq!(s.get("/static/style.css").status, 200);
    assert_eq!(s.get("/nope").status, 404);
}

#[test]
fn unknown_category_asks_again() {
    let mut s = TestServer::new();
    let r = s.get("/works/new?category=vinyl");
    assert_eq!(r.status, 422);
    assert!(text(&r).contains("error-summary"));
}

#[test]
fn add_film_with_two_formats_then_edit_and_delete() {
    let mut s = TestServer::new();
    let id = s.add_film("Blade Runner");

    let r = s.get(&format!("/works/{id}?notice=created"));
    assert_eq!(r.status, 200);
    let body = text(&r);
    assert!(body.contains("Blade Runner"));
    assert!(body.contains("Title added."));
    assert!(body.contains("role=\"status\""));
    assert_no_script(&body);

    // A second format of the same title.
    let r = s.post(
        &format!("/works/{id}/copies"),
        &[("format", "uhd_blu_ray"), ("discs", "2")],
    );
    assert_eq!(r.status, 303, "{}", text(&r));
    let work = s.app.store.get_work(id).unwrap().unwrap();
    assert_eq!(work.copies.len(), 2);
    assert_eq!(work.copies[1].value("discs"), Some(2.into()));

    // The format filter finds it.
    let r = s.get("/?category=film_tv&format=uhd_blu_ray");
    assert!(text(&r).contains("Blade Runner"));

    // Typo-tolerant search.
    let r = s.get("/?q=blade+runer");
    assert!(text(&r).contains("Blade Runner"));

    // Edit keeps fields not on the form and bumps the version.
    let r = s.get(&format!("/works/{id}/edit"));
    assert_eq!(r.status, 200);
    let r = s.post(
        &format!("/works/{id}"),
        &[
            ("title", "Blade Runner: The Final Cut"),
            ("year", "2007"),
            ("version", &work.version.to_string()),
        ],
    );
    assert_eq!(r.status, 303, "{}", text(&r));
    let updated = s.app.store.get_work(id).unwrap().unwrap();
    assert_eq!(updated.title, "Blade Runner: The Final Cut");
    assert_eq!(updated.copies.len(), 2);

    // Saving with the old version is refused, keeping the typed values.
    let r = s.post(
        &format!("/works/{id}"),
        &[
            ("title", "Stale edit"),
            ("version", &work.version.to_string()),
        ],
    );
    assert_eq!(r.status, 422);
    let body = text(&r);
    assert!(body.contains("Someone else changed this title"));
    assert!(body.contains("Stale edit"));

    // Delete asks first, then deletes.
    assert_eq!(s.get(&format!("/works/{id}/delete")).status, 200);
    let r = s.post(&format!("/works/{id}/delete"), &[]);
    assert_eq!(r.status, 303);
    assert!(s.app.store.get_work(id).unwrap().is_none());
}

#[test]
fn validation_errors_are_listed_and_linked() {
    let mut s = TestServer::new();
    let r = s.post(
        "/works",
        &[
            ("category", "book"),
            ("title", ""),
            ("year", "nineteen"),
            ("copy_format", "dvd"),
        ],
    );
    assert_eq!(r.status, 422);
    let body = text(&r);
    assert!(body.contains("There is a problem"));
    assert!(body.contains("href=\"#title\""));
    assert!(body.contains("href=\"#year\""));
    assert!(body.contains("href=\"#copy_format\""));
    assert!(body.contains("aria-invalid=\"true\""));
    // What was typed is kept.
    assert!(body.contains("nineteen"));
}

#[test]
fn games_keep_platform_and_storefront() {
    let mut s = TestServer::new();
    let r = s.post(
        "/works",
        &[
            ("category", "video_game"),
            ("title", "Hades"),
            ("copy_format", "digital_game"),
            ("copy_storefront", "steam"),
            ("copy_platform", "PC (Windows)"),
        ],
    );
    assert_eq!(r.status, 303, "{}", text(&r));
    let id = location_id(&r);
    let work = s.app.store.get_work(id).unwrap().unwrap();
    assert_eq!(work.copies[0].storefront.as_deref(), Some("steam"));
    let r = s.get("/?category=video_game&storefront=steam");
    assert!(text(&r).contains("Hades"));
    let r = s.get("/?category=video_game&ownership=physical");
    assert!(!text(&r).contains("Hades"));
}

#[test]
fn photos_upload_describe_and_delete() {
    let mut s = TestServer::new();
    let id = s.add_film("Alien");
    let copy_id = s.app.store.get_work(id).unwrap().unwrap().copies[0].id;

    let r = s.post_multipart(
        &format!("/copies/{copy_id}/photos"),
        &[],
        &[("photos", "front.png", PNG)],
    );
    assert_eq!(r.status, 303, "{}", text(&r));
    let photo_id = s.app.store.get_copy(copy_id).unwrap().unwrap().photos[0].id;

    let r = s.get(&format!("/photos/{photo_id}"));
    assert_eq!(r.status, 200);
    assert_eq!(r.header("Content-Type"), Some("image/png"));

    // Not an image.
    let r = s.post_multipart(
        &format!("/copies/{copy_id}/photos"),
        &[],
        &[("photos", "notes.txt", b"hello")],
    );
    assert_eq!(r.status, 422);
    assert!(text(&r).contains("Not a supported image: notes.txt"));

    let r = s.post(
        &format!("/photos/{photo_id}/alt"),
        &[("alt_text", "Front of the steelbook")],
    );
    assert_eq!(r.status, 303);
    assert!(text(&s.get(&format!("/works/{id}"))).contains("Front of the steelbook"));

    let r = s.post(&format!("/photos/{photo_id}/delete"), &[]);
    assert_eq!(r.status, 303);
    assert_eq!(s.get(&format!("/photos/{photo_id}")).status, 404);
}

#[test]
fn cover_generation_is_hidden_without_a_generator() {
    let mut s = TestServer::new();
    let id = s.add_film("Alien");
    let copy_id = s.app.store.get_work(id).unwrap().unwrap().copies[0].id;
    s.post_multipart(
        &format!("/copies/{copy_id}/photos"),
        &[],
        &[("photos", "front.png", PNG)],
    );
    let body = text(&s.get(&format!("/works/{id}")));
    assert!(!body.contains("Make a cover"));
    let photo_id = s.app.store.get_copy(copy_id).unwrap().unwrap().photos[0].id;
    assert_eq!(
        s.post(&format!("/photos/{photo_id}/cover"), &[]).status,
        404
    );
}

#[test]
fn generated_cover_is_reviewed_before_use() {
    let mut s = TestServer::with(|c| c.cover_generator = "passthrough".into());
    let id = s.add_film("Alien");
    let copy_id = s.app.store.get_work(id).unwrap().unwrap().copies[0].id;
    s.post_multipart(
        &format!("/copies/{copy_id}/photos"),
        &[],
        &[("photos", "front.png", PNG)],
    );
    let photo_id = s.app.store.get_copy(copy_id).unwrap().unwrap().photos[0].id;
    assert!(text(&s.get(&format!("/works/{id}"))).contains("Make a cover"));

    let r = s.post(&format!("/photos/{photo_id}/cover"), &[]);
    assert_eq!(r.status, 303, "{}", text(&r));
    let cover_id = location_id(&r);
    // Pending covers are not shown as the title's cover.
    assert!(s.app.store.get_work(id).unwrap().unwrap().cover().is_none());

    let r = s.get(&format!("/covers/{cover_id}/review"));
    assert_eq!(r.status, 200);
    assert_no_script(&text(&r));

    let r = s.post(
        &format!("/covers/{cover_id}/status"),
        &[("status", "accepted")],
    );
    assert_eq!(r.status, 303);
    assert_eq!(
        s.app
            .store
            .get_work(id)
            .unwrap()
            .unwrap()
            .cover()
            .unwrap()
            .id,
        cover_id
    );
    assert_eq!(s.get(&format!("/covers/{cover_id}")).status, 200);
}

#[test]
fn cover_upload_is_accepted_directly() {
    let mut s = TestServer::new();
    let id = s.add_film("Alien");
    let r = s.post_multipart(
        &format!("/works/{id}/covers"),
        &[],
        &[("cover", "cover.png", PNG)],
    );
    assert_eq!(r.status, 303, "{}", text(&r));
    assert!(s.app.store.get_work(id).unwrap().unwrap().cover().is_some());
}

#[test]
fn old_item_addresses_redirect() {
    let mut s = TestServer::new();
    let r = s.get("/items/7");
    assert_eq!(r.status, 301);
    assert_eq!(r.header("Location"), Some("/works/7"));
}

#[test]
fn cross_site_posts_are_blocked() {
    let mut s = TestServer::new();
    let r = s.request(
        Method::Post,
        "/works",
        &[
            ("Content-Type", "application/x-www-form-urlencoded"),
            ("Origin", "https://evil.example"),
        ],
        b"category=book&title=x&copy_format=paperback".to_vec(),
    );
    assert_eq!(r.status, 403);
    assert!(s.app.store.list_works().unwrap().is_empty());
}

#[test]
fn basic_auth_protects_everything_but_health() {
    let mut s = TestServer::with(|c| {
        c.auth = Some(media_server::auth::Credentials::new("me".into(), "secret".into()).unwrap());
    });
    assert_eq!(s.get("/health").status, 200);
    let r = s.get("/");
    assert_eq!(r.status, 401);
    assert!(r.header("WWW-Authenticate").unwrap().starts_with("Basic"));
    // "me:secret"
    let r = s.request(
        Method::Get,
        "/",
        &[("Authorization", "Basic bWU6c2VjcmV0")],
        Vec::new(),
    );
    assert_eq!(r.status, 200);
}

#[test]
fn desktop_launch_secret_sets_a_cookie() {
    let mut s = TestServer::with(|c| c.launch_secret = Some("launch-abc".into()));
    assert_eq!(s.get("/").status, 401);
    assert_eq!(s.get("/?launch=wrong").status, 401);
    let r = s.get("/?launch=launch-abc");
    assert_eq!(r.status, 303);
    let cookie = r.header("Set-Cookie").unwrap();
    assert!(cookie.contains("HttpOnly"));
    let r = s.request(
        Method::Get,
        "/",
        &[("Cookie", "media_launch=launch-abc")],
        Vec::new(),
    );
    assert_eq!(r.status, 200);
}

#[test]
fn export_import_round_trip_through_settings() {
    let mut s = TestServer::new();
    let id = s.add_film("Heat");
    let copy_id = s.app.store.get_work(id).unwrap().unwrap().copies[0].id;
    s.post_multipart(
        &format!("/copies/{copy_id}/photos"),
        &[],
        &[("photos", "front.png", PNG)],
    );

    let r = s.get("/export");
    assert_eq!(r.status, 200);
    assert_eq!(r.header("Content-Type"), Some("application/x-tar"));
    let archive = r.body().to_vec();

    let r = s.get("/export.csv?category=film_tv");
    assert_eq!(r.status, 200);
    assert!(text(&r).contains("Heat"));

    let mut other = TestServer::new();
    let r = other.post_multipart(
        "/import",
        &[("mode", "merge")],
        &[("archive", "backup.tar", &archive)],
    );
    assert_eq!(r.status, 200, "{}", text(&r));
    let works = other.app.store.list_works().unwrap();
    assert_eq!(works.len(), 1);
    assert_eq!(works[0].title, "Heat");
    assert_eq!(works[0].photo_count(), 1);

    let r = other.post_multipart(
        "/import",
        &[],
        &[("archive", "junk.tar", b"not a tar file")],
    );
    assert_eq!(r.status, 422);
}

#[test]
fn tokens_are_shown_once_and_can_be_revoked() {
    let mut s = TestServer::new();
    let r = s.post(
        "/settings/tokens",
        &[("token_name", "Phone"), ("scope", "read")],
    );
    assert_eq!(r.status, 200);
    assert_eq!(r.header("Cache-Control"), Some("no-store"));
    let body = text(&r);
    let start = body.find("mit_").expect("token shown");
    let token: String = body[start..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();

    assert_eq!(s.api(Method::Get, "/works", Some(&token), None).status, 200);
    let settings = text(&s.get("/settings"));
    assert!(settings.contains("Phone"));
    assert!(
        !settings.contains(&token),
        "the secret is never shown again"
    );

    let id = s.app.settings_tokens_first_id();
    let r = s.post(&format!("/settings/tokens/{id}/revoke"), &[]);
    assert_eq!(r.status, 303);
    assert_eq!(s.api(Method::Get, "/works", Some(&token), None).status, 401);

    let r = s.post(
        "/settings/tokens",
        &[("token_name", ""), ("scope", "admin")],
    );
    assert_eq!(r.status, 422);
}

trait FirstToken {
    fn settings_tokens_first_id(&mut self) -> i64;
}

impl FirstToken for media_server::App {
    fn settings_tokens_first_id(&mut self) -> i64 {
        use media_core::store::Settings;
        self.settings.list_tokens().unwrap()[0].id
    }
}

#[test]
fn package_contents_show_the_right_season_fields() {
    use media_core::model::Category;
    let mut s = TestServer::new();
    // Every choice that shows other fields has a stylesheet rule for it.
    let css = text(&s.get("/static/style.css"));
    for category in Category::ALL {
        for spec in category.work_fields().iter().chain(category.copy_fields()) {
            for value in spec.depends_values {
                let rule = format!(
                    "option[value=\"{value}\"]:checked) .conditional[data-choice-values~=\"{value}\"]"
                );
                assert!(css.contains(&rule), "no rule for {} = {value}", spec.key);
            }
        }
    }
    let page = text(&s.get("/works/new?category=film_tv"));
    assert!(page.contains("id=\"copy_contents\""));
    assert!(
        page.contains(
            "data-choice-field=\"copy_contents\" data-choice-values=\"season season_part\""
        )
    );
    // Physical discs have a barcode field again, filled in by autofill.
    assert!(page.contains("id=\"copy_identifier\""));
    // The title no longer has a season of its own.
    assert!(!page.contains("id=\"season\""));

    // Scooby-Doo: season 1 in two parts, then season 2.
    let r = s.post(
        "/works",
        &[
            ("category", "film_tv"),
            ("title", "Scooby-Doo! Mystery Incorporated"),
            ("kind", "tv_series"),
            ("copy_format", "blu_ray"),
            ("copy_contents", "season_part"),
            ("copy_season", "1"),
            ("copy_part", "1"),
            ("copy_parts", "2"),
            ("copy_identifier", "883929452829"),
            // Belongs to "Several seasons", so it is dropped.
            ("copy_season_to", "9"),
        ],
    );
    assert_eq!(r.status, 303, "{}", text(&r));
    let id = location_id(&r);
    let r = s.post(
        &format!("/works/{id}/copies"),
        &[
            ("format", "blu_ray"),
            ("contents", "seasons"),
            ("season_from", "2"),
            ("season_to", "2"),
        ],
    );
    assert_eq!(r.status, 303, "{}", text(&r));
    let page = text(&s.get(&format!("/works/{id}")));
    assert!(page.contains("Blu-ray · Season 1, part 1 of 2"), "{page}");
    assert!(page.contains("Blu-ray · Season 2"));
    let work = s.app.store.get_work(id).unwrap().unwrap();
    assert!(!work.copies[0].details.contains_key("season_to"));
    assert_eq!(work.copies[0].identifier.as_deref(), Some("883929452829"));

    // Search finds a package by what it holds.
    let page = text(&s.get("/?q=season+2"));
    assert!(page.contains("Scooby-Doo! Mystery Incorporated"));
}
