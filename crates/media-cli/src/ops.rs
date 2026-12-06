//! Inventory operations shared by the CLI and the MCP server. Validation is
//! the same code the web app and API use.

use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::Path;

use media_core::archive::{self, ImportReport, Manifest};
use media_core::model::{
    Category, Copy, Cover, CoverStatus, Draft, FieldError, Photo, Work, validate_copy,
    validate_work,
};
use media_core::photos::ImageKind;
use media_core::query::{self, WorkQuery};
use media_core::store::{NewImage, StoreError};
use serde_json::{Value, json};

use crate::source::Source;

pub type Result<T> = std::result::Result<T, StoreError>;

fn invalid(field: &str, message: impl Into<String>) -> StoreError {
    StoreError::Invalid(vec![FieldError::new(field, message)])
}

pub fn parse_category(raw: &str) -> Result<Category> {
    Category::from_key(raw).ok_or_else(|| {
        invalid(
            "category",
            format!(
                "unknown category {raw:?}: use film_tv, book, graphic_novel, video_game or other"
            ),
        )
    })
}

fn get_work(source: &mut Source, id: i64) -> Result<Work> {
    source.store().get_work(id)?.ok_or(StoreError::NotFound)
}

/// Searches or lists works; `limit` 0 means all.
pub fn search(source: &mut Source, query: &WorkQuery, limit: usize) -> Result<(usize, Vec<Work>)> {
    let works = query::run(source.store().list_works()?, query);
    let total = works.len();
    let take = if limit == 0 { total } else { limit };
    Ok((total, works.into_iter().take(take).collect()))
}

pub fn show(source: &mut Source, id: i64) -> Result<Work> {
    get_work(source, id)
}

pub fn facets(source: &mut Source, category: Option<Category>) -> Result<query::Facets> {
    let works = source.store().list_works()?;
    Ok(query::facets(&works, category))
}

/// Creates a work with copies from raw field values (strings or JSON).
pub fn create_work(
    source: &mut Source,
    category: Category,
    fields: &Draft,
    copies: &[Draft],
) -> Result<Work> {
    let mut errors = Vec::new();
    let work = validate_work(category, fields, "", true)
        .map_err(|e| errors.extend(e))
        .ok();
    let mut inputs = Vec::new();
    for (i, copy) in copies.iter().enumerate() {
        match validate_copy(category, copy, &format!("copies[{i}]."), true) {
            Ok(c) => inputs.push(c),
            Err(e) => errors.extend(e),
        }
    }
    match work {
        Some(work) if errors.is_empty() => source.store().create_work(&work, &inputs),
        _ => Err(StoreError::Invalid(errors)),
    }
}

/// Changes some fields of a work, keeping the rest.
pub fn update_work(
    source: &mut Source,
    id: i64,
    changes: &Draft,
    version: Option<i64>,
) -> Result<Work> {
    let existing = get_work(source, id)?;
    if let Some(raw) = changes.get("category").and_then(Value::as_str)
        && Category::from_key(raw) != Some(existing.category)
    {
        return Err(invalid("category", "a work's category cannot be changed"));
    }
    let mut draft = existing.to_draft();
    draft.extend(changes.clone());
    let input = validate_work(existing.category, &draft, "", true).map_err(StoreError::Invalid)?;
    source.store().update_work(id, &input, version)
}

pub fn add_copy(source: &mut Source, work_id: i64, fields: &Draft) -> Result<Copy> {
    let work = get_work(source, work_id)?;
    let input = validate_copy(work.category, fields, "", true).map_err(StoreError::Invalid)?;
    source.store().add_copy(work_id, &input)
}

pub fn update_copy(
    source: &mut Source,
    id: i64,
    changes: &Draft,
    version: Option<i64>,
) -> Result<Copy> {
    let existing = source.store().get_copy(id)?.ok_or(StoreError::NotFound)?;
    let work = get_work(source, existing.work_id)?;
    let mut draft = existing.to_draft();
    draft.extend(changes.clone());
    let input = validate_copy(work.category, &draft, "", true).map_err(StoreError::Invalid)?;
    source.store().update_copy(id, &input, version)
}

pub fn delete_work(source: &mut Source, id: i64) -> Result<Work> {
    let work = get_work(source, id)?;
    source.store().delete_work(id)?;
    Ok(work)
}

pub fn delete_copy(source: &mut Source, id: i64) -> Result<Copy> {
    let copy = source.store().get_copy(id)?.ok_or(StoreError::NotFound)?;
    source.store().delete_copy(id)?;
    Ok(copy)
}

/// Adds a photo from a file on this computer.
pub fn add_photo(
    source: &mut Source,
    copy_id: i64,
    path: &Path,
    alt_text: Option<&str>,
) -> Result<Photo> {
    let data = std::fs::read(path)
        .map_err(|e| invalid("path", format!("cannot read {}: {e}", path.display())))?;
    let kind = ImageKind::sniff(&data).ok_or_else(|| {
        invalid(
            "path",
            format!(
                "{} is not a JPEG, PNG, GIF, WebP, AVIF or HEIC image",
                path.display()
            ),
        )
    })?;
    if alt_text.is_some_and(|a| a.chars().count() > 500) {
        return Err(invalid("alt_text", "must be 500 characters or fewer"));
    }
    let name = path.file_name().and_then(|n| n.to_str());
    source.store().add_photo(
        copy_id,
        &NewImage {
            original_name: name,
            alt_text: alt_text.filter(|a| !a.trim().is_empty()),
            ..NewImage::new(&data, kind)
        },
    )
}

pub fn set_photo_alt(source: &mut Source, photo_id: i64, alt_text: Option<&str>) -> Result<Photo> {
    source.store().set_photo_alt(photo_id, alt_text)
}

/// Makes a cover from a photo; it waits as pending until accepted.
pub fn generate_cover(source: &mut Source, photo_id: i64) -> Result<Cover> {
    match source {
        Source::Remote(remote) => {
            let response = remote.api().request(
                "POST",
                &format!("/photos/{photo_id}/generate-cover"),
                None,
                None,
                None,
            )?;
            response.json().map_err(StoreError::Backend)
        }
        Source::Local(local) => {
            let generator = Source::local_cover_generator()
                .map_err(StoreError::Unsupported)?
                .ok_or_else(|| {
                    StoreError::Unsupported("cover generation: set MEDIA_COVER_GENERATOR".into())
                })?;
            media_core::covers::generate_from_photo(local, generator.as_ref(), photo_id)
        }
    }
}

pub fn set_cover_status(source: &mut Source, cover_id: i64, status: CoverStatus) -> Result<Cover> {
    source.store().set_cover_status(cover_id, status)
}

pub fn export_archive(source: &mut Source, path: &Path) -> Result<Manifest> {
    let mut out = BufWriter::new(File::create(path)?);
    let manifest = archive::export(source.store(), &mut out)?;
    out.flush()?;
    Ok(manifest)
}

pub fn export_csv(source: &mut Source, category: Category, out: &mut dyn Write) -> Result<()> {
    let works = source.store().list_works()?;
    archive::export_csv(&works, category, out)?;
    Ok(())
}

pub fn import_archive(source: &mut Source, path: &Path, replace: bool) -> Result<ImportReport> {
    let mut reader = BufReader::new(File::open(path)?);
    source.store().import_archive(&mut reader, replace)
}

/// Connected services: from the server, or the local settings.
pub fn list_integrations(source: &mut Source) -> Result<Value> {
    match source {
        Source::Remote(remote) => remote.api().get("/integrations"),
        Source::Local(local) => {
            use media_core::store::Settings;
            Ok(json!({ "items": local.list_integrations()? }))
        }
    }
}

pub fn sync_integration(source: &mut Source, id: i64, import: bool) -> Result<Value> {
    match source {
        Source::Remote(remote) => {
            let path = format!(
                "/integrations/{id}/sync{}",
                if import { "?import=yes" } else { "" }
            );
            let response = remote.api().request("POST", &path, None, None, None)?;
            response.json().map_err(StoreError::Backend)
        }
        Source::Local(local) => {
            use media_core::store::Settings;
            let config = local.get_integration(id)?.ok_or(StoreError::NotFound)?;
            let report = media_core::integrations::sync(local, &config, import);
            let status = match &report {
                Ok(r) => r.summary(),
                Err(e) => format!("failed: {e}"),
            };
            local.record_sync(id, &status)?;
            Ok(serde_json::to_value(report?)?)
        }
    }
}
