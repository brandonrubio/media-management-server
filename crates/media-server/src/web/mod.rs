//! The web interface: server-rendered pages and plain HTML forms. No
//! JavaScript is used anywhere, so everything works with it turned off.

pub mod html;
pub mod pages;
pub mod settings_pages;

use media_core::archive;
use media_core::autofill::{ScanPhoto, Side, Suggestion};
use media_core::cover_lookup::Proposed;
use media_core::model::{
    Category, CoverSource, CoverStatus, Draft, FieldError, FieldKind, FieldSpec, Work,
    validate_copy, validate_work,
};
use media_core::photos::{ACCEPTED_FORMATS, ImageKind};
use media_core::query;
use media_core::store::{NewCover, NewImage, Scope, Settings, StoreError};
use serde_json::Value;

use crate::app::{App, AppError, AppResult, parse_id};
use crate::http::{Form, Method, Request, Response};
use html::Notice;
use pages::{
    CopyFormPage, CoverReviewPage, ExternalLink, IndexPage, ScanState, WorkFormMode, WorkFormPage,
    WorkPage,
};

const STYLESHEET: &str = include_str!("../../static/style.css");

/// Most photos accepted in one submission.
const MAX_PHOTOS_PER_UPLOAD: usize = 30;

/// Debug builds read the stylesheet from disk on every request, so CSS edits
/// show up on a page reload without rebuilding.
fn stylesheet() -> std::borrow::Cow<'static, [u8]> {
    if cfg!(debug_assertions) {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/static/style.css");
        if let Ok(css) = std::fs::read(path) {
            return css.into();
        }
    }
    STYLESHEET.as_bytes().into()
}

/// A short hash of the stylesheet. Pages link to `style.css?v=<hash>`, so
/// browsers can keep it for a year and still get a new one after an update.
pub fn stylesheet_version() -> String {
    static RELEASE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let hash = || format!("{:08x}", crate::http::cache::fnv1a(&stylesheet()) as u32);
    if cfg!(debug_assertions) {
        hash()
    } else {
        RELEASE.get_or_init(hash).clone()
    }
}

fn serve_stylesheet(req: &Request) -> Response {
    let versioned = req.query_param("v") == Some(stylesheet_version().as_str());
    let response = Response::new(200)
        .with_header("Content-Type", "text/css; charset=utf-8")
        .with_body(stylesheet().into_owned());
    if versioned {
        // Shared caches may keep it too: it is the same for everyone.
        response.with_header("Cache-Control", "public, max-age=31536000, immutable")
    } else {
        response
    }
}

pub fn route(app: &mut App, req: &Request) -> Response {
    dispatch(app, req).unwrap_or_else(error_response)
}

fn error_response(err: AppError) -> Response {
    match err {
        AppError::NotFound => Response::html(
            404,
            html::error_page(
                "Page not found",
                "There is nothing at this address. It may have been deleted.",
            ),
        ),
        AppError::Http(err) => Response::html(
            err.status,
            html::error_page("Request could not be handled", err.message),
        ),
        AppError::Store(StoreError::Unsupported(what)) => Response::html(
            501,
            html::error_page(
                "Not available",
                &format!("The data source does not support this: {what}."),
            ),
        ),
        AppError::Store(StoreError::Conflict { .. }) => Response::html(
            409,
            html::error_page(
                "Changed by someone else",
                "This was changed while you were working on it. Go back, reload the page and try again.",
            ),
        ),
        AppError::Store(err) => {
            eprintln!("error: {err}");
            Response::html(
                500,
                html::error_page(
                    "Server error",
                    "Something went wrong on the server. Please try again.",
                ),
            )
        }
    }
}

fn dispatch(app: &mut App, req: &Request) -> AppResult<Response> {
    let segments: Vec<&str> = req.path.split('/').filter(|s| !s.is_empty()).collect();
    let get = matches!(req.method, Method::Get | Method::Head);
    let post = req.method == Method::Post;
    match segments.as_slice() {
        [] if get => index(app, req),
        ["static", "style.css"] if get => Ok(serve_stylesheet(req)),
        ["favicon.ico"] if get => Ok(Response::new(204)),
        ["accessibility"] if get => Ok(Response::html(200, settings_pages::accessibility())),
        ["api"] if get => Ok(Response::html(200, crate::api::docs_page())),
        // Version 1 addresses.
        ["items", id] if get => {
            Ok(Response::new(301).with_header("Location", format!("/works/{}", parse_id(id)?)))
        }
        ["works", "new"] if get => new_work(app, req),
        ["works"] if post => create_work(app, req),
        ["works", "new", "scan"] if post => scan_work(app, req),
        ["works", id] if get => show_work(app, req, parse_id(id)?),
        ["works", id] if post => update_work(app, req, parse_id(id)?),
        ["works", id, "edit"] if get => edit_work(app, parse_id(id)?),
        ["works", id, "delete"] if get => confirm_delete_work(app, parse_id(id)?),
        ["works", id, "delete"] if post => delete_work(app, parse_id(id)?),
        ["works", id, "copies", "new"] if get => new_copy(app, parse_id(id)?),
        ["works", id, "copies"] if post => create_copy(app, req, parse_id(id)?),
        ["works", id, "covers"] if post => upload_cover(app, req, parse_id(id)?),
        ["works", id, "covers", "find"] if post => find_cover_online(app, parse_id(id)?),
        ["copies", id, "edit"] if get => edit_copy(app, parse_id(id)?),
        ["copies", id] if post => update_copy(app, req, parse_id(id)?),
        ["copies", id, "delete"] if get => confirm_delete_copy(app, parse_id(id)?),
        ["copies", id, "delete"] if post => delete_copy(app, parse_id(id)?),
        ["copies", id, "photos"] if post => add_photos(app, req, parse_id(id)?),
        ["photos", id] if get => serve_photo(app, parse_id(id)?),
        ["photos", id, "edit"] if get => edit_photo(app, parse_id(id)?),
        ["photos", id, "alt"] if post => save_photo_alt(app, req, parse_id(id)?),
        ["photos", id, "delete"] if post => delete_photo(app, parse_id(id)?),
        ["photos", id, "cover"] if post => generate_cover(app, parse_id(id)?),
        ["covers", id] if get => serve_cover(app, parse_id(id)?),
        ["covers", id, "review"] if get => review_cover(app, parse_id(id)?),
        ["covers", id, "status"] if post => set_cover_status(app, req, parse_id(id)?),
        ["covers", id, "delete"] if post => delete_cover(app, parse_id(id)?),
        ["settings"] if get => settings(app, req, &[]),
        ["settings", "tokens"] if post => create_token(app, req),
        ["settings", "tokens", id, "revoke"] if post => revoke_token(app, parse_id(id)?),
        ["settings", "integrations"] if post => save_integration(app, req),
        ["settings", "integrations", id, "sync"] if post => {
            sync_integration(app, req, parse_id(id)?)
        }
        ["settings", "integrations", id, "delete"] if post => {
            delete_integration(app, parse_id(id)?)
        }
        ["export"] if get => export(app),
        ["export.csv"] if get => export_csv(app, req),
        ["import"] if post => import(app, req),
        _ => Err(AppError::NotFound),
    }
}

fn notice(req: &Request) -> Option<Notice> {
    req.query_param("notice").and_then(Notice::from_key)
}

fn load_work(app: &mut App, id: i64) -> AppResult<Work> {
    app.store.get_work(id)?.ok_or(AppError::NotFound)
}

fn known_platforms(works: &[Work]) -> Vec<String> {
    query::facets(works, Some(Category::VideoGame))
        .platforms
        .into_iter()
        .map(|c| c.value)
        .collect()
}

/// Reads one category's fields from a form into a draft.
pub fn draft_from_form(form: &Form, fields: &[FieldSpec], prefix: &str) -> Draft {
    fields
        .iter()
        .map(|spec| {
            let id = format!("{prefix}{}", spec.key);
            let value = if spec.kind == FieldKind::Flag {
                Value::Bool(form.has(&id))
            } else {
                Value::String(form.text(&id).to_owned())
            };
            (spec.key.to_owned(), value)
        })
        .collect()
}

fn form_version(form: &Form) -> Option<i64> {
    form.text("version").trim().parse().ok()
}

// ---------------------------------------------------------------------------
// Browsing and titles
// ---------------------------------------------------------------------------

fn index(app: &mut App, req: &Request) -> AppResult<Response> {
    let q = pages::query_from(&req.query);
    let all = app.store.list_works()?;
    let facets = query::facets(&all, q.category);
    let works = query::run(all, &q);
    let page = req
        .query_param("page")
        .and_then(|p| p.trim().parse::<usize>().ok())
        .unwrap_or(1);
    Ok(Response::html(
        200,
        pages::index(&IndexPage {
            query: &q,
            facets: &facets,
            works: &works,
            page,
            notice: notice(req),
        }),
    ))
}

fn new_work(app: &mut App, req: &Request) -> AppResult<Response> {
    let Some(raw) = req.query_param("category") else {
        return Ok(Response::html(200, pages::choose_category(false)));
    };
    let Some(category) = Category::from_key(raw) else {
        return Ok(Response::html(422, pages::choose_category(true)));
    };
    let platforms = known_platforms(&app.store.list_works()?);
    Ok(Response::html(
        200,
        pages::work_form(&WorkFormPage {
            mode: WorkFormMode::New,
            category,
            work: &Draft::new(),
            copy: &Draft::new(),
            errors: &[],
            known_platforms: &platforms,
            scan: ScanState {
                enabled: app.autofill.is_some(),
                ..ScanState::default()
            },
        }),
    ))
}

fn create_work(app: &mut App, req: &Request) -> AppResult<Response> {
    let form = req.form()?;
    let Some(category) = Category::from_key(form.text("category")) else {
        return Ok(Response::html(422, pages::choose_category(true)));
    };
    let work_draft = draft_from_form(&form, category.work_fields(), "");
    let copy_draft = draft_from_form(&form, category.copy_fields(), "copy_");
    let work = validate_work(category, &work_draft, "", false);
    let copy = validate_copy(category, &copy_draft, "copy_", false);
    let uploads = Upload::collect(&form, &["camera", "photos"]);
    let pending = pending_names(app, &form);
    let front = Some(form.text("pending_front")).filter(|f| pending.iter().any(|p| p == f));
    let keep_pending = form.has("keep_scan_photos");
    let (work, copy, uploads) = match (work, copy, uploads) {
        (Ok(w), Ok(c), Ok(u)) => (w, c, u),
        (w, c, u) => {
            let mut errors = w.err().unwrap_or_default();
            errors.extend(c.err().unwrap_or_default());
            errors.extend(u.err());
            let platforms = known_platforms(&app.store.list_works()?);
            return Ok(Response::html(
                422,
                pages::work_form(&WorkFormPage {
                    mode: WorkFormMode::New,
                    category,
                    work: &work_draft,
                    copy: &copy_draft,
                    errors: &errors,
                    known_platforms: &platforms,
                    scan: ScanState {
                        enabled: app.autofill.is_some(),
                        pending: &pending,
                        front,
                        keep: keep_pending,
                        summary: &[],
                    },
                }),
            ));
        }
    };
    let created = app.store.create_work(&work, &[copy])?;
    let dir = pending_dir(app);
    let mut photo_cover = false;
    if let Some(copy) = created.copies.first() {
        if keep_pending {
            for name in &pending {
                let Ok(data) = media_core::photos::read(&dir, name) else {
                    continue;
                };
                if let Some(kind) = ImageKind::sniff(&data) {
                    let is_front = front == Some(name.as_str());
                    let alt = is_front.then(|| format!("Front cover of {}", created.title));
                    let photo = app.store.add_photo(
                        copy.id,
                        &NewImage {
                            data: &data,
                            kind,
                            original_name: None,
                            alt_text: alt.as_deref(),
                            created_at: None,
                        },
                    )?;
                    // Your own photo of the front shows your exact edition.
                    if is_front {
                        app.store.add_cover(
                            created.id,
                            &NewImage::new(&data, kind),
                            &NewCover {
                                source: CoverSource::Upload,
                                source_photo_id: Some(photo.id),
                                generator: None,
                                status: CoverStatus::Accepted,
                            },
                        )?;
                        photo_cover = true;
                    }
                }
            }
        }
        for upload in &uploads {
            app.store.add_photo(copy.id, &upload.image())?;
        }
    }
    for name in &pending {
        let _ = media_core::photos::remove(&dir, name);
    }
    // Also propose official cover art. A failed lookup never stops the add.
    let found = propose_cover(app, created.id).unwrap_or(false);
    let notice = match (photo_cover, found) {
        (true, true) => "created-photo-cover-found",
        (true, false) => "created-photo-cover",
        (false, true) => "cover-found",
        (false, false) => "created",
    };
    Ok(Response::see_other(&format!(
        "/works/{}?notice={notice}",
        created.id
    )))
}

/// Looks for official cover art for a new title and saves it as pending. `Ok(true)` when one was found.
fn propose_cover(app: &mut App, work_id: i64) -> Result<bool, String> {
    let Some(lookup) = app.cover_lookup.clone() else {
        return Ok(false);
    };
    let work = load_work(app, work_id).map_err(|_| "title not found".to_owned())?;
    media_core::cover_lookup::propose_cover(app.store.as_mut(), lookup.as_ref(), &work)
        .map(|p| matches!(p, Proposed::Added(_)))
        .inspect_err(|e| eprintln!("cover lookup for title {work_id}: {e}"))
}

fn find_cover_online(app: &mut App, work_id: i64) -> AppResult<Response> {
    let work = load_work(app, work_id)?;
    let Some(lookup) = app.cover_lookup.clone() else {
        return Err(AppError::NotFound);
    };
    let key =
        match media_core::cover_lookup::propose_cover(app.store.as_mut(), lookup.as_ref(), &work) {
            Ok(Proposed::Added(_)) => "cover-found-again",
            Ok(Proposed::AlreadyHave) => "cover-already-have",
            Ok(Proposed::NotFound) => "cover-not-found",
            Err(e) => {
                eprintln!("cover lookup for title {work_id}: {e}");
                "cover-lookup-failed"
            }
        };
    Ok(Response::see_other(&format!(
        "/works/{work_id}?notice={key}#cover-heading"
    )))
}

// ---------------------------------------------------------------------------
// Photo autofill
// ---------------------------------------------------------------------------

/// Scan photos wait here until the title is added (or for a day).
fn pending_dir(app: &App) -> std::path::PathBuf {
    app.config.data_dir.join("pending")
}

/// How long unused scan photos are kept.
const PENDING_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// The form's pending photo names that are safe and still on disk.
fn pending_names(app: &App, form: &Form) -> Vec<String> {
    let dir = pending_dir(app);
    form.all("pending_photo")
        .into_iter()
        .filter(|name| {
            let safe = !name.is_empty()
                && !name.starts_with('.')
                && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.');
            safe && dir.join(name).is_file()
        })
        .take(Side::ALL.len())
        .map(str::to_owned)
        .collect()
}

/// Deletes scan photos nobody came back for.
fn remove_old_pending(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > PENDING_MAX_AGE);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Makes an error from autofill read as a sentence.
fn sentence(message: &str) -> String {
    let message = message.trim();
    let mut chars = message.chars();
    let mut out: String = chars
        .next()
        .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default();
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

/// What the scan filled in, for the notice above the form.
fn scan_summary(category: Category, suggestion: &Suggestion) -> Vec<String> {
    if suggestion.is_empty() {
        let mut lines = vec![
            "Nothing could be read from the photos. Fill in the form yourself, or try again with sharper photos in good light."
                .to_owned(),
        ];
        lines.extend(suggestion.notes.iter().cloned());
        return lines;
    }
    let labels: Vec<&str> = category
        .work_fields()
        .iter()
        .filter(|f| suggestion.work.contains_key(f.key))
        .chain(
            category
                .copy_fields()
                .iter()
                .filter(|f| suggestion.copy.contains_key(f.key)),
        )
        .map(|f| f.label)
        .collect();
    let mut lines = vec![format!(
        "Filled in from your photos: {}. Check every field before adding.",
        labels.join(", ")
    )];
    lines.extend(suggestion.notes.iter().cloned());
    lines
}

fn scan_work(app: &mut App, req: &Request) -> AppResult<Response> {
    let form = req.form()?;
    let Some(category) = Category::from_key(form.text("category")) else {
        return Ok(Response::html(422, pages::choose_category(true)));
    };
    let Some(autofill) = app.autofill.clone() else {
        return Ok(Response::see_other(&format!(
            "/works/new?category={}",
            category.key()
        )));
    };
    let mut photos = Vec::new();
    let mut errors = Vec::new();
    for (side, (field, _)) in Side::ALL.into_iter().zip(pages::SCAN_SIDES) {
        match Upload::collect(&form, &[field]) {
            Ok(uploads) => photos.extend(uploads.into_iter().take(1).map(|u| ScanPhoto {
                side,
                data: u.data.to_vec(),
                kind: u.kind,
            })),
            Err(error) => errors.push(FieldError::new("scan_front", error.message)),
        }
    }
    if photos.is_empty() && errors.is_empty() {
        errors.push(FieldError::new(
            "scan_front",
            "Take or choose a photo of the front, back or spine",
        ));
    }

    // Keep the photos so they need not be chosen again.
    let dir = pending_dir(app);
    remove_old_pending(&dir);
    let mut pending = Vec::new();
    let mut front = None;
    if !photos.is_empty() {
        std::fs::create_dir_all(&dir)
            .map_err(|e| AppError::Store(StoreError::Backend(e.to_string())))?;
        for photo in &photos {
            let name = media_core::photos::store(&dir, &photo.data, photo.kind)
                .map_err(|e| AppError::Store(StoreError::Backend(e.to_string())))?;
            if photo.side == Side::Front {
                front = Some(name.clone());
            }
            pending.push(name);
        }
    }

    let mut work = Draft::new();
    let mut copy = Draft::new();
    let mut summary = Vec::new();
    if errors.is_empty() {
        match autofill.suggest(category, &photos) {
            Ok(suggestion) => {
                summary = scan_summary(category, &suggestion);
                work = suggestion.work;
                copy = suggestion.copy;
            }
            Err(message) => errors.push(FieldError::new(
                "scan_front",
                format!(
                    "The form could not be filled in from the photos. {} Your photos are kept; you can fill in the form yourself.",
                    sentence(&message)
                ),
            )),
        }
    }
    let platforms = known_platforms(&app.store.list_works()?);
    let status = if errors.is_empty() { 200 } else { 422 };
    Ok(Response::html(
        status,
        pages::work_form(&WorkFormPage {
            mode: WorkFormMode::New,
            category,
            work: &work,
            copy: &copy,
            errors: &errors,
            known_platforms: &platforms,
            scan: ScanState {
                enabled: true,
                pending: &pending,
                front: front.as_deref(),
                keep: true,
                summary: &summary,
            },
        }),
    ))
}

fn external_links(app: &mut App, work: &Work) -> Vec<ExternalLink> {
    #[cfg(feature = "net")]
    {
        let Ok(configs) = app.settings.list_integrations() else {
            return Vec::new();
        };
        configs
            .iter()
            .filter_map(|config| {
                let id = work
                    .external_ids
                    .get(&media_core::integrations::link_key(config))?;
                let url = media_core::integrations::link_url(config, id)?;
                let verb = if matches!(config.kind.as_str(), "jellyfin" | "emby") {
                    "Play in"
                } else {
                    "Open in"
                };
                Some(ExternalLink {
                    label: format!("{verb} {}", config.name),
                    url,
                })
            })
            .collect()
    }
    #[cfg(not(feature = "net"))]
    {
        let _ = (app, work);
        Vec::new()
    }
}

fn render_work(
    app: &mut App,
    status: u16,
    work: &Work,
    notice: Option<Notice>,
    error: Option<(&str, &FieldError)>,
) -> AppResult<Response> {
    let links = external_links(app, work);
    Ok(Response::html(
        status,
        pages::work(&WorkPage {
            work,
            notice,
            links: &links,
            can_generate_covers: app.covers.is_some(),
            can_find_covers: app
                .cover_lookup
                .as_ref()
                .is_some_and(|l| l.covers(work.category)),
            error,
        }),
    ))
}

fn show_work(app: &mut App, req: &Request, id: i64) -> AppResult<Response> {
    let work = load_work(app, id)?;
    render_work(app, 200, &work, notice(req), None)
}

fn edit_work(app: &mut App, id: i64) -> AppResult<Response> {
    let work = load_work(app, id)?;
    let platforms = known_platforms(&[]);
    Ok(Response::html(
        200,
        pages::work_form(&WorkFormPage {
            mode: WorkFormMode::Edit { work: &work },
            category: work.category,
            work: &work.to_draft(),
            copy: &Draft::new(),
            errors: &[],
            known_platforms: &platforms,
            scan: ScanState::default(),
        }),
    ))
}

fn update_work(app: &mut App, req: &Request, id: i64) -> AppResult<Response> {
    let work = load_work(app, id)?;
    let form = req.form()?;
    let mut draft = work.to_draft();
    draft.extend(draft_from_form(&form, work.category.work_fields(), ""));
    let render = |work: &Work, draft: &Draft, errors: &[FieldError]| {
        Response::html(
            422,
            pages::work_form(&WorkFormPage {
                mode: WorkFormMode::Edit { work },
                category: work.category,
                work: draft,
                copy: &Draft::new(),
                errors,
                known_platforms: &[],
                scan: ScanState::default(),
            }),
        )
    };
    let input = match validate_work(work.category, &draft, "", false) {
        Ok(input) => input,
        Err(errors) => return Ok(render(&work, &draft, &errors)),
    };
    match app.store.update_work(id, &input, form_version(&form)) {
        Ok(_) => Ok(Response::see_other(&format!("/works/{id}?notice=updated"))),
        Err(StoreError::Conflict { .. }) => {
            let latest = load_work(app, id)?;
            let errors = [FieldError::new(
                "title",
                "Someone else changed this title while you were editing. Check the values below and save again to keep yours.",
            )];
            Ok(render(&latest, &draft, &errors))
        }
        Err(err) => Err(err.into()),
    }
}

fn confirm_delete_work(app: &mut App, id: i64) -> AppResult<Response> {
    let work = load_work(app, id)?;
    let title = work.display_title();
    let explanation = format!(
        "This permanently deletes “{title}” with its {}, {} and {}. It cannot be undone. You can export your data first from Settings.",
        html::plural(work.copies.len(), "copy", "copies"),
        html::plural(work.photo_count(), "photo", "photos"),
        html::plural(work.covers.len(), "cover image", "cover images"),
    );
    Ok(Response::html(
        200,
        pages::confirm_delete(
            &format!("Delete “{title}”?"),
            &explanation,
            &format!("/works/{id}/delete"),
            &format!("/works/{id}"),
        ),
    ))
}

fn delete_work(app: &mut App, id: i64) -> AppResult<Response> {
    let work = load_work(app, id)?;
    app.store.delete_work(id)?;
    Ok(Response::see_other(&format!(
        "{}&notice=deleted",
        pages::category_link(work.category)
    )))
}

// ---------------------------------------------------------------------------
// Copies
// ---------------------------------------------------------------------------

fn new_copy(app: &mut App, work_id: i64) -> AppResult<Response> {
    let work = load_work(app, work_id)?;
    let platforms = known_platforms(&app.store.list_works()?);
    Ok(Response::html(
        200,
        pages::copy_form(&CopyFormPage {
            work: &work,
            copy: None,
            draft: &Draft::new(),
            errors: &[],
            known_platforms: &platforms,
        }),
    ))
}

fn create_copy(app: &mut App, req: &Request, work_id: i64) -> AppResult<Response> {
    let work = load_work(app, work_id)?;
    let form = req.form()?;
    let draft = draft_from_form(&form, work.category.copy_fields(), "");
    match (
        validate_copy(work.category, &draft, "", false),
        Upload::collect(&form, &["camera", "photos"]),
    ) {
        (Ok(input), Ok(uploads)) => {
            let copy = app.store.add_copy(work_id, &input)?;
            for upload in &uploads {
                app.store.add_photo(copy.id, &upload.image())?;
            }
            Ok(Response::see_other(&format!(
                "/works/{work_id}?notice=copy-added#copy-{}-heading",
                copy.id
            )))
        }
        (c, u) => {
            let mut errors = c.err().unwrap_or_default();
            errors.extend(u.err());
            Ok(Response::html(
                422,
                pages::copy_form(&CopyFormPage {
                    work: &work,
                    copy: None,
                    draft: &draft,
                    errors: &errors,
                    known_platforms: &[],
                }),
            ))
        }
    }
}

fn load_copy_and_work(app: &mut App, copy_id: i64) -> AppResult<(Work, usize)> {
    let copy = app.store.get_copy(copy_id)?.ok_or(AppError::NotFound)?;
    let work = load_work(app, copy.work_id)?;
    let index = work
        .copies
        .iter()
        .position(|c| c.id == copy_id)
        .ok_or(AppError::NotFound)?;
    Ok((work, index))
}

fn edit_copy(app: &mut App, id: i64) -> AppResult<Response> {
    let (work, index) = load_copy_and_work(app, id)?;
    let copy = &work.copies[index];
    let platforms = known_platforms(&app.store.list_works()?);
    Ok(Response::html(
        200,
        pages::copy_form(&CopyFormPage {
            work: &work,
            copy: Some(copy),
            draft: &copy.to_draft(),
            errors: &[],
            known_platforms: &platforms,
        }),
    ))
}

fn update_copy(app: &mut App, req: &Request, id: i64) -> AppResult<Response> {
    let (work, index) = load_copy_and_work(app, id)?;
    let copy = &work.copies[index];
    let form = req.form()?;
    let draft = draft_from_form(&form, work.category.copy_fields(), "");
    let render = |errors: &[FieldError]| {
        Response::html(
            422,
            pages::copy_form(&CopyFormPage {
                work: &work,
                copy: Some(copy),
                draft: &draft,
                errors,
                known_platforms: &[],
            }),
        )
    };
    let input = match validate_copy(work.category, &draft, "", false) {
        Ok(input) => input,
        Err(errors) => return Ok(render(&errors)),
    };
    match app.store.update_copy(id, &input, form_version(&form)) {
        Ok(_) => Ok(Response::see_other(&format!(
            "/works/{}?notice=copy-updated#copy-{id}-heading",
            work.id
        ))),
        Err(StoreError::Conflict { .. }) => Ok(render(&[FieldError::new(
            "format",
            "Someone else changed this copy while you were editing. Reload the page to see their changes.",
        )])),
        Err(err) => Err(err.into()),
    }
}

fn confirm_delete_copy(app: &mut App, id: i64) -> AppResult<Response> {
    let (work, index) = load_copy_and_work(app, id)?;
    let copy = &work.copies[index];
    let title = work.display_title();
    let heading = format!(
        "Delete copy {}: {} of “{title}”?",
        index + 1,
        copy.summary(work.category)
    );
    let explanation = format!(
        "This permanently deletes this copy and its {}. The title and its other copies stay.",
        html::plural(copy.photos.len(), "photo", "photos")
    );
    Ok(Response::html(
        200,
        pages::confirm_delete(
            &heading,
            &explanation,
            &format!("/copies/{id}/delete"),
            &format!("/works/{}", work.id),
        ),
    ))
}

fn delete_copy(app: &mut App, id: i64) -> AppResult<Response> {
    let copy = app.store.get_copy(id)?.ok_or(AppError::NotFound)?;
    app.store.delete_copy(id)?;
    Ok(Response::see_other(&format!(
        "/works/{}?notice=copy-deleted#copies-heading",
        copy.work_id
    )))
}

// ---------------------------------------------------------------------------
// Photos and covers
// ---------------------------------------------------------------------------

/// A validated image from a form submission.
pub struct Upload<'a> {
    pub kind: ImageKind,
    pub data: &'a [u8],
    pub original_name: &'a str,
}

impl<'a> Upload<'a> {
    pub fn image(&self) -> NewImage<'a> {
        NewImage {
            data: self.data,
            kind: self.kind,
            original_name: Some(self.original_name).filter(|n| !n.is_empty()),
            alt_text: None,
            created_at: None,
        }
    }

    /// Collects images from the given file inputs, rejecting anything that
    /// is not a supported image.
    pub fn collect(form: &'a Form, fields: &[&str]) -> Result<Vec<Self>, FieldError> {
        let mut uploads = Vec::new();
        let mut rejected = Vec::new();
        for file in form.files(fields) {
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
        let field = fields.last().copied().unwrap_or("photos");
        if !rejected.is_empty() {
            return Err(FieldError::new(
                field,
                format!(
                    "Not a supported image: {}. Use {ACCEPTED_FORMATS}.",
                    rejected.join(", ")
                ),
            ));
        }
        if uploads.len() > MAX_PHOTOS_PER_UPLOAD {
            return Err(FieldError::new(
                field,
                format!("Choose at most {MAX_PHOTOS_PER_UPLOAD} photos at a time"),
            ));
        }
        Ok(uploads)
    }
}

fn add_photos(app: &mut App, req: &Request, copy_id: i64) -> AppResult<Response> {
    let (work, _) = load_copy_and_work(app, copy_id)?;
    let form = req.form()?;
    let uploads = Upload::collect(&form, &["camera", "photos"]).and_then(|u| {
        if u.is_empty() {
            Err(FieldError::new(
                "photos",
                "Take a photo or choose at least one file",
            ))
        } else {
            Ok(u)
        }
    });
    match uploads {
        Ok(uploads) => {
            for upload in &uploads {
                app.store.add_photo(copy_id, &upload.image())?;
            }
            Ok(Response::see_other(&format!(
                "/works/{}?notice=photos-added#copy-{copy_id}-heading",
                work.id
            )))
        }
        Err(error) => render_work(
            app,
            422,
            &work,
            None,
            Some((&format!("photos-{copy_id}"), &error)),
        ),
    }
}

fn image_response(content_type: &str, data: Vec<u8>) -> Response {
    Response::new(200)
        .with_header("Content-Type", content_type.to_owned())
        // An image id always refers to the same bytes.
        .with_header("Cache-Control", "private, max-age=31536000, immutable")
        .with_body(data)
}

fn serve_photo(app: &mut App, id: i64) -> AppResult<Response> {
    let (photo, data) = app.store.photo_data(id)?.ok_or(AppError::NotFound)?;
    Ok(image_response(&photo.content_type, data))
}

fn photo_work(app: &mut App, photo_id: i64) -> AppResult<(media_core::model::Photo, Work)> {
    let photo = app.store.get_photo(photo_id)?.ok_or(AppError::NotFound)?;
    let (work, _) = load_copy_and_work(app, photo.copy_id)?;
    Ok((photo, work))
}

fn edit_photo(app: &mut App, id: i64) -> AppResult<Response> {
    let (photo, work) = photo_work(app, id)?;
    Ok(Response::html(
        200,
        pages::photo_alt_form(&work, &photo, None),
    ))
}

fn save_photo_alt(app: &mut App, req: &Request, id: i64) -> AppResult<Response> {
    let (photo, work) = photo_work(app, id)?;
    let form = req.form()?;
    let alt = form.text("alt_text").trim();
    if alt.chars().count() > 500 {
        let error = FieldError::new(
            "alt_text",
            "The description must be 500 characters or fewer",
        );
        return Ok(Response::html(
            422,
            pages::photo_alt_form(&work, &photo, Some(&error)),
        ));
    }
    app.store.set_photo_alt(id, Some(alt))?;
    Ok(Response::see_other(&format!(
        "/works/{}?notice=photo-updated#copy-{}-heading",
        work.id, photo.copy_id
    )))
}

fn delete_photo(app: &mut App, id: i64) -> AppResult<Response> {
    let (photo, work) = photo_work(app, id)?;
    app.store.delete_photo(id)?;
    Ok(Response::see_other(&format!(
        "/works/{}?notice=photo-deleted#copy-{}-heading",
        work.id, photo.copy_id
    )))
}

fn generate_cover(app: &mut App, photo_id: i64) -> AppResult<Response> {
    let Some(generator) = app.covers.clone() else {
        return Err(AppError::NotFound);
    };
    let (_, work) = photo_work(app, photo_id)?;
    match media_core::covers::generate_from_photo(app.store.as_mut(), generator.as_ref(), photo_id)
    {
        Ok(cover) => Ok(Response::see_other(&format!("/covers/{}/review", cover.id))),
        Err(StoreError::Backend(message)) => {
            let error = FieldError::new(format!("cover-{photo_id}"), message);
            render_work(
                app,
                502,
                &work,
                None,
                Some((&format!("cover-{photo_id}"), &error)),
            )
        }
        Err(err) => Err(err.into()),
    }
}

fn upload_cover(app: &mut App, req: &Request, work_id: i64) -> AppResult<Response> {
    let work = load_work(app, work_id)?;
    let form = req.form()?;
    let upload = Upload::collect(&form, &["cover"]).and_then(|mut u| {
        if u.len() == 1 {
            Ok(u.remove(0))
        } else {
            Err(FieldError::new("cover", "Choose one image file"))
        }
    });
    match upload {
        Ok(upload) => {
            app.store.add_cover(
                work_id,
                &NewImage::new(upload.data, upload.kind),
                &NewCover {
                    source: CoverSource::Upload,
                    source_photo_id: None,
                    generator: None,
                    status: CoverStatus::Accepted,
                },
            )?;
            Ok(Response::see_other(&format!(
                "/works/{work_id}?notice=cover-added"
            )))
        }
        Err(error) => render_work(app, 422, &work, None, Some(("cover-upload", &error))),
    }
}

fn serve_cover(app: &mut App, id: i64) -> AppResult<Response> {
    let (cover, data) = app.store.cover_data(id)?.ok_or(AppError::NotFound)?;
    Ok(image_response(&cover.content_type, data))
}

fn find_cover(app: &mut App, id: i64) -> AppResult<(Work, media_core::model::Cover)> {
    let (cover, _) = app.store.cover_data(id)?.ok_or(AppError::NotFound)?;
    let work = load_work(app, cover.work_id)?;
    Ok((work, cover))
}

fn review_cover(app: &mut App, id: i64) -> AppResult<Response> {
    let (work, cover) = find_cover(app, id)?;
    let photo_id = cover.source_photo_id.filter(|p| {
        work.copies
            .iter()
            .any(|c| c.photos.iter().any(|ph| ph.id == *p))
    });
    Ok(Response::html(
        200,
        pages::cover_review(&CoverReviewPage {
            work: &work,
            cover: &cover,
            photo_id,
            can_generate_covers: app.covers.is_some(),
        }),
    ))
}

fn set_cover_status(app: &mut App, req: &Request, id: i64) -> AppResult<Response> {
    let form = req.form()?;
    let status = match form.text("status") {
        "accepted" => CoverStatus::Accepted,
        "rejected" => CoverStatus::Rejected,
        _ => {
            return Err(AppError::Http(crate::http::HttpError::new(
                400,
                "unknown cover status",
            )));
        }
    };
    let cover = app.store.set_cover_status(id, status)?;
    let key = if status == CoverStatus::Accepted {
        "cover-accepted"
    } else {
        "cover-rejected"
    };
    Ok(Response::see_other(&format!(
        "/works/{}?notice={key}#cover-heading",
        cover.work_id
    )))
}

fn delete_cover(app: &mut App, id: i64) -> AppResult<Response> {
    let cover = app.store.delete_cover(id)?;
    Ok(Response::see_other(&format!(
        "/works/{}?notice=cover-deleted#cover-heading",
        cover.work_id
    )))
}

// ---------------------------------------------------------------------------
// Settings, export and import
// ---------------------------------------------------------------------------

fn settings(app: &mut App, req: &Request, errors: &[FieldError]) -> AppResult<Response> {
    let tokens = app.settings.list_tokens()?;
    let integrations = app.settings.list_integrations()?;
    let store = app.store.describe();
    let settings_store = Settings::list_tokens(&mut app.settings)
        .map(|_| ())
        .map_or_else(
            |_| String::new(),
            |()| format!("SQLite database {}", app.settings.path().display()),
        );
    let generator = app.covers.as_ref().map(|g| g.describe());
    let status = if errors.is_empty() { 200 } else { 422 };
    Ok(Response::html(
        status,
        settings_pages::settings(&settings_pages::SettingsPage {
            store: &store,
            settings_store: &settings_store,
            tokens: &tokens,
            integrations: &integrations,
            cover_generator: generator.as_deref(),
            auth_enabled: app.config.auth.is_some() || app.config.launch_secret.is_some(),
            notice: notice(req),
            errors,
            can_integrate: cfg!(feature = "net"),
        }),
    ))
}

fn create_token(app: &mut App, req: &Request) -> AppResult<Response> {
    let form = req.form()?;
    let name = form.text("token_name").trim();
    let mut errors = Vec::new();
    if name.is_empty() {
        errors.push(FieldError::new("token_name", "Enter a name for the token"));
    } else if name.chars().count() > 100 {
        errors.push(FieldError::new(
            "token_name",
            "The name must be 100 characters or fewer",
        ));
    }
    let scope = Scope::from_key(form.text("scope"));
    if scope.is_none() {
        errors.push(FieldError::new("scope", "Choose what the token may do"));
    }
    let (Some(scope), true) = (scope, errors.is_empty()) else {
        return settings(app, req, &errors);
    };
    let secret = media_core::token::new_token();
    let token = app
        .settings
        .create_token(name, scope, &media_core::token::hash_token(&secret))?;
    // Never cache a page holding a secret.
    Ok(
        Response::html(200, settings_pages::token_created(&token, &secret))
            .with_header("Cache-Control", crate::http::cache::SECRET),
    )
}

fn revoke_token(app: &mut App, id: i64) -> AppResult<Response> {
    app.settings.revoke_token(id)?;
    Ok(Response::see_other(
        "/settings?notice=token-revoked#tokens-heading",
    ))
}

#[cfg(feature = "net")]
fn save_integration(app: &mut App, req: &Request) -> AppResult<Response> {
    use media_core::integrations::{kind_info, test_connection};
    use media_core::store::IntegrationConfig;
    let form = req.form()?;
    let mut errors = Vec::new();
    let kind = form.text("kind");
    let info = kind_info(kind);
    if info.is_none() {
        errors.push(FieldError::new("kind", "Choose a service"));
    }
    let mut base_url = form
        .text("base_url")
        .trim()
        .trim_end_matches('/')
        .to_owned();
    if base_url.is_empty() && kind == "steam" {
        base_url = "https://api.steampowered.com".into();
    }
    if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
        errors.push(FieldError::new(
            "base_url",
            "Enter the address, starting with http:// or https://",
        ));
    }
    let credential = form.text("credential").trim().to_owned();
    if credential.is_empty() && kind != "opds" {
        errors.push(FieldError::new("credential", "Enter the API key"));
    }
    let mut settings_map = serde_json::Map::new();
    if kind == "steam" {
        let steam_id = form.text("steam_id").trim();
        if steam_id.len() != 17 || !steam_id.chars().all(|c| c.is_ascii_digit()) {
            errors.push(FieldError::new(
                "steam_id",
                "Enter your SteamID64, a 17-digit number",
            ));
        }
        settings_map.insert("steam_id".into(), Value::from(steam_id));
    }
    if kind == "opds" {
        settings_map.insert(
            "category".into(),
            Value::from(settings_pages::opds_category(form.text("opds_category"))),
        );
    }
    if !errors.is_empty() {
        return settings(app, req, &errors);
    }
    let name = form.text("name").trim();
    let config = IntegrationConfig {
        id: 0,
        kind: kind.to_owned(),
        name: if name.is_empty() {
            info.map_or(kind, |i| i.label).to_owned()
        } else {
            name.chars().take(100).collect()
        },
        base_url,
        credential,
        settings: settings_map,
        last_sync_at: None,
        last_sync_status: None,
    };
    if let Err(message) = test_connection(&config) {
        return settings(
            app,
            req,
            &[FieldError::new(
                "base_url",
                format!("Could not connect: {message}"),
            )],
        );
    }
    app.settings.save_integration(&config)?;
    Ok(Response::see_other(
        "/settings?notice=integration-saved#integrations-heading",
    ))
}

#[cfg(not(feature = "net"))]
fn save_integration(_app: &mut App, _req: &Request) -> AppResult<Response> {
    Err(AppError::NotFound)
}

#[cfg(feature = "net")]
fn sync_integration(app: &mut App, req: &Request, id: i64) -> AppResult<Response> {
    let config = app
        .settings
        .get_integration(id)?
        .ok_or(AppError::NotFound)?;
    let form = req.form()?;
    let import = form.text("import") == "yes";
    match media_core::integrations::sync(app.store.as_mut(), &config, import) {
        Ok(report) => {
            app.settings.record_sync(id, &report.summary())?;
            Ok(Response::html(
                200,
                settings_pages::sync_result(&config.name, &report),
            ))
        }
        Err(err) => {
            app.settings.record_sync(id, &format!("failed: {err}"))?;
            settings(
                app,
                req,
                &[FieldError::new(
                    "integrations-heading",
                    format!("Sync with {} failed: {err}", config.name),
                )],
            )
        }
    }
}

#[cfg(not(feature = "net"))]
fn sync_integration(_app: &mut App, _req: &Request, _id: i64) -> AppResult<Response> {
    Err(AppError::NotFound)
}

fn delete_integration(app: &mut App, id: i64) -> AppResult<Response> {
    app.settings.delete_integration(id)?;
    Ok(Response::see_other(
        "/settings?notice=integration-deleted#integrations-heading",
    ))
}

fn export(app: &mut App) -> AppResult<Response> {
    let mut bytes = Vec::new();
    archive::export(app.store.as_mut(), &mut bytes)?;
    let date = media_core::model::now_iso();
    Ok(Response::new(200)
        .with_header("Content-Type", "application/x-tar")
        .with_header(
            "Content-Disposition",
            format!(
                "attachment; filename=\"media-inventory-{}.tar\"",
                &date[..10]
            ),
        )
        .with_body(bytes))
}

fn export_csv(app: &mut App, req: &Request) -> AppResult<Response> {
    let category = req
        .query_param("category")
        .and_then(Category::from_key)
        .ok_or(AppError::NotFound)?;
    let works = app.store.list_works()?;
    let mut bytes = Vec::new();
    archive::export_csv(&works, category, &mut bytes)?;
    Ok(Response::new(200)
        .with_header("Content-Type", "text/csv; charset=utf-8")
        .with_header(
            "Content-Disposition",
            format!(
                "attachment; filename=\"media-inventory-{}.csv\"",
                category.key()
            ),
        )
        .with_body(bytes))
}

fn import(app: &mut App, req: &Request) -> AppResult<Response> {
    let form = req.form()?;
    let Some(file) = form.files(&["archive"]).into_iter().next() else {
        return settings(
            app,
            req,
            &[FieldError::new(
                "archive",
                "Choose an archive file to import",
            )],
        );
    };
    let replace = form.text("mode") == "replace";
    match app
        .store
        .import_archive(&mut std::io::Cursor::new(&file.data), replace)
    {
        Ok(report) => Ok(Response::html(200, settings_pages::import_result(&report))),
        Err(StoreError::Backend(message)) => settings(
            app,
            req,
            &[FieldError::new(
                "archive",
                format!("The archive could not be imported: {message}"),
            )],
        ),
        Err(err) => Err(err.into()),
    }
}
