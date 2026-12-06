//! The public REST API, version 1, mounted at `/api/v1`.
//!
//! JSON in and out, errors as RFC 9457 `application/problem+json`, versions
//! as `ETag`/`If-Match`. [`ROUTES`] is the single list of endpoints: the
//! OpenAPI document and the HTML reference at `/api` are both built from it,
//! and a test checks that every listed route is handled.

mod docs;

pub use docs::{docs_page, openapi};

use media_core::archive;
use media_core::model::{
    Category, CoverSource, CoverStatus, Draft, FieldError, FieldKind, FieldSpec, Work,
    validate_copy, validate_work,
};
use media_core::photos::ImageKind;
use media_core::query;
use media_core::store::{NewCover, NewImage, Settings, StoreError};
use serde_json::{Map, Value, json};

use crate::app::{Access, App};
use crate::http::{Method, Request, Response};

/// Bumped only for breaking changes; checked by remote stores.
pub const API_VERSION: u32 = 1;

/// Largest page of works.
const MAX_LIMIT: usize = 500;
const DEFAULT_LIMIT: usize = 100;

/// One documented endpoint.
pub struct Route {
    pub method: &'static str,
    /// Path below `/api/v1`, with `{id}` placeholders.
    pub path: &'static str,
    pub summary: &'static str,
    pub tag: &'static str,
    /// Needs a read and write token.
    pub writes: bool,
    /// Request body: `json`, `image`, `tar` or `""`.
    pub body: &'static str,
    /// Success response: a schema name, `image`, `tar`, `csv` or `""` (204).
    pub returns: &'static str,
}

const fn r(
    method: &'static str,
    path: &'static str,
    tag: &'static str,
    summary: &'static str,
    body: &'static str,
    returns: &'static str,
) -> Route {
    let writes = !matches!(method.as_bytes(), b"GET");
    Route {
        method,
        path,
        summary,
        tag,
        writes,
        body,
        returns,
    }
}

pub const ROUTES: &[Route] = &[
    r(
        "GET",
        "/meta",
        "Server",
        "Server name, versions and capabilities",
        "",
        "Meta",
    ),
    r(
        "GET",
        "/categories",
        "Server",
        "Categories with their formats, storefronts and field schemas",
        "",
        "Categories",
    ),
    r(
        "GET",
        "/openapi.json",
        "Server",
        "This API as an OpenAPI 3.1 document",
        "",
        "object",
    ),
    r(
        "GET",
        "/works",
        "Works",
        "List and search works, with filters and paging",
        "",
        "WorkPage",
    ),
    r(
        "POST",
        "/works",
        "Works",
        "Create a work, optionally with copies",
        "json",
        "Work",
    ),
    r(
        "GET",
        "/works/{id}",
        "Works",
        "Get one work with its copies, photos and covers",
        "",
        "Work",
    ),
    r(
        "PUT",
        "/works/{id}",
        "Works",
        "Replace a work's fields",
        "json",
        "Work",
    ),
    r(
        "PATCH",
        "/works/{id}",
        "Works",
        "Change some of a work's fields",
        "json",
        "Work",
    ),
    r(
        "DELETE",
        "/works/{id}",
        "Works",
        "Delete a work with its copies, photos and covers",
        "",
        "",
    ),
    r(
        "POST",
        "/works/{id}/copies",
        "Copies",
        "Add a copy (edition or format) to a work",
        "json",
        "Copy",
    ),
    r("GET", "/copies/{id}", "Copies", "Get one copy", "", "Copy"),
    r(
        "PUT",
        "/copies/{id}",
        "Copies",
        "Replace a copy's fields",
        "json",
        "Copy",
    ),
    r(
        "PATCH",
        "/copies/{id}",
        "Copies",
        "Change some of a copy's fields",
        "json",
        "Copy",
    ),
    r(
        "DELETE",
        "/copies/{id}",
        "Copies",
        "Delete a copy and its photos",
        "",
        "",
    ),
    r(
        "POST",
        "/copies/{id}/photos",
        "Photos",
        "Upload a photo of a copy (raw image body)",
        "image",
        "Photo",
    ),
    r(
        "GET",
        "/photos/{id}",
        "Photos",
        "Get a photo's details",
        "",
        "Photo",
    ),
    r(
        "PATCH",
        "/photos/{id}",
        "Photos",
        "Change a photo's description (alt text)",
        "json",
        "Photo",
    ),
    r("DELETE", "/photos/{id}", "Photos", "Delete a photo", "", ""),
    r(
        "GET",
        "/photos/{id}/data",
        "Photos",
        "Download the photo image",
        "",
        "image",
    ),
    r(
        "POST",
        "/photos/{id}/generate-cover",
        "Covers",
        "Make a cover image from a photo (needs a cover generator)",
        "",
        "Cover",
    ),
    r(
        "POST",
        "/works/{id}/covers",
        "Covers",
        "Upload a cover image (raw image body)",
        "image",
        "Cover",
    ),
    r(
        "GET",
        "/covers/{id}",
        "Covers",
        "Get a cover's details",
        "",
        "Cover",
    ),
    r(
        "PATCH",
        "/covers/{id}",
        "Covers",
        "Accept or reject a cover",
        "json",
        "Cover",
    ),
    r("DELETE", "/covers/{id}", "Covers", "Delete a cover", "", ""),
    r(
        "GET",
        "/covers/{id}/data",
        "Covers",
        "Download the cover image",
        "",
        "image",
    ),
    r(
        "GET",
        "/facets",
        "Works",
        "Counts by category, format, platform, storefront and genre",
        "",
        "Facets",
    ),
    r(
        "GET",
        "/export",
        "Data",
        "Download everything as a portable archive (tar)",
        "",
        "tar",
    ),
    r(
        "GET",
        "/export.csv",
        "Data",
        "Download one category as a spreadsheet (CSV)",
        "",
        "csv",
    ),
    r(
        "POST",
        "/import",
        "Data",
        "Import an archive, merging or replacing",
        "tar",
        "ImportReport",
    ),
    r(
        "GET",
        "/integrations",
        "Integrations",
        "List connected services",
        "",
        "Integrations",
    ),
    r(
        "POST",
        "/integrations/{id}/sync",
        "Integrations",
        "Sync with a connected service now",
        "",
        "SyncReport",
    ),
];

type ApiResult = Result<Response, Response>;

pub fn route(app: &mut App, req: &Request, access: Access) -> Response {
    let _ = access;
    let path = req.path.strip_prefix("/api/v1").unwrap_or("");
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let result = dispatch(app, req, &segments);
    let response = result.unwrap_or_else(|e| e);
    // API answers must not be stored by shared caches.
    response.with_header("Cache-Control", "private, no-store")
}

fn dispatch(app: &mut App, req: &Request, segments: &[&str]) -> ApiResult {
    use Method::{Delete, Get, Head, Patch, Post, Put};
    let m = if req.method == Head {
        Get
    } else {
        req.method.clone()
    };
    match (m, segments) {
        (Get, ["meta"]) => Ok(meta(app)),
        (Get, ["categories"]) => Ok(Response::json(200, &categories())),
        (Get, ["openapi.json"]) => Ok(Response::json(200, &openapi())),
        (Get, ["works"]) => list_works(app, req),
        (Post, ["works"]) => create_work(app, req),
        (Get, ["works", id]) => {
            let work = load_work(app, id_of(id)?)?;
            Ok(with_etag(Response::json(200, &work), work.version))
        }
        (Put, ["works", id]) => update_work(app, req, id_of(id)?, false),
        (Patch, ["works", id]) => update_work(app, req, id_of(id)?, true),
        (Delete, ["works", id]) => {
            app.store.delete_work(id_of(id)?).map_err(store_error)?;
            Ok(Response::new(204))
        }
        (Post, ["works", id, "copies"]) => add_copy(app, req, id_of(id)?),
        (Get, ["copies", id]) => {
            let copy = app
                .store
                .get_copy(id_of(id)?)
                .map_err(store_error)?
                .ok_or_else(not_found)?;
            Ok(with_etag(Response::json(200, &copy), copy.version))
        }
        (Put, ["copies", id]) => update_copy(app, req, id_of(id)?, false),
        (Patch, ["copies", id]) => update_copy(app, req, id_of(id)?, true),
        (Delete, ["copies", id]) => {
            app.store.delete_copy(id_of(id)?).map_err(store_error)?;
            Ok(Response::new(204))
        }
        (Post, ["copies", id, "photos"]) => add_photo(app, req, id_of(id)?),
        (Get, ["photos", id]) => {
            let photo = app
                .store
                .get_photo(id_of(id)?)
                .map_err(store_error)?
                .ok_or_else(not_found)?;
            Ok(Response::json(200, &photo))
        }
        (Patch, ["photos", id]) => {
            let body = json_object(req)?;
            let alt = match body.get("alt_text") {
                Some(Value::String(s)) => Some(s.trim().to_owned()),
                Some(Value::Null) | None => None,
                Some(_) => {
                    return Err(invalid(vec![FieldError::new(
                        "alt_text",
                        "Must be text or null",
                    )]));
                }
            };
            if alt.as_ref().is_some_and(|a| a.chars().count() > 500) {
                return Err(invalid(vec![FieldError::new(
                    "alt_text",
                    "Must be 500 characters or fewer",
                )]));
            }
            let photo = app
                .store
                .set_photo_alt(id_of(id)?, alt.as_deref())
                .map_err(store_error)?;
            Ok(Response::json(200, &photo))
        }
        (Delete, ["photos", id]) => {
            app.store.delete_photo(id_of(id)?).map_err(store_error)?;
            Ok(Response::new(204))
        }
        (Get, ["photos", id, "data"]) => {
            let (photo, data) = app
                .store
                .photo_data(id_of(id)?)
                .map_err(store_error)?
                .ok_or_else(not_found)?;
            Ok(image(&photo.content_type, data))
        }
        (Post, ["photos", id, "generate-cover"]) => generate_cover(app, id_of(id)?),
        (Post, ["works", id, "covers"]) => add_cover(app, req, id_of(id)?),
        (Get, ["covers", id]) => {
            let (cover, _) = app
                .store
                .cover_data(id_of(id)?)
                .map_err(store_error)?
                .ok_or_else(not_found)?;
            Ok(Response::json(200, &cover))
        }
        (Patch, ["covers", id]) => {
            let body = json_object(req)?;
            let status = body
                .get("status")
                .and_then(Value::as_str)
                .and_then(CoverStatus::from_key)
                .ok_or_else(|| {
                    invalid(vec![FieldError::new(
                        "status",
                        "Use pending, accepted or rejected",
                    )])
                })?;
            let cover = app
                .store
                .set_cover_status(id_of(id)?, status)
                .map_err(store_error)?;
            Ok(Response::json(200, &cover))
        }
        (Delete, ["covers", id]) => {
            app.store.delete_cover(id_of(id)?).map_err(store_error)?;
            Ok(Response::new(204))
        }
        (Get, ["covers", id, "data"]) => {
            let (cover, data) = app
                .store
                .cover_data(id_of(id)?)
                .map_err(store_error)?
                .ok_or_else(not_found)?;
            Ok(image(&cover.content_type, data))
        }
        (Get, ["facets"]) => {
            let category = optional_category(req)?;
            let works = app.store.list_works().map_err(store_error)?;
            Ok(Response::json(200, &query::facets(&works, category)))
        }
        (Get, ["export"]) => {
            let mut bytes = Vec::new();
            archive::export(app.store.as_mut(), &mut bytes).map_err(store_error)?;
            Ok(Response::new(200)
                .with_header("Content-Type", "application/x-tar")
                .with_header(
                    "Content-Disposition",
                    "attachment; filename=\"media-inventory.tar\"",
                )
                .with_body(bytes))
        }
        (Get, ["export.csv"]) => {
            let category = optional_category(req)?.ok_or_else(|| {
                invalid(vec![FieldError::new(
                    "category",
                    "Choose a category: film_tv, book, graphic_novel, video_game or other",
                )])
            })?;
            let works = app.store.list_works().map_err(store_error)?;
            let mut bytes = Vec::new();
            archive::export_csv(&works, category, &mut bytes).map_err(|e| store_error(e.into()))?;
            Ok(Response::new(200)
                .with_header("Content-Type", "text/csv; charset=utf-8")
                .with_body(bytes))
        }
        (Post, ["import"]) => {
            let replace = match req.query_param("mode").unwrap_or("merge") {
                "merge" => false,
                "replace" => true,
                _ => {
                    return Err(invalid(vec![FieldError::new(
                        "mode",
                        "Use merge or replace",
                    )]));
                }
            };
            let report = app
                .store
                .import_archive(&mut std::io::Cursor::new(&req.body), replace)
                .map_err(store_error)?;
            Ok(Response::json(200, &report))
        }
        (Get, ["integrations"]) => {
            let list = app.settings.list_integrations().map_err(store_error)?;
            Ok(Response::json(200, &json!({ "items": list })))
        }
        (Post, ["integrations", id, "sync"]) => sync(app, req, id_of(id)?),
        (_, _) => {
            let known = ROUTES
                .iter()
                .any(|route| route_matches(route.path, segments));
            if known {
                Err(Response::problem(
                    405,
                    "Method not allowed",
                    "This address does not accept this method. See /api/v1/openapi.json.",
                    Value::Null,
                ))
            } else {
                Err(not_found())
            }
        }
    }
}

/// True if `segments` fit a documented path template.
pub fn route_matches(template: &str, segments: &[&str]) -> bool {
    let parts: Vec<&str> = template.split('/').filter(|s| !s.is_empty()).collect();
    parts.len() == segments.len()
        && parts
            .iter()
            .zip(segments)
            .all(|(p, s)| p.starts_with('{') || p == s)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn not_found() -> Response {
    Response::problem(
        404,
        "Not found",
        "Nothing exists at this address. It may have been deleted.",
        Value::Null,
    )
}

fn invalid(errors: Vec<FieldError>) -> Response {
    let detail = errors
        .iter()
        .map(|e| {
            if e.field.is_empty() {
                e.message.clone()
            } else {
                format!("{}: {}", e.field, e.message)
            }
        })
        .collect::<Vec<_>>()
        .join("; ");
    Response::problem(422, "Invalid data", &detail, json!({ "errors": errors }))
}

fn bad_request(detail: &str) -> Response {
    Response::problem(400, "Bad request", detail, Value::Null)
}

fn store_error(err: StoreError) -> Response {
    match err {
        StoreError::NotFound => not_found(),
        StoreError::Conflict { current_version } => Response::problem(
            412,
            "Version mismatch",
            "This was changed since you read it. Get it again and reapply your change.",
            json!({ "current_version": current_version }),
        ),
        StoreError::Invalid(errors) => invalid(errors),
        StoreError::Unsupported(what) => Response::problem(
            501,
            "Not supported",
            &format!("The data source does not support this: {what}"),
            Value::Null,
        ),
        StoreError::Backend(message) => {
            eprintln!("api error: {message}");
            Response::problem(502, "Data source error", &message, Value::Null)
        }
    }
}

fn id_of(raw: &str) -> Result<i64, Response> {
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(not_found)
}

fn load_work(app: &mut App, id: i64) -> Result<Work, Response> {
    app.store
        .get_work(id)
        .map_err(store_error)?
        .ok_or_else(not_found)
}

fn with_etag(response: Response, version: i64) -> Response {
    response.with_header("ETag", format!("\"v{version}\""))
}

/// Reads `If-Match: "v3"` (weak tags accepted).
fn if_match(req: &Request) -> Result<Option<i64>, Response> {
    let Some(raw) = req.header("if-match") else {
        return Ok(None);
    };
    let tag = raw.trim().trim_start_matches("W/").trim_matches('"');
    if tag == "*" {
        return Ok(None);
    }
    tag.strip_prefix('v')
        .and_then(|v| v.parse().ok())
        .map(Some)
        .ok_or_else(|| bad_request("If-Match must be an ETag from this API, like \"v3\""))
}

fn json_object(req: &Request) -> Result<Map<String, Value>, Response> {
    if !req.content_type().starts_with("application/json") && !req.body.is_empty() {
        return Err(Response::problem(
            415,
            "Unsupported media type",
            "Send JSON with Content-Type: application/json",
            Value::Null,
        ));
    }
    match serde_json::from_slice::<Value>(&req.body) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(bad_request("The body must be a JSON object")),
        Err(e) => Err(bad_request(&format!("The body is not valid JSON: {e}"))),
    }
}

fn optional_category(req: &Request) -> Result<Option<Category>, Response> {
    match req.query_param("category").filter(|c| !c.is_empty()) {
        None => Ok(None),
        Some(raw) => Category::from_key(raw).map(Some).ok_or_else(|| {
            invalid(vec![FieldError::new(
                "category",
                format!("Unknown category {raw:?}"),
            )])
        }),
    }
}

fn image(content_type: &str, data: Vec<u8>) -> Response {
    Response::new(200)
        .with_header("Content-Type", content_type.to_owned())
        .with_body(data)
}

fn image_body(req: &Request) -> Result<NewImage<'_>, Response> {
    let kind = ImageKind::sniff(&req.body).ok_or_else(|| {
        Response::problem(
            415,
            "Unsupported image",
            "Send the image bytes as the body: JPEG, PNG, GIF, WebP, AVIF or HEIC.",
            Value::Null,
        )
    })?;
    Ok(NewImage::new(&req.body, kind))
}

// ---------------------------------------------------------------------------
// Handlers
// ---------------------------------------------------------------------------

fn meta(app: &App) -> Response {
    Response::json(
        200,
        &json!({
            "name": crate::web::html::APP_NAME,
            "version": media_core::VERSION,
            "api_version": API_VERSION,
            "store": app.store.describe(),
            "capabilities": {
                "cover_generation": app.covers.is_some(),
                "integrations": cfg!(feature = "net"),
            },
        }),
    )
}

fn kind_json(kind: FieldKind, category: Category) -> Value {
    let options = |list: &[(&str, &str)]| -> Value {
        list.iter()
            .map(|(key, label)| json!({ "value": key, "label": label }))
            .collect()
    };
    match kind {
        FieldKind::Text { max } => json!({ "type": "text", "max_length": max }),
        FieldKind::LongText { max } => json!({ "type": "long_text", "max_length": max }),
        FieldKind::Number { min, max } => {
            json!({ "type": "number", "minimum": min, "maximum": max })
        }
        FieldKind::Year => json!({ "type": "year" }),
        FieldKind::Date => json!({ "type": "date", "format": "YYYY-MM-DD" }),
        FieldKind::Flag => json!({ "type": "flag" }),
        FieldKind::Choice(list) => json!({ "type": "choice", "options": options(list) }),
        FieldKind::Format => {
            let list: Vec<Value> = category
                .formats()
                .iter()
                .map(|f| json!({ "value": f.key(), "label": f.label(), "digital": f.is_digital() }))
                .collect();
            json!({ "type": "choice", "options": list })
        }
        FieldKind::Storefront => {
            json!({ "type": "choice", "options": options(category.storefronts()) })
        }
        FieldKind::List => json!({ "type": "list" }),
    }
}

fn field_json(spec: &FieldSpec, category: Category) -> Value {
    let applies = match spec.applies {
        media_core::model::Applies::Always => json!("always"),
        media_core::model::Applies::Physical => json!("physical"),
        media_core::model::Applies::Storefront => json!("storefront"),
        media_core::model::Applies::Formats(list) => {
            json!(list.iter().map(|f| f.key()).collect::<Vec<_>>())
        }
    };
    let mut field = json!({
        "key": spec.key,
        "label": spec.label,
        "required": spec.required,
        "applies_to": applies,
        "kind": kind_json(spec.kind, category),
    });
    if !spec.hint.is_empty() {
        field["hint"] = json!(spec.hint);
    }
    field
}

/// The schema of every category, so clients can build forms from it.
pub fn categories() -> Value {
    let items: Vec<Value> = Category::ALL
        .iter()
        .map(|&c| {
            json!({
                "key": c.key(),
                "label": c.label(),
                "plural": c.plural(),
                "work_fields": c.work_fields().iter().map(|f| field_json(f, c)).collect::<Vec<_>>(),
                "copy_fields": c.copy_fields().iter().map(|f| field_json(f, c)).collect::<Vec<_>>(),
                "genre_suggestions": c.genre_suggestions(),
            })
        })
        .collect();
    let platforms: Vec<Value> = media_core::model::PLATFORM_GROUPS
        .iter()
        .map(|(group, list)| json!({ "group": group, "platforms": list }))
        .collect();
    let conditions: Vec<Value> = media_core::model::CONDITIONS
        .iter()
        .map(|(k, l)| json!({ "value": k, "label": l }))
        .collect();
    json!({ "items": items, "platform_suggestions": platforms, "conditions": conditions })
}

fn list_works(app: &mut App, req: &Request) -> ApiResult {
    let q = crate::web::pages::query_from(&req.query);
    let limit = match req.query_param("limit") {
        None => DEFAULT_LIMIT,
        Some(raw) => raw
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=MAX_LIMIT).contains(n))
            .ok_or_else(|| {
                invalid(vec![FieldError::new(
                    "limit",
                    format!("Use a number from 1 to {MAX_LIMIT}"),
                )])
            })?,
    };
    let offset = match req.query_param("cursor") {
        None | Some("") => 0,
        Some(raw) => raw
            .parse::<usize>()
            .map_err(|_| bad_request("Unknown cursor; use next_cursor from the last page"))?,
    };
    let works = query::run(app.store.list_works().map_err(store_error)?, &q);
    let total = works.len();
    let items: Vec<Work> = works.into_iter().skip(offset).take(limit).collect();
    let next = offset + items.len();
    let next_cursor = (next < total).then(|| next.to_string());
    Ok(Response::json(
        200,
        &json!({ "items": items, "total": total, "next_cursor": next_cursor }),
    ))
}

/// Validates the `copies` array of a new work.
fn copies_from(
    category: Category,
    body: &Map<String, Value>,
) -> Result<Vec<media_core::model::CopyInput>, Vec<FieldError>> {
    let Some(raw) = body.get("copies") else {
        return Ok(Vec::new());
    };
    let Some(list) = raw.as_array() else {
        return Err(vec![FieldError::new("copies", "Must be a list of copies")]);
    };
    let mut copies = Vec::new();
    let mut errors = Vec::new();
    for (i, item) in list.iter().enumerate() {
        let prefix = format!("copies[{i}].");
        match item.as_object() {
            Some(draft) => match validate_copy(category, draft, &prefix, true) {
                Ok(c) => copies.push(c),
                Err(e) => errors.extend(e),
            },
            None => errors.push(FieldError::new(format!("copies[{i}]"), "Must be an object")),
        }
    }
    if errors.is_empty() {
        Ok(copies)
    } else {
        Err(errors)
    }
}

fn create_work(app: &mut App, req: &Request) -> ApiResult {
    let body = json_object(req)?;
    let category = body
        .get("category")
        .and_then(Value::as_str)
        .and_then(Category::from_key)
        .ok_or_else(|| {
            invalid(vec![FieldError::new(
                "category",
                "Choose a category: film_tv, book, graphic_novel, video_game or other",
            )])
        })?;
    let work = validate_work(category, &body, "", true);
    let copies = copies_from(category, &body);
    let (work, copies) = match (work, copies) {
        (Ok(w), Ok(c)) => (w, c),
        (w, c) => {
            let mut errors = w.err().unwrap_or_default();
            errors.extend(c.err().unwrap_or_default());
            return Err(invalid(errors));
        }
    };
    let created = app.store.create_work(&work, &copies).map_err(store_error)?;
    Ok(with_etag(Response::json(201, &created), created.version)
        .with_header("Location", format!("/api/v1/works/{}", created.id)))
}

/// The category may be repeated in a body, but not changed.
fn check_category(body: &Map<String, Value>, category: Category) -> Result<(), Response> {
    match body.get("category").and_then(Value::as_str) {
        Some(raw) if Category::from_key(raw) != Some(category) => {
            Err(invalid(vec![FieldError::new(
                "category",
                "A work's category cannot be changed. Create a new work instead.",
            )]))
        }
        _ => Ok(()),
    }
}

fn update_work(app: &mut App, req: &Request, id: i64, merge: bool) -> ApiResult {
    let version = if_match(req)?;
    let body = json_object(req)?;
    let existing = load_work(app, id)?;
    check_category(&body, existing.category)?;
    let draft: Draft = if merge {
        let mut d = existing.to_draft();
        d.extend(body);
        d
    } else {
        body
    };
    let input = validate_work(existing.category, &draft, "", true).map_err(invalid)?;
    let work = app
        .store
        .update_work(id, &input, version)
        .map_err(store_error)?;
    Ok(with_etag(Response::json(200, &work), work.version))
}

fn add_copy(app: &mut App, req: &Request, work_id: i64) -> ApiResult {
    let body = json_object(req)?;
    let work = load_work(app, work_id)?;
    let input = validate_copy(work.category, &body, "", true).map_err(invalid)?;
    let copy = app.store.add_copy(work_id, &input).map_err(store_error)?;
    Ok(with_etag(Response::json(201, &copy), copy.version)
        .with_header("Location", format!("/api/v1/copies/{}", copy.id)))
}

fn update_copy(app: &mut App, req: &Request, id: i64, merge: bool) -> ApiResult {
    let version = if_match(req)?;
    let body = json_object(req)?;
    let existing = app
        .store
        .get_copy(id)
        .map_err(store_error)?
        .ok_or_else(not_found)?;
    let work = load_work(app, existing.work_id)?;
    let draft: Draft = if merge {
        let mut d = existing.to_draft();
        d.extend(body);
        d
    } else {
        body
    };
    let input = validate_copy(work.category, &draft, "", true).map_err(invalid)?;
    let copy = app
        .store
        .update_copy(id, &input, version)
        .map_err(store_error)?;
    Ok(with_etag(Response::json(200, &copy), copy.version))
}

fn add_photo(app: &mut App, req: &Request, copy_id: i64) -> ApiResult {
    let mut image = image_body(req)?;
    let name = req.query_param("name");
    let alt = req.query_param("alt");
    if alt.is_some_and(|a| a.chars().count() > 500) {
        return Err(invalid(vec![FieldError::new(
            "alt",
            "Must be 500 characters or fewer",
        )]));
    }
    image.original_name = name.filter(|n| !n.is_empty());
    image.alt_text = alt.filter(|a| !a.is_empty());
    let photo = app.store.add_photo(copy_id, &image).map_err(store_error)?;
    Ok(Response::json(201, &photo).with_header("Location", format!("/api/v1/photos/{}", photo.id)))
}

fn add_cover(app: &mut App, req: &Request, work_id: i64) -> ApiResult {
    let image = image_body(req)?;
    let source = match req.query_param("source") {
        None => CoverSource::Upload,
        Some(raw) => CoverSource::from_key(raw).ok_or_else(|| {
            invalid(vec![FieldError::new(
                "source",
                "Use upload, generated or integration",
            )])
        })?,
    };
    let status = match req.query_param("status") {
        None => CoverStatus::Accepted,
        Some(raw) => CoverStatus::from_key(raw).ok_or_else(|| {
            invalid(vec![FieldError::new(
                "status",
                "Use pending, accepted or rejected",
            )])
        })?,
    };
    let source_photo_id = match req.query_param("source_photo_id") {
        None => None,
        Some(raw) => Some(raw.parse::<i64>().map_err(|_| {
            invalid(vec![FieldError::new(
                "source_photo_id",
                "Must be a photo id",
            )])
        })?),
    };
    let cover = app
        .store
        .add_cover(
            work_id,
            &image,
            &NewCover {
                source,
                source_photo_id,
                generator: req.query_param("generator").map(str::to_owned),
                status,
            },
        )
        .map_err(store_error)?;
    Ok(Response::json(201, &cover).with_header("Location", format!("/api/v1/covers/{}", cover.id)))
}

fn generate_cover(app: &mut App, photo_id: i64) -> ApiResult {
    let Some(generator) = app.covers.clone() else {
        return Err(Response::problem(
            501,
            "No cover generator",
            "This server has no cover generator. Set MEDIA_COVER_GENERATOR to enable it.",
            Value::Null,
        ));
    };
    let cover =
        media_core::covers::generate_from_photo(app.store.as_mut(), generator.as_ref(), photo_id)
            .map_err(store_error)?;
    Ok(Response::json(201, &cover).with_header("Location", format!("/api/v1/covers/{}", cover.id)))
}

#[cfg(feature = "net")]
fn sync(app: &mut App, req: &Request, id: i64) -> ApiResult {
    let config = app
        .settings
        .get_integration(id)
        .map_err(store_error)?
        .ok_or_else(not_found)?;
    let import = matches!(req.query_param("import"), Some("yes" | "true" | "1"));
    match media_core::integrations::sync(app.store.as_mut(), &config, import) {
        Ok(report) => {
            app.settings
                .record_sync(id, &report.summary())
                .map_err(store_error)?;
            Ok(Response::json(200, &report))
        }
        Err(err) => {
            let _ = app.settings.record_sync(id, &format!("failed: {err}"));
            Err(store_error(err))
        }
    }
}

#[cfg(not(feature = "net"))]
fn sync(_app: &mut App, _req: &Request, _id: i64) -> ApiResult {
    Err(Response::problem(
        501,
        "Not supported",
        "This server was built without network features.",
        Value::Null,
    ))
}
