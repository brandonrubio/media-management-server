//! Finding a title's official cover art online, to propose as its cover.
//!
//! - Books and graphic novels: Open Library, by ISBN, or else by title and
//!   author. Free, no key.
//! - Film and TV: TMDB (themoviedb.org), by its id when an integration has
//!   linked one, or else by title and year. Needs a free API key. When every
//!   copy holds the same single season, that season's poster is used.
//!
//! A found cover is only proposed: it is saved as *pending* and the person
//! accepts or rejects it, like a generated cover. Artwork found this way is
//! for a private catalogue; it belongs to its publisher.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::isbn;
use crate::model::{Category, Work};
use crate::photos::ImageKind;

/// A cover image found online.
#[derive(Clone, Debug)]
pub struct FoundCover {
    pub data: Vec<u8>,
    pub kind: ImageKind,
    /// Where it came from, e.g. "Open Library", shown to the person.
    pub source: &'static str,
}

/// Finds cover art for a title.
pub trait CoverLookup: Send + Sync {
    /// Which categories it can find covers for.
    fn covers(&self, category: Category) -> bool;
    /// `Ok(None)` when nothing was found.
    fn find(&self, work: &Work) -> Result<Option<FoundCover>, String>;
}

/// The ISBNs of a title's copies, valid ones only.
pub fn isbns(work: &Work) -> Vec<String> {
    let mut out: Vec<String> = work
        .copies
        .iter()
        .filter_map(|c| c.identifier.as_deref())
        .filter_map(isbn::normalize)
        .filter(|code| isbn::is_isbn(code))
        .collect();
    out.dedup();
    out
}

/// The season every copy holds, when they all hold the same single season.
pub fn single_season(work: &Work) -> Option<i64> {
    let mut seasons = work.copies.iter().map(|c| {
        let n = |k: &str| c.details.get(k).and_then(Value::as_i64);
        match c.details.get("contents").and_then(Value::as_str) {
            Some("season" | "season_part") => n("season"),
            Some("seasons") if n("season_from") == n("season_to") => n("season_from"),
            _ => None,
        }
    });
    let first = seasons.next()??;
    seasons.all(|s| s == Some(first)).then_some(first)
}

#[cfg(feature = "net")]
/// Whether TMDB should be searched for a TV show first.
fn looks_like_tv(work: &Work) -> bool {
    matches!(
        work.details.get("kind").and_then(Value::as_str),
        Some("tv_series" | "miniseries")
    ) || work
        .copies
        .iter()
        .any(|c| c.details.contains_key("contents"))
}

/// The `poster_path` of a TMDB search's first result.
pub fn first_poster(body: &Value) -> Option<(i64, String)> {
    let first = body.get("results")?.as_array()?.first()?;
    let id = first.get("id")?.as_i64()?;
    let poster = first.get("poster_path")?.as_str()?.to_owned();
    Some((id, poster))
}

/// The `cover_i` of an Open Library search's first result that has one.
pub fn first_cover_id(body: &Value) -> Option<i64> {
    body.get("docs")?
        .as_array()?
        .iter()
        .find_map(|d| d.get("cover_i").and_then(Value::as_i64))
}

#[cfg(feature = "net")]
/// Smallest real cover. Open Library answers some misses with a 1×1 image.
const MIN_COVER_BYTES: usize = 1000;

#[cfg(feature = "net")]
fn image(data: Vec<u8>, source: &'static str) -> Option<FoundCover> {
    if data.len() < MIN_COVER_BYTES {
        return None;
    }
    let kind = ImageKind::sniff(&data)?;
    Some(FoundCover { data, kind, source })
}

/// Covers from Open Library and, with a key, TMDB.
#[cfg(feature = "net")]
pub struct OnlineCovers {
    http: crate::client::HttpClient,
    open_library: String,
    open_library_covers: String,
    tmdb: Option<Tmdb>,
}

#[cfg(feature = "net")]
struct Tmdb {
    token: String,
    api: String,
    images: String,
}

#[cfg(feature = "net")]
impl OnlineCovers {
    /// `tmdb_token` is a TMDB API key or API read access token.
    pub fn new(tmdb_token: Option<String>) -> Self {
        Self::with_bases(
            tmdb_token,
            "https://openlibrary.org",
            "https://covers.openlibrary.org",
            "https://api.themoviedb.org",
            "https://image.tmdb.org",
        )
    }

    /// For tests against a local server.
    pub fn with_bases(
        tmdb_token: Option<String>,
        open_library: &str,
        open_library_covers: &str,
        tmdb_api: &str,
        tmdb_images: &str,
    ) -> Self {
        let trim = |s: &str| s.trim_end_matches('/').to_owned();
        Self {
            http: crate::client::HttpClient::new(std::time::Duration::from_secs(10)),
            open_library: trim(open_library),
            open_library_covers: trim(open_library_covers),
            tmdb: tmdb_token
                .map(|t| t.trim().to_owned())
                .filter(|t| !t.is_empty())
                .map(|token| Tmdb {
                    token,
                    api: trim(tmdb_api),
                    images: trim(tmdb_images),
                }),
        }
    }

    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Option<Vec<u8>>, String> {
        if url.starts_with(&self.open_library) || url.starts_with(&self.open_library_covers) {
            OPEN_LIBRARY.wait();
        }
        let response = self.http.send("GET", url, headers, None)?;
        match response.status {
            200 => Ok(Some(response.body)),
            404 => Ok(None),
            401 | 403 => Err(format!(
                "{} did not accept the API key",
                url.split('/').nth(2).unwrap_or(url)
            )),
            status => Err(format!(
                "{} answered {status}",
                url.split('/').nth(2).unwrap_or(url)
            )),
        }
    }

    fn get_json(&self, url: &str, headers: &[(&str, &str)]) -> Result<Option<Value>, String> {
        match self.get(url, headers)? {
            Some(body) => serde_json::from_slice(&body)
                .map(Some)
                .map_err(|e| format!("unexpected answer: {e}")),
            None => Ok(None),
        }
    }

    fn open_library(&self, work: &Work) -> Result<Option<FoundCover>, String> {
        const SOURCE: &str = "Open Library";
        for isbn in isbns(work) {
            let url = format!(
                "{}/b/isbn/{isbn}-L.jpg?default=false",
                self.open_library_covers
            );
            if let Some(found) = self.get(&url, &[])?.and_then(|d| image(d, SOURCE)) {
                return Ok(Some(found));
            }
        }
        let mut url = format!(
            "{}/search.json?title={}&limit=5&fields=cover_i",
            self.open_library,
            crate::encode(&work.title)
        );
        if let Some(author) = work.creators.first() {
            url.push_str(&format!("&author={}", crate::encode(author)));
        }
        let Some(cover) = self.get_json(&url, &[])?.as_ref().and_then(first_cover_id) else {
            return Ok(None);
        };
        let url = format!("{}/b/id/{cover}-L.jpg", self.open_library_covers);
        Ok(self.get(&url, &[])?.and_then(|d| image(d, SOURCE)))
    }

    fn tmdb(&self, tmdb: &Tmdb, work: &Work) -> Result<Option<FoundCover>, String> {
        const SOURCE: &str = "TMDB";
        // A v4 read access token is a JWT; a v3 key goes in the query.
        let bearer = format!("Bearer {}", tmdb.token);
        let (headers, key): (Vec<(&str, &str)>, String) = if tmdb.token.starts_with("eyJ") {
            (vec![("Authorization", bearer.as_str())], String::new())
        } else {
            (
                Vec::new(),
                format!("&api_key={}", crate::encode(&tmdb.token)),
            )
        };
        let tv_first = looks_like_tv(work);
        let kinds: [&str; 2] = if tv_first {
            ["tv", "movie"]
        } else {
            ["movie", "tv"]
        };

        let mut found: Option<(&str, i64, String)> = None;
        if let Some(id) = work
            .external_ids
            .get("tmdb")
            .and_then(|v| v.trim().parse::<i64>().ok())
        {
            let kind = kinds[0];
            let url = format!("{}/3/{kind}/{id}?language=en-US{key}", tmdb.api);
            if let Some(body) = self.get_json(&url, &headers)?
                && let Some(poster) = body.get("poster_path").and_then(Value::as_str)
            {
                found = Some((kind, id, poster.to_owned()));
            }
        }
        if found.is_none() {
            for kind in kinds {
                let year = match (work.year, kind) {
                    (Some(y), "tv") => format!("&first_air_date_year={y}"),
                    (Some(y), _) => format!("&year={y}"),
                    (None, _) => String::new(),
                };
                let url = format!(
                    "{}/3/search/{kind}?query={}{year}&include_adult=false{key}",
                    tmdb.api,
                    crate::encode(&work.title)
                );
                if let Some((id, poster)) = self
                    .get_json(&url, &headers)?
                    .as_ref()
                    .and_then(first_poster)
                {
                    found = Some((kind, id, poster));
                    break;
                }
            }
        }
        let Some((kind, id, mut poster)) = found else {
            return Ok(None);
        };
        if kind == "tv"
            && let Some(season) = single_season(work)
        {
            let url = format!("{}/3/tv/{id}/season/{season}?language=en-US{key}", tmdb.api);
            if let Some(p) = self.get_json(&url, &headers)?.and_then(|b| {
                b.get("poster_path")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            }) {
                poster = p;
            }
        }
        let url = format!("{}/t/p/w780{poster}", tmdb.images);
        Ok(self.get(&url, &[])?.and_then(|d| image(d, SOURCE)))
    }
}

#[cfg(feature = "net")]
impl CoverLookup for OnlineCovers {
    fn covers(&self, category: Category) -> bool {
        match category {
            Category::Book | Category::GraphicNovel => true,
            Category::FilmTv => self.tmdb.is_some(),
            Category::VideoGame | Category::Other => false,
        }
    }

    fn find(&self, work: &Work) -> Result<Option<FoundCover>, String> {
        match (work.category, &self.tmdb) {
            (Category::Book | Category::GraphicNovel, _) => self.open_library(work),
            (Category::FilmTv, Some(tmdb)) => self.tmdb(tmdb, work),
            _ => Ok(None),
        }
    }
}

/// The online lookup, remembered for a day, or `None` when built without
/// network support. Build it once and share it, so the memory and the
/// request pace are shared.
pub fn online(tmdb_token: Option<String>) -> Option<std::sync::Arc<dyn CoverLookup>> {
    #[cfg(feature = "net")]
    {
        Some(std::sync::Arc::new(Remembered::new(
            OnlineCovers::new(tmdb_token),
            REMEMBER_FOR,
            1000,
        )))
    }
    #[cfg(not(feature = "net"))]
    {
        let _ = tmdb_token;
        None
    }
}

/// What [`propose_cover`] did.
#[derive(Debug)]
pub enum Proposed {
    /// Saved as a pending cover.
    Added(crate::model::Cover),
    /// The same image is already one of the title's covers.
    AlreadyHave,
    /// Nothing was found, or the category is not covered.
    NotFound,
}

/// Finds a cover and saves it as pending, unless the title already has
/// that exact image.
pub fn propose_cover(
    store: &mut dyn crate::store::Store,
    lookup: &dyn CoverLookup,
    work: &Work,
) -> Result<Proposed, String> {
    use crate::model::{CoverSource, CoverStatus};
    use crate::store::{NewCover, NewImage};
    if !lookup.covers(work.category) {
        return Ok(Proposed::NotFound);
    }
    let Some(found) = lookup.find(work)? else {
        return Ok(Proposed::NotFound);
    };
    for cover in &work.covers {
        if cover.byte_size != found.data.len() as i64 {
            continue;
        }
        if let Ok(Some((_, data))) = store.cover_data(cover.id)
            && data == found.data
        {
            return Ok(Proposed::AlreadyHave);
        }
    }
    store
        .add_cover(
            work.id,
            &NewImage::new(&found.data, found.kind),
            &NewCover {
                source: CoverSource::Integration,
                source_photo_id: None,
                generator: Some(found.source.to_owned()),
                status: CoverStatus::Pending,
            },
        )
        .map(Proposed::Added)
        .map_err(|e| e.to_string())
}

/// What a lookup depends on. Two titles with the same key get the same
/// answer, and changing the title, year, author, ISBN or season changes it.
pub fn lookup_key(work: &Work) -> String {
    format!(
        "{}|{}|{:?}|{:?}|{:?}|{:?}|{:?}",
        work.category.key(),
        work.title.trim().to_lowercase(),
        work.year,
        work.creators.first().map(|c| c.trim().to_lowercase()),
        isbns(work),
        single_season(work),
        work.external_ids.get("tmdb"),
    )
}

/// Remembers lookups, found or not, so the same title is not looked up
/// again for a while. Failures are not remembered. Kept in memory: a
/// restart forgets.
pub struct Remembered<L> {
    inner: L,
    keep_for: Duration,
    max_entries: usize,
    seen: Mutex<HashMap<String, (Instant, Option<FoundCover>)>>,
}

/// How long a lookup is remembered.
pub const REMEMBER_FOR: Duration = Duration::from_secs(24 * 60 * 60);

impl<L: CoverLookup> Remembered<L> {
    pub fn new(inner: L, keep_for: Duration, max_entries: usize) -> Self {
        Self {
            inner,
            keep_for,
            max_entries: max_entries.max(1),
            seen: Mutex::new(HashMap::new()),
        }
    }
}

impl<L: CoverLookup> CoverLookup for Remembered<L> {
    fn covers(&self, category: Category) -> bool {
        self.inner.covers(category)
    }

    fn find(&self, work: &Work) -> Result<Option<FoundCover>, String> {
        let key = lookup_key(work);
        {
            let seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((at, found)) = seen.get(&key)
                && at.elapsed() < self.keep_for
            {
                return Ok(found.clone());
            }
        }
        // Not holding the lock while the network is in use.
        let found = self.inner.find(work)?;
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        seen.retain(|_, (at, _)| at.elapsed() < self.keep_for);
        while seen.len() >= self.max_entries {
            let Some(oldest) = seen
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            seen.remove(&oldest);
        }
        seen.insert(key, (Instant::now(), found.clone()));
        Ok(found)
    }
}

/// Spaces out requests to one service, across all threads.
pub struct Pace {
    gap: Duration,
    next: Mutex<Option<Instant>>,
}

impl Pace {
    pub const fn new(gap: Duration) -> Self {
        Self {
            gap,
            next: Mutex::new(None),
        }
    }

    /// Waits until this caller's turn.
    pub fn wait(&self) {
        let now = Instant::now();
        let start = {
            let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
            let start = next.map_or(now, |n| n.max(now));
            *next = Some(start + self.gap);
            start
        };
        if start > now {
            std::thread::sleep(start - now);
        }
    }
}

/// At most one request a second to Open Library, from the whole server.
/// Its cover service allows about 100 lookups by ISBN per 5 minutes.
pub static OPEN_LIBRARY: Pace = Pace::new(Duration::from_secs(1));

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn work(category: Category, copies: Value) -> Work {
        serde_json::from_value(json!({
            "id": 1,
            "category": category,
            "title": "T",
            "copies": copies,
        }))
        .unwrap()
    }

    #[test]
    fn reads_valid_isbns() {
        let w = work(
            Category::Book,
            json!([
                {"id": 1, "work_id": 1, "format": "paperback", "identifier": "0-261-10235-4"},
                {"id": 2, "work_id": 1, "format": "hardcover", "identifier": "9780261102344"},
                {"id": 3, "work_id": 1, "format": "ebook"}
            ]),
        );
        assert_eq!(isbns(&w), ["9780261102354"]);
    }

    #[test]
    fn single_season_only_when_all_agree() {
        let copy = |details: Value| json!({"id": 1, "work_id": 1, "format": "blu_ray", "details": details});
        let s1p1 = copy(json!({"contents": "season_part", "season": 1, "part": 1}));
        let s1p2 = copy(json!({"contents": "season_part", "season": 1, "part": 2}));
        let s2 = copy(json!({"contents": "season", "season": 2}));
        let all = copy(json!({"contents": "complete_series"}));
        assert_eq!(
            single_season(&work(Category::FilmTv, json!([s1p1, s1p2]))),
            Some(1)
        );
        assert_eq!(
            single_season(&work(Category::FilmTv, json!([s1p1, s2]))),
            None
        );
        assert_eq!(single_season(&work(Category::FilmTv, json!([all]))), None);
        assert_eq!(single_season(&work(Category::FilmTv, json!([]))), None);
    }

    /// Counts lookups; finds a cover for titles starting with "Found".
    struct Counting(std::sync::atomic::AtomicUsize, bool);

    impl CoverLookup for Counting {
        fn covers(&self, _: Category) -> bool {
            true
        }
        fn find(&self, work: &Work) -> Result<Option<FoundCover>, String> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if self.1 {
                return Err("offline".into());
            }
            Ok(work.title.starts_with("Found").then(|| FoundCover {
                data: vec![1, 2, 3],
                kind: ImageKind::Png,
                source: "test",
            }))
        }
    }

    fn titled(title: &str) -> Work {
        let mut w = work(Category::Book, json!([]));
        w.title = title.into();
        w
    }

    fn calls(r: &Remembered<Counting>) -> usize {
        r.inner.0.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[test]
    fn lookups_are_remembered() {
        let r = Remembered::new(Counting(Default::default(), false), REMEMBER_FOR, 10);
        // Found and not found are both remembered.
        assert!(r.find(&titled("Found it")).unwrap().is_some());
        assert!(r.find(&titled("Found it")).unwrap().is_some());
        assert!(r.find(&titled("Nothing")).unwrap().is_none());
        assert!(r.find(&titled("Nothing")).unwrap().is_none());
        assert_eq!(calls(&r), 2);
        // Another title with the same details shares the answer.
        let mut same = titled("  found IT ");
        same.id = 99;
        assert!(r.find(&same).unwrap().is_some());
        assert_eq!(calls(&r), 2);
        // Changing what the lookup uses looks again.
        let mut changed = titled("Nothing");
        changed.year = Some(1999);
        r.find(&changed).unwrap();
        assert_eq!(calls(&r), 3);
    }

    #[test]
    fn remembered_lookups_expire_and_failures_are_not_kept() {
        let r = Remembered::new(Counting(Default::default(), false), Duration::ZERO, 10);
        r.find(&titled("Nothing")).unwrap();
        r.find(&titled("Nothing")).unwrap();
        assert_eq!(calls(&r), 2);

        let r = Remembered::new(Counting(Default::default(), true), REMEMBER_FOR, 10);
        assert!(r.find(&titled("Nothing")).is_err());
        assert!(r.find(&titled("Nothing")).is_err());
        assert_eq!(calls(&r), 2);
    }

    #[test]
    fn remembered_lookups_are_capped() {
        let r = Remembered::new(Counting(Default::default(), false), REMEMBER_FOR, 2);
        for t in ["A", "B", "C"] {
            r.find(&titled(t)).unwrap();
        }
        assert_eq!(r.seen.lock().unwrap().len(), 2);
        // "A" was the oldest, so it was dropped and is looked up again.
        r.find(&titled("C")).unwrap();
        assert_eq!(calls(&r), 3);
        r.find(&titled("A")).unwrap();
        assert_eq!(calls(&r), 4);
    }

    #[test]
    fn pace_spaces_out_requests() {
        let pace = Pace::new(Duration::from_millis(40));
        let start = Instant::now();
        for _ in 0..3 {
            pace.wait();
        }
        // The first goes at once; the next two wait their turn.
        assert!(start.elapsed() >= Duration::from_millis(80));
    }

    #[test]
    fn parses_search_results() {
        let tmdb = json!({"results": [{"id": 603, "poster_path": "/abc.jpg"}, {"id": 2}]});
        assert_eq!(first_poster(&tmdb), Some((603, "/abc.jpg".to_owned())));
        assert_eq!(first_poster(&json!({"results": []})), None);
        let ol = json!({"docs": [{"title": "x"}, {"cover_i": 8231856}]});
        assert_eq!(first_cover_id(&ol), Some(8231856));
    }

    #[cfg(feature = "net")]
    #[test]
    fn tiny_images_are_not_covers() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        assert!(image(png.clone(), "x").is_none());
        png.resize(2000, 0);
        assert!(image(png, "x").is_some());
    }

    #[cfg(feature = "net")]
    #[test]
    fn film_needs_a_tmdb_key() {
        assert!(!OnlineCovers::new(None).covers(Category::FilmTv));
        assert!(OnlineCovers::new(Some("k".into())).covers(Category::FilmTv));
        assert!(OnlineCovers::new(None).covers(Category::Book));
        assert!(!OnlineCovers::new(Some("k".into())).covers(Category::VideoGame));
    }
}
