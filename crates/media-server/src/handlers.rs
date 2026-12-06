//! Routing and request handlers.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use rusqlite::Connection;

use crate::config::Config;
use crate::db::{self, ItemFilter, Sort};
use crate::http::{HttpError, Method, Request, Response};
use crate::model::{FieldError, Item, ItemDraft};
use crate::photos::{self, ACCEPTED_FORMATS, ImageKind};
use crate::search;
use crate::views::{self, FormMode, IndexPage, ItemFormPage, ItemPage, Notice};

const STYLESHEET: &str = include_str!("../static/style.css");

/// Debug builds read the stylesheet from disk on every request, so CSS edits
/// show up on a page reload without rebuilding. Release builds use the
/// compiled-in copy.
fn stylesheet() -> Vec<u8> {
    if cfg!(debug_assertions) {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/static/style.css");
        if let Ok(css) = std::fs::read(path) {
            return css;
        }
    }
    STYLESHEET.as_bytes().to_vec()
}

/// Most photos accepted in one submission.
const MAX_PHOTOS_PER_UPLOAD: usize = 30;

/// Per-worker application state.
pub struct App {
    conn: Connection,
    config: Arc<Config>,
}

impl App {
    pub fn new(conn: Connection, config: Arc<Config>) -> Self {
        Self { conn, config }
    }

    fn photos_dir(&self) -> PathBuf {
        self.config.photos_dir()
    }
}

#[derive(Debug)]
enum AppError {
    NotFound,
    Http(HttpError),
    Db(rusqlite::Error),
    Io(io::Error),
}

impl From<HttpError> for AppError {
    fn from(err: HttpError) -> Self {
        Self::Http(err)
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        Self::Db(err)
    }
}

impl From<io::Error> for AppError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl AppError {
    fn into_response(self) -> Response {
        match self {
            Self::NotFound => Response::html(
                404,
                views::error_page(
                    "Page not found",
                    "There is nothing at this address. The item may have been deleted.",
                ),
            ),
            Self::Http(err) => Response::html(
                err.status,
                views::error_page("Request could not be handled", err.message),
            ),
            Self::Db(err) => internal_error(&err),
            Self::Io(err) => internal_error(&err),
        }
    }
}

fn internal_error(err: &dyn std::error::Error) -> Response {
    eprintln!("internal error: {err}");
    Response::html(
        500,
        views::error_page(
            "Server error",
            "Something went wrong on the server. Please try again.",
        ),
    )
}

type Result<T, E = AppError> = std::result::Result<T, E>;

/// Entry point for every request.
pub fn handle(app: &mut App, req: &Request) -> Response {
    if req.path == "/health" {
        return Response::text(200, "ok");
    }
    if let Some(credentials) = &app.config.auth
        && !credentials.verify(req.header("authorization"))
    {
        return Response::html(
            401,
            views::error_page(
                "Sign-in required",
                "Enter the username and password set for this server.",
            ),
        )
        .with_header(
            "WWW-Authenticate",
            "Basic realm=\"Media Inventory\", charset=\"UTF-8\"",
        );
    }
    // Reject cross-site form posts (CSRF): browsers always send Origin on POST.
    if req.method == Method::Post && !is_same_origin(req) {
        return Response::html(
            403,
            views::error_page(
                "Request blocked",
                "Forms can only be submitted from this site.",
            ),
        );
    }
    route(app, req).unwrap_or_else(AppError::into_response)
}

fn is_same_origin(req: &Request) -> bool {
    let Some(host) = req.header("host") else {
        return false;
    };
    let Some(source) = req.header("origin").or_else(|| req.header("referer")) else {
        // Not a browser (e.g. curl); there is no ambient cookie/session to abuse
        // beyond Basic auth credentials the client supplied itself.
        return true;
    };
    source
        .split_once("://")
        .and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
        .is_some_and(|authority| authority.eq_ignore_ascii_case(host))
}

fn route(app: &mut App, req: &Request) -> Result<Response> {
    let segments: Vec<&str> = req.path.split('/').filter(|s| !s.is_empty()).collect();
    let get = matches!(req.method, Method::Get | Method::Head);
    let post = req.method == Method::Post;
    match segments.as_slice() {
        [] if get => index(app, req),
        ["static", "style.css"] if get => Ok(Response::new(200)
            .with_header("Content-Type", "text/css; charset=utf-8")
            .with_body(stylesheet())),
        ["favicon.ico"] if get => Ok(Response::new(204)),
        ["items", "new"] if get => new_item(app, req),
        ["items"] if post => create_item(app, req),
        ["items", id] if get => show_item(app, req, parse_id(id)?),
        ["items", id] if post => update_item(app, req, parse_id(id)?),
        ["items", id, "edit"] if get => edit_item(app, parse_id(id)?),
        ["items", id, "delete"] if get => confirm_delete(app, parse_id(id)?),
        ["items", id, "delete"] if post => delete_item(app, parse_id(id)?),
        ["items", id, "photos"] if post => add_photos(app, req, parse_id(id)?),
        ["photos", id] if get => serve_photo(app, parse_id(id)?),
        ["photos", id, "delete"] if post => delete_photo(app, parse_id(id)?),
        _ => Err(AppError::NotFound),
    }
}

fn parse_id(raw: &str) -> Result<i64> {
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or(AppError::NotFound)
}

fn load_item(app: &App, id: i64) -> Result<Item> {
    db::get_item(&app.conn, id)?.ok_or(AppError::NotFound)
}

fn notice(req: &Request) -> Option<Notice> {
    req.query_param("notice").and_then(Notice::from_key)
}

// ---------------------------------------------------------------------------
// Pages
// ---------------------------------------------------------------------------

fn index(app: &App, req: &Request) -> Result<Response> {
    let query = req.query_param("q").unwrap_or("").trim();
    let media_type = req
        .query_param("type")
        .and_then(crate::model::MediaType::from_key);
    let platform = req
        .query_param("platform")
        .map(str::trim)
        .filter(|p| !p.is_empty());
    let search = search::Query::new(query);
    let sort = match req.query_param("sort").and_then(Sort::from_key) {
        Some(Sort::Relevance) | None if search.is_empty() => Sort::Title,
        Some(sort) => sort,
        None => Sort::Relevance,
    };

    let filter = ItemFilter {
        media_type,
        platform,
    };
    let mut items = db::list_items(&app.conn, &filter, sort)?;
    if !search.is_empty() {
        let mut scored: Vec<(f32, Item)> = items
            .into_iter()
            .filter_map(|item| {
                let score = search.score(&item.search_fields());
                (score >= search::MIN_SCORE).then_some((score, item))
            })
            .collect();
        if sort == Sort::Relevance {
            // Stable sort: equal scores keep the alphabetical order from SQL.
            scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        }
        items = scored.into_iter().map(|(_, item)| item).collect();
    }

    let type_counts = db::type_counts(&app.conn)?;
    let platforms = db::platforms(&app.conn)?;
    let html = views::index(&IndexPage {
        query,
        media_type,
        platform,
        sort,
        total_items: type_counts.iter().map(|(_, n)| n).sum(),
        type_counts: &type_counts,
        platforms: &platforms,
        items: &items,
        notice: notice(req),
    });
    Ok(Response::html(200, html))
}

fn render_form(
    app: &App,
    status: u16,
    mode: FormMode<'_>,
    draft: &ItemDraft,
    errors: &[FieldError],
) -> Result<Response> {
    let known_platforms = db::platforms(&app.conn)?;
    Ok(Response::html(
        status,
        views::item_form(&ItemFormPage {
            mode,
            draft,
            errors,
            known_platforms: &known_platforms,
        }),
    ))
}

fn new_item(app: &App, req: &Request) -> Result<Response> {
    let draft = ItemDraft {
        media_type: req.query_param("type").unwrap_or("").to_owned(),
        ..ItemDraft::default()
    };
    render_form(app, 200, FormMode::New, &draft, &[])
}

fn create_item(app: &mut App, req: &Request) -> Result<Response> {
    let form = req.form()?;
    let draft = ItemDraft::from_form(&form);
    let uploads = Upload::collect(&form);
    let new_item = match (draft.validate(), uploads) {
        (Ok(item), Ok(uploads)) => (item, uploads),
        (validated, uploads) => {
            let mut errors = validated.err().unwrap_or_default();
            errors.extend(uploads.err());
            return render_form(app, 422, FormMode::New, &draft, &errors);
        }
    };
    let (item, uploads) = new_item;

    let dir = app.photos_dir();
    let tx = app.conn.transaction()?;
    let id = db::insert_item(&tx, &item)?;
    let saved = save_photos(&tx, &dir, id, &uploads)?;
    if let Err(err) = tx.commit() {
        remove_files(&dir, &saved);
        return Err(err.into());
    }
    Ok(Response::see_other(&format!("/items/{id}?notice=created")))
}

fn show_item(app: &App, req: &Request, id: i64) -> Result<Response> {
    let item = load_item(app, id)?;
    let photos = db::photos_for_item(&app.conn, id)?;
    Ok(Response::html(
        200,
        views::item(&ItemPage {
            item: &item,
            photos: &photos,
            notice: notice(req),
            photo_error: None,
        }),
    ))
}

fn edit_item(app: &App, id: i64) -> Result<Response> {
    let item = load_item(app, id)?;
    let draft = ItemDraft::from_item(&item);
    render_form(
        app,
        200,
        FormMode::Edit {
            id,
            title: &item.title,
        },
        &draft,
        &[],
    )
}

fn update_item(app: &App, req: &Request, id: i64) -> Result<Response> {
    let item = load_item(app, id)?;
    let form = req.form()?;
    let draft = ItemDraft::from_form(&form);
    match draft.validate() {
        Ok(changes) => {
            if !db::update_item(&app.conn, id, &changes)? {
                return Err(AppError::NotFound);
            }
            Ok(Response::see_other(&format!("/items/{id}?notice=updated")))
        }
        Err(errors) => render_form(
            app,
            422,
            FormMode::Edit {
                id,
                title: &item.title,
            },
            &draft,
            &errors,
        ),
    }
}

fn confirm_delete(app: &App, id: i64) -> Result<Response> {
    let item = load_item(app, id)?;
    Ok(Response::html(200, views::confirm_delete(&item)))
}

fn delete_item(app: &mut App, id: i64) -> Result<Response> {
    let files = db::delete_item(&mut app.conn, id)?.ok_or(AppError::NotFound)?;
    remove_files(&app.photos_dir(), &files);
    Ok(Response::see_other("/?notice=deleted"))
}

// ---------------------------------------------------------------------------
// Photos
// ---------------------------------------------------------------------------

/// A validated image from a form submission.
struct Upload<'a> {
    kind: ImageKind,
    data: &'a [u8],
    original_name: &'a str,
}

impl<'a> Upload<'a> {
    /// Collects images from the camera and file inputs, rejecting anything
    /// that is not a supported image.
    fn collect(form: &'a crate::http::Form) -> Result<Vec<Self>, FieldError> {
        let mut uploads = Vec::new();
        let mut rejected = Vec::new();
        for file in form.files(&["camera", "photos"]) {
            match ImageKind::sniff(&file.data) {
                Some(kind) => uploads.push(Upload {
                    kind,
                    data: &file.data,
                    original_name: &file.filename,
                }),
                None => rejected.push(if file.filename.is_empty() {
                    "unnamed file"
                } else {
                    file.filename.as_str()
                }),
            }
        }
        if !rejected.is_empty() {
            return Err(FieldError::new(
                "photos",
                format!(
                    "Not a supported image: {}. Use {ACCEPTED_FORMATS}.",
                    rejected.join(", ")
                ),
            ));
        }
        if uploads.len() > MAX_PHOTOS_PER_UPLOAD {
            return Err(FieldError::new(
                "photos",
                format!("Choose at most {MAX_PHOTOS_PER_UPLOAD} photos at a time"),
            ));
        }
        Ok(uploads)
    }
}

/// Writes files and their rows; on failure removes what it wrote.
fn save_photos(
    conn: &Connection,
    dir: &std::path::Path,
    item_id: i64,
    uploads: &[Upload<'_>],
) -> Result<Vec<String>> {
    let mut saved = Vec::with_capacity(uploads.len());
    for upload in uploads {
        let result = photos::store(dir, upload.data, upload.kind)
            .map_err(AppError::from)
            .and_then(|name| {
                saved.push(name.clone());
                db::insert_photo(
                    conn,
                    item_id,
                    &name,
                    upload.kind.mime_type(),
                    upload.original_name,
                    upload.data.len(),
                )
                .map_err(AppError::from)
            });
        if let Err(err) = result {
            remove_files(dir, &saved);
            return Err(err);
        }
    }
    Ok(saved)
}

fn remove_files(dir: &std::path::Path, names: &[String]) {
    for name in names {
        if let Err(err) = photos::remove(dir, name) {
            eprintln!("could not remove photo file {name}: {err}");
        }
    }
}

fn add_photos(app: &mut App, req: &Request, id: i64) -> Result<Response> {
    let item = load_item(app, id)?;
    let form = req.form()?;
    let uploads = Upload::collect(&form).and_then(|uploads| {
        if uploads.is_empty() {
            Err(FieldError::new(
                "photos",
                "Take a photo or choose at least one file",
            ))
        } else {
            Ok(uploads)
        }
    });
    let uploads = match uploads {
        Ok(uploads) => uploads,
        Err(error) => {
            let photos = db::photos_for_item(&app.conn, id)?;
            let html = views::item(&ItemPage {
                item: &item,
                photos: &photos,
                notice: None,
                photo_error: Some(&error),
            });
            return Ok(Response::html(422, html));
        }
    };

    let dir = app.photos_dir();
    let tx = app.conn.transaction()?;
    let saved = save_photos(&tx, &dir, id, &uploads)?;
    if let Err(err) = tx.commit() {
        remove_files(&dir, &saved);
        return Err(err.into());
    }
    Ok(Response::see_other(&format!(
        "/items/{id}?notice=photos-added#photos-heading"
    )))
}

fn serve_photo(app: &App, id: i64) -> Result<Response> {
    let photo = db::get_photo(&app.conn, id)?.ok_or(AppError::NotFound)?;
    let data = match photos::read(&app.photos_dir(), &photo.file_name) {
        Ok(data) => data,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Err(AppError::NotFound),
        Err(err) => return Err(err.into()),
    };
    Ok(Response::new(200)
        .with_header("Content-Type", photo.content_type)
        // A photo id always refers to the same bytes.
        .with_header("Cache-Control", "private, max-age=31536000, immutable")
        .with_body(data))
}

fn delete_photo(app: &App, id: i64) -> Result<Response> {
    let photo = db::delete_photo(&app.conn, id)?.ok_or(AppError::NotFound)?;
    remove_files(&app.photos_dir(), std::slice::from_ref(&photo.file_name));
    Ok(Response::see_other(&format!(
        "/items/{}?notice=photo-deleted#photos-heading",
        photo.item_id
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::Credentials;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0fake-jpeg-bytes";

    struct TestApp {
        app: App,
        dir: PathBuf,
    }

    impl Drop for TestApp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    fn test_app(auth: Option<Credentials>) -> TestApp {
        let dir = std::env::temp_dir().join(format!(
            "media-server-test-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        let config = Arc::new(Config::for_tests(dir.clone(), auth));
        fs::create_dir_all(config.photos_dir()).unwrap();
        let conn = db::open_in_memory().unwrap();
        TestApp {
            app: App::new(conn, config),
            dir,
        }
    }

    fn get(app: &mut App, target: &str) -> Response {
        handle(
            app,
            &Request::new(Method::Get, target, &[("Host", "localhost")], Vec::new()),
        )
    }

    fn post_multipart(
        app: &mut App,
        target: &str,
        fields: &[(&str, &str)],
        files: &[(&str, &str, &[u8])],
    ) -> Response {
        let mut body = Vec::new();
        for (name, value) in fields {
            body.extend_from_slice(
                format!(
                    "--B\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
                )
                .as_bytes(),
            );
        }
        for (name, filename, data) in files {
            body.extend_from_slice(
                format!("--B\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\n\r\n").as_bytes(),
            );
            body.extend_from_slice(data);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(b"--B--\r\n");
        handle(
            app,
            &Request::new(
                Method::Post,
                target,
                &[
                    ("Host", "localhost"),
                    ("Origin", "http://localhost"),
                    ("Content-Type", "multipart/form-data; boundary=B"),
                ],
                body,
            ),
        )
    }

    fn body(resp: &Response) -> String {
        String::from_utf8_lossy(resp.body()).into_owned()
    }

    #[test]
    fn full_item_lifecycle() {
        let mut t = test_app(None);
        let app = &mut t.app;

        let resp = post_multipart(
            app,
            "/items",
            &[
                ("title", "Breath of the Wild"),
                ("media_type", "video_game"),
                ("platform", "Nintendo Switch"),
            ],
            &[("photos", "box.jpg", JPEG), ("camera", "", b"")],
        );
        assert_eq!(resp.status, 303, "{}", body(&resp));
        assert_eq!(resp.header("Location"), Some("/items/1?notice=created"));

        let page = get(app, "/items/1?notice=created");
        assert_eq!(page.status, 200);
        assert!(body(&page).contains("Item added."));
        assert!(body(&page).contains("<img src=\"/photos/1\""));

        let photo = get(app, "/photos/1");
        assert_eq!(photo.status, 200);
        assert_eq!(photo.header("Content-Type"), Some("image/jpeg"));
        assert_eq!(photo.body(), JPEG);

        // Fuzzy search and platform filter.
        assert!(body(&get(app, "/?q=brath+wild")).contains("Breath of the Wild"));
        assert!(body(&get(app, "/?platform=nintendo+switch")).contains("Breath of the Wild"));
        assert!(!body(&get(app, "/?platform=PlayStation+4")).contains("Breath of the Wild"));
        assert!(!body(&get(app, "/?type=book")).contains("Breath of the Wild"));

        // Edit.
        let resp = post_multipart(
            app,
            "/items/1",
            &[("title", "BotW"), ("media_type", "video_game")],
            &[],
        );
        assert_eq!(resp.status, 303);
        assert!(body(&get(app, "/items/1")).contains("<h1>BotW</h1>"));

        // Delete removes the photo file too.
        let dir = app.photos_dir();
        let file_count = || fs::read_dir(&dir).unwrap().count();
        assert_eq!(file_count(), 1);
        let resp = handle(
            app,
            &Request::new(
                Method::Post,
                "/items/1/delete",
                &[("Host", "localhost")],
                Vec::new(),
            ),
        );
        assert_eq!(resp.status, 303);
        assert_eq!(get(app, "/items/1").status, 404);
        assert_eq!(file_count(), 0);
    }

    #[test]
    fn invalid_submissions_show_errors() {
        let mut t = test_app(None);
        let resp = post_multipart(
            &mut t.app,
            "/items",
            &[("title", ""), ("media_type", "book")],
            &[("photos", "doc.pdf", b"%PDF-1.7 not an image")],
        );
        assert_eq!(resp.status, 422);
        let html = body(&resp);
        assert!(html.contains("Enter a title"));
        assert!(html.contains("Not a supported image: doc.pdf"));
        assert_eq!(fs::read_dir(t.app.photos_dir()).unwrap().count(), 0);
    }

    #[test]
    fn blocks_cross_site_posts() {
        let mut t = test_app(None);
        let resp = handle(
            &mut t.app,
            &Request::new(
                Method::Post,
                "/items",
                &[
                    ("Host", "localhost:8080"),
                    ("Origin", "https://evil.example"),
                ],
                Vec::new(),
            ),
        );
        assert_eq!(resp.status, 403);
    }

    #[test]
    fn requires_auth_when_configured() {
        let creds = Credentials::new("me".into(), "pw".into()).unwrap();
        let mut t = test_app(Some(creds));
        assert_eq!(get(&mut t.app, "/").status, 401);
        assert_eq!(get(&mut t.app, "/health").status, 200);
        let ok = handle(
            &mut t.app,
            &Request::new(
                Method::Get,
                "/",
                &[("Host", "x"), ("Authorization", "Basic bWU6cHc=")],
                Vec::new(),
            ),
        );
        assert_eq!(ok.status, 200);
    }

    #[test]
    fn unknown_routes_are_not_found() {
        let mut t = test_app(None);
        for target in ["/nope", "/items/abc", "/items/0", "/items/99", "/photos/1"] {
            assert_eq!(get(&mut t.app, target).status, 404, "{target}");
        }
    }
}
