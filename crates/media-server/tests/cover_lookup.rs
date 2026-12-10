//! Proposing official cover art online, with a fake lookup (no network).

mod common;

use std::sync::{Arc, Mutex};

use common::{PNG, TestServer, location_id, text};
use media_core::cover_lookup::{CoverLookup, FoundCover};
use media_core::model::{Category, CoverSource, CoverStatus, Work};
use media_core::photos::ImageKind;

/// Finds a cover for books only, or fails; remembers the titles asked for.
struct FakeLookup {
    fail: bool,
    asked: Arc<Mutex<Vec<String>>>,
}

impl CoverLookup for FakeLookup {
    fn covers(&self, category: Category) -> bool {
        matches!(category, Category::Book | Category::FilmTv)
    }

    fn find(&self, work: &Work) -> Result<Option<FoundCover>, String> {
        self.asked.lock().unwrap().push(work.title.clone());
        if self.fail {
            return Err("offline".into());
        }
        Ok((work.category == Category::Book).then(|| FoundCover {
            data: PNG.to_vec(),
            kind: ImageKind::Png,
            source: "Open Library",
        }))
    }
}

fn server(fail: bool) -> (TestServer, Arc<Mutex<Vec<String>>>) {
    let mut s = TestServer::new();
    let asked = Arc::new(Mutex::new(Vec::new()));
    s.app.cover_lookup = Some(Arc::new(FakeLookup {
        fail,
        asked: Arc::clone(&asked),
    }));
    (s, asked)
}

fn add(s: &mut TestServer, category: &str, title: &str, format: &str) -> (i64, String) {
    let r = s.post(
        "/works",
        &[
            ("category", category),
            ("title", title),
            ("copy_format", format),
        ],
    );
    assert_eq!(r.status, 303, "{}", text(&r));
    let to = r.header("location").unwrap().to_owned();
    (location_id(&r), to)
}

#[test]
fn new_titles_get_a_pending_cover() {
    let (mut s, asked) = server(false);
    let (id, to) = add(&mut s, "book", "The Hobbit", "paperback");
    assert!(to.ends_with("notice=cover-found"), "{to}");
    let work = s.app.store.get_work(id).unwrap().unwrap();
    assert_eq!(work.covers.len(), 1);
    let cover = &work.covers[0];
    assert_eq!(cover.status, CoverStatus::Pending);
    assert_eq!(cover.source, CoverSource::Integration);
    assert_eq!(cover.generator.as_deref(), Some("Open Library"));
    // Pending, so not shown as the cover yet.
    assert!(work.cover().is_none());

    let page = text(&s.get(&format!("/works/{id}?notice=cover-found")));
    assert!(page.contains("A cover was found online"));
    assert!(page.contains("Review cover from Open Library, found on"));
    assert!(page.contains("Find a cover online"));
    let review = text(&s.get(&format!("/covers/{}/review", cover.id)));
    assert!(review.contains("Found on Open Library."));
    assert_eq!(*asked.lock().unwrap(), ["The Hobbit"]);
}

#[test]
fn nothing_found_or_offline_still_adds_the_title() {
    let (mut s, _) = server(false);
    let (id, to) = add(&mut s, "film_tv", "Alien", "dvd");
    assert!(to.ends_with("notice=created"), "{to}");
    assert!(s.app.store.get_work(id).unwrap().unwrap().covers.is_empty());

    let (mut s, _) = server(true);
    let (id, to) = add(&mut s, "book", "Dune", "paperback");
    assert!(to.ends_with("notice=created"), "{to}");
    assert!(s.app.store.get_work(id).unwrap().unwrap().covers.is_empty());
}

#[test]
fn find_button_on_the_title_page() {
    let (mut s, asked) = server(false);
    // Games are not covered, so no button and no lookup.
    let (game, _) = add(&mut s, "video_game", "Halo", "disc");
    assert!(!text(&s.get(&format!("/works/{game}"))).contains("Find a cover online"));
    assert_eq!(
        s.post(&format!("/works/{game}/covers/find"), &[]).status,
        303
    );
    assert!(asked.lock().unwrap().is_empty());

    let (film, _) = add(&mut s, "film_tv", "Alien", "dvd");
    let r = s.post(&format!("/works/{film}/covers/find"), &[]);
    assert!(
        r.header("location")
            .unwrap()
            .contains("notice=cover-not-found")
    );

    // Asking again finds the same image, so nothing is added.
    let (book, _) = add(&mut s, "book", "Emma", "paperback");
    let notice = |r: &media_server::http::Response| r.header("location").unwrap().to_owned();
    let r = s.post(&format!("/works/{book}/covers/find"), &[]);
    assert!(notice(&r).contains("notice=cover-already-have"));
    assert_eq!(s.app.store.get_work(book).unwrap().unwrap().covers.len(), 1);
    let page = text(&s.get(&format!("/works/{book}?notice=cover-already-have")));
    assert!(page.contains("already one of this title"));

    // A rejected cover counts too: it is not offered again.
    let cover = s.app.store.get_work(book).unwrap().unwrap().covers[0].id;
    s.post(
        &format!("/covers/{cover}/status"),
        &[("status", "rejected")],
    );
    let r = s.post(&format!("/works/{book}/covers/find"), &[]);
    assert!(notice(&r).contains("notice=cover-already-have"));

    // Once the cover is deleted, it can be found again.
    let (other, _) = add(&mut s, "book", "Persuasion", "paperback");
    let cover = s.app.store.get_work(other).unwrap().unwrap().covers[0].id;
    s.post(&format!("/covers/{cover}/delete"), &[]);
    let r = s.post(&format!("/works/{other}/covers/find"), &[]);
    assert!(notice(&r).contains("notice=cover-found-again"));

    // Turned off: the button is gone and the route is not there.
    s.app.cover_lookup = None;
    assert!(!text(&s.get(&format!("/works/{book}"))).contains("Find a cover online"));
    assert_eq!(
        s.post(&format!("/works/{book}/covers/find"), &[]).status,
        404
    );
}

#[test]
fn a_title_with_a_cover_is_not_looked_up_on_add() {
    let (mut s, asked) = server(false);
    let (id, _) = add(&mut s, "book", "Emma", "paperback");
    asked.lock().unwrap().clear();
    // Adding a copy does not look again.
    let r = s.post(&format!("/works/{id}/copies"), &[("format", "hardcover")]);
    assert_eq!(r.status, 303);
    assert!(asked.lock().unwrap().is_empty());
}
