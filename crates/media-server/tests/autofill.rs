//! Photo autofill on the add form and through the API, with a fake reader
//! (no network).

mod common;

use std::sync::{Arc, Mutex};

use common::{PNG, TestServer, json, location_id, text};
use media_core::autofill::{Autofill, PhotoReader, ScanPhoto, Side};
use media_core::isbn::BookLookup;
use media_core::model::{Category, CoverSource, CoverStatus, Draft};
use media_core::store::{Scope, Settings};
use media_server::http::Method;
use serde_json::{Value, json};

/// Answers with a fixed reading and remembers which sides it was shown.
struct FakeReader {
    answer: Result<Value, String>,
    seen: Arc<Mutex<Vec<Side>>>,
}

impl PhotoReader for FakeReader {
    fn describe(&self) -> String {
        "fake".into()
    }

    fn read(&self, _: Category, photos: &[ScanPhoto]) -> Result<Value, String> {
        self.seen
            .lock()
            .unwrap()
            .extend(photos.iter().map(|p| p.side));
        self.answer.clone()
    }
}

struct FakeLibrary;

impl BookLookup for FakeLibrary {
    fn name(&self) -> &'static str {
        "Open Library"
    }

    fn lookup(&self, _: &str, _: Category) -> Option<Draft> {
        let mut d = Draft::new();
        d.insert("title".into(), json!("The Fellowship of the Ring"));
        Some(d)
    }
}

fn server(answer: Result<Value, String>) -> (TestServer, Arc<Mutex<Vec<Side>>>) {
    let mut s = TestServer::new();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let reader = FakeReader {
        answer,
        seen: Arc::clone(&seen),
    };
    s.app.autofill = Some(Arc::new(Autofill::new(
        Arc::new(reader),
        Some(Arc::new(FakeLibrary)),
    )));
    (s, seen)
}

fn book_reading() -> Value {
    json!({
        "work": {"title": "FELLOWSHIP", "creators": ["J.R.R. Tolkien"], "publisher": "HarperCollins"},
        "copy": {"format": "paperback"},
        "barcode": "9780261102354"
    })
}

fn pending_files(s: &TestServer) -> Vec<String> {
    std::fs::read_dir(s.dir.0.join("pending"))
        .map(|d| {
            d.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// The values of the hidden `pending_photo` inputs on a page.
fn pending_inputs(page: &str) -> Vec<String> {
    page.split("name=\"pending_photo\" value=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .map(str::to_owned)
        .collect()
}

#[test]
fn scan_section_hidden_without_autofill() {
    let mut s = TestServer::new();
    let page = text(&s.get("/works/new?category=book"));
    assert!(!page.contains("Fill in from photos"));
    assert!(page.contains("name=\"photos\""));
    // Posting a scan anyway goes back to the plain form.
    let r = s.post_multipart("/works/new/scan", &[("category", "book")], &[]);
    assert_eq!(r.status, 303);
}

#[test]
fn scan_fills_in_the_form_and_keeps_photos() {
    let (mut s, seen) = server(Ok(book_reading()));
    let page = text(&s.get("/works/new?category=book"));
    assert!(page.contains("action=\"/works/new/scan\""));
    assert!(page.contains("id=\"scan_spine\""));
    // Photos are asked for once, at the top.
    assert!(!page.contains("name=\"photos\""));
    assert!(!page.contains("name=\"camera\""));

    let r = s.post_multipart(
        "/works/new/scan",
        &[("category", "book")],
        &[
            ("scan_front", "front.png", PNG),
            ("scan_back", "back.png", PNG),
        ],
    );
    let page = text(&r);
    assert_eq!(r.status, 200, "{page}");
    assert_eq!(*seen.lock().unwrap(), vec![Side::Front, Side::Back]);
    // Open Library's title wins; the rest comes from the photos.
    assert!(
        page.contains("value=\"The Fellowship of the Ring\""),
        "{page}"
    );
    assert!(page.contains("value=\"J.R.R. Tolkien\""));
    assert!(page.contains("value=\"9780261102354\""));
    assert!(page.contains("role=\"status\""));
    assert!(page.contains("Check every field before adding."));
    assert!(page.contains("looked up on Open Library"));
    assert!(page.contains("Save the 2 photos"));
    assert!(page.contains("and use the front as the cover"));

    let pending = pending_inputs(&page);
    assert_eq!(pending.len(), 2);
    let front = format!("name=\"pending_front\" value=\"{}\"", pending[0]);
    assert!(page.contains(&front), "{page}");
    assert_eq!(pending_files(&s).len(), 2);

    // Adding the title attaches the scan photos and clears them.
    let mut fields = vec![
        ("category", "book"),
        ("title", "The Fellowship of the Ring"),
        ("copy_format", "paperback"),
        ("keep_scan_photos", "yes"),
        ("pending_front", &pending[0]),
    ];
    for name in &pending {
        fields.push(("pending_photo", name));
    }
    let r = s.post_multipart("/works", &fields, &[]);
    assert_eq!(r.status, 303, "{}", text(&r));
    assert!(
        r.header("location")
            .unwrap()
            .ends_with("notice=created-photo-cover")
    );
    let work = s.app.store.get_work(location_id(&r)).unwrap().unwrap();
    let copy = s.app.store.get_copy(work.copies[0].id).unwrap().unwrap();
    assert_eq!(copy.photos.len(), 2);
    assert!(pending_files(&s).is_empty());
    // The front photo is the title's cover straight away.
    let front = &copy.photos[0];
    assert_eq!(
        front.alt_text.as_deref(),
        Some("Front cover of The Fellowship of the Ring")
    );
    let cover = work.cover().expect("front photo is the cover");
    assert_eq!(cover.status, CoverStatus::Accepted);
    assert_eq!(cover.source, CoverSource::Upload);
    assert_eq!(cover.source_photo_id, Some(front.id));
}

#[test]
fn front_photo_cover_and_online_cover_together() {
    struct Found;
    impl media_core::cover_lookup::CoverLookup for Found {
        fn covers(&self, _: Category) -> bool {
            true
        }
        fn find(
            &self,
            _: &media_core::model::Work,
        ) -> Result<Option<media_core::cover_lookup::FoundCover>, String> {
            // A different image from the front photo.
            let mut data = PNG.to_vec();
            data.extend_from_slice(b"online");
            Ok(Some(media_core::cover_lookup::FoundCover {
                data,
                kind: media_core::photos::ImageKind::Png,
                source: "Open Library",
            }))
        }
    }
    let (mut s, _) = server(Ok(book_reading()));
    s.app.cover_lookup = Some(Arc::new(Found));
    let page = text(&s.post_multipart(
        "/works/new/scan",
        &[("category", "book")],
        &[("scan_front", "front.png", PNG)],
    ));
    let pending = pending_inputs(&page);
    let r = s.post_multipart(
        "/works",
        &[
            ("category", "book"),
            ("title", "Emma"),
            ("copy_format", "paperback"),
            ("keep_scan_photos", "yes"),
            ("pending_front", &pending[0]),
            ("pending_photo", &pending[0]),
        ],
        &[],
    );
    let to = r.header("location").unwrap().to_owned();
    assert!(to.ends_with("notice=created-photo-cover-found"), "{to}");
    let work = s.app.store.get_work(location_id(&r)).unwrap().unwrap();
    assert_eq!(work.cover().unwrap().source, CoverSource::Upload);
    let online: Vec<_> = work
        .covers
        .iter()
        .filter(|c| c.status == CoverStatus::Pending)
        .collect();
    assert_eq!(online.len(), 1);
    assert_eq!(online[0].generator.as_deref(), Some("Open Library"));
    let page = text(&s.get(&format!(
        "/works/{}?notice=created-photo-cover-found",
        work.id
    )));
    assert!(page.contains("Your photo of the front is its cover."));
}

#[test]
fn unticking_drops_the_scan_photos() {
    let (mut s, _) = server(Ok(book_reading()));
    let page = text(&s.post_multipart(
        "/works/new/scan",
        &[("category", "book")],
        &[("scan_front", "front.png", PNG)],
    ));
    let pending = pending_inputs(&page);
    let r = s.post_multipart(
        "/works",
        &[
            ("category", "book"),
            ("title", "A book"),
            ("copy_format", "paperback"),
            ("pending_front", &pending[0]),
            ("pending_photo", &pending[0]),
        ],
        &[],
    );
    assert_eq!(r.status, 303);
    let work = s.app.store.get_work(location_id(&r)).unwrap().unwrap();
    let copy = s.app.store.get_copy(work.copies[0].id).unwrap().unwrap();
    assert!(copy.photos.is_empty());
    // Not kept, so not the cover either.
    assert!(work.covers.is_empty());
    assert!(pending_files(&s).is_empty());
}

#[test]
fn form_errors_keep_the_scan_photos() {
    let (mut s, _) = server(Ok(book_reading()));
    let page = text(&s.post_multipart(
        "/works/new/scan",
        &[("category", "book")],
        &[("scan_front", "front.png", PNG)],
    ));
    let pending = pending_inputs(&page);
    // No title: the form comes back with the photo still listed.
    let r = s.post_multipart(
        "/works",
        &[
            ("category", "book"),
            ("copy_format", "paperback"),
            ("keep_scan_photos", "yes"),
            ("pending_photo", &pending[0]),
        ],
        &[],
    );
    assert_eq!(r.status, 422);
    let page = text(&r);
    assert_eq!(pending_inputs(&page), pending);
    assert!(page.contains("Save the photo from"));
    assert_eq!(pending_files(&s).len(), 1);
}

#[test]
fn scan_errors_are_shown_and_photos_kept() {
    let (mut s, _) = server(Err("the AI declined to read these photos".into()));
    let r = s.post_multipart(
        "/works/new/scan",
        &[("category", "film_tv")],
        &[("scan_front", "front.png", PNG)],
    );
    assert_eq!(r.status, 422);
    let page = text(&r);
    assert!(page.contains("There is a problem"));
    assert!(page.contains("href=\"#scan_front\""));
    assert!(page.contains("The AI declined to read these photos."));
    assert!(page.contains("aria-invalid=\"true\""));
    assert_eq!(pending_inputs(&page).len(), 1);
    // Scan errors do not ask for the main form's photos again.
    assert!(!page.contains("need to be selected again"));
}

#[test]
fn scan_needs_a_photo_and_rejects_non_images() {
    let (mut s, seen) = server(Ok(book_reading()));
    let r = s.post_multipart("/works/new/scan", &[("category", "book")], &[]);
    assert_eq!(r.status, 422);
    assert!(text(&r).contains("Take or choose a photo"));
    let r = s.post_multipart(
        "/works/new/scan",
        &[("category", "book")],
        &[("scan_front", "notes.txt", b"hello")],
    );
    assert_eq!(r.status, 422);
    assert!(text(&r).contains("Not a supported image"));
    assert!(seen.lock().unwrap().is_empty());
    assert!(pending_files(&s).is_empty());
}

#[test]
fn pending_names_cannot_escape_the_folder() {
    let (mut s, _) = server(Ok(book_reading()));
    std::fs::write(s.dir.0.join("secret.png"), PNG).unwrap();
    let r = s.post_multipart(
        "/works",
        &[
            ("category", "book"),
            ("title", "A book"),
            ("copy_format", "paperback"),
            ("keep_scan_photos", "yes"),
            ("pending_photo", "../secret.png"),
            ("pending_photo", "..%2Fsecret.png"),
        ],
        &[],
    );
    assert_eq!(r.status, 303);
    let work = s.app.store.get_work(location_id(&r)).unwrap().unwrap();
    let copy = s.app.store.get_copy(work.copies[0].id).unwrap().unwrap();
    assert!(copy.photos.is_empty());
    assert!(work.covers.is_empty());
    assert!(s.dir.0.join("secret.png").exists());
}

fn api_scan(
    s: &mut TestServer,
    token: &str,
    files: &[(&str, &[u8])],
) -> media_server::http::Response {
    let boundary = "----api-test";
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"category\"\r\n\r\nbook\r\n"
    )
    .into_bytes();
    for (name, data) in files {
        body.extend_from_slice(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{name}.png\"\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(data);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let auth = format!("Bearer {token}");
    let content_type = format!("multipart/form-data; boundary={boundary}");
    s.request(
        Method::Post,
        "/api/v1/autofill",
        &[("Authorization", &auth), ("Content-Type", &content_type)],
        body,
    )
}

fn token(s: &mut TestServer, scope: Scope) -> String {
    let secret = media_core::token::new_token();
    s.app
        .settings
        .create_token("test", scope, &media_core::token::hash_token(&secret))
        .unwrap();
    secret
}

#[test]
fn api_suggests_without_saving() {
    let (mut s, _) = server(Ok(book_reading()));
    let t = token(&mut s, Scope::ReadWrite);
    let r = api_scan(&mut s, &t, &[("spine", PNG)]);
    assert_eq!(r.status, 200, "{}", text(&r));
    let body = json(&r);
    assert_eq!(body["work"]["title"], "The Fellowship of the Ring");
    assert_eq!(body["sources"]["title"], "open_library");
    assert_eq!(body["sources"]["copy_identifier"], "photos");
    assert_eq!(body["copy"]["format"], "paperback");
    assert!(s.app.store.list_works().unwrap().is_empty());

    let r = api_scan(&mut s, &t, &[]);
    assert_eq!(r.status, 422);

    let read_only = token(&mut s, Scope::Read);
    assert_eq!(api_scan(&mut s, &read_only, &[("front", PNG)]).status, 403);
}

#[test]
fn api_without_autofill_is_501() {
    let mut s = TestServer::new();
    let t = token(&mut s, Scope::ReadWrite);
    assert_eq!(api_scan(&mut s, &t, &[("front", PNG)]).status, 501);
}
