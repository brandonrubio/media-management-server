//! Cover images made from photos ("cover generation"). This is a scaffold:
//! the interface, storage and review flow are built, the AI model is not.
//!
//! A generator receives a phone photo of a cover plus what we know about
//! the title, and returns a clean, flat, high-resolution cover image. The
//! intended pipeline (see `docs/covers.md`): find and crop the cover,
//! correct perspective, remove glare and shadows, restore and upscale, then
//! a generative clean-up constrained to the photo, and finally a fidelity
//! check that the text on the result matches the title and creators.
//!
//! Generators are pluggable, so people can run their own model:
//!
//! - `none` (default): the feature is hidden.
//! - `http(s)://…`: any service speaking the small protocol in
//!   [`HttpGenerator`].
//! - `passthrough`: returns the photo unchanged. No AI; for trying the
//!   review flow and for tests.
//!
//! Generated covers always start as *pending*; the person reviews them next
//! to the original photo and accepts or rejects them. The original photo is
//! never changed. Where each cover came from is recorded privately (source,
//! source photo, generator name and version) so it can be regenerated later.

use std::sync::Arc;

use serde::Serialize;

use crate::model::{Category, Cover, CoverSource, CoverStatus, Format, Work};
use crate::photos::ImageKind;
use crate::store::{NewCover, NewImage, Store, StoreError};

/// What the generator should know about the title. A generator must render
/// these exactly when it redraws text, and must not invent other text.
#[derive(Clone, Debug, Serialize)]
pub struct CoverHints {
    pub title: String,
    pub creators: Vec<String>,
    pub year: Option<i64>,
    pub category: Category,
    pub format: Format,
    /// Series, publisher, studio and similar, when known.
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl CoverHints {
    pub fn for_work(work: &Work, format: Format) -> Self {
        let mut extra = serde_json::Map::new();
        for key in [
            "series",
            "series_number",
            "volume",
            "publisher",
            "studio",
            "season",
        ] {
            if let Some(v) = work.details.get(key) {
                extra.insert(key.to_owned(), v.clone());
            }
        }
        Self {
            title: work.title.clone(),
            creators: work.creators.clone(),
            year: work.year,
            category: work.category,
            format,
            extra,
        }
    }
}

/// A generated image.
#[derive(Debug)]
pub struct GeneratedCover {
    pub data: Vec<u8>,
    pub kind: ImageKind,
    /// Name and version of the model or service, e.g. `covermaker 0.3`.
    pub generator: String,
}

/// Turns a photo of a cover into a cover image.
pub trait CoverGenerator: Send + Sync {
    /// Short description shown in settings.
    fn describe(&self) -> String;
    fn generate(
        &self,
        photo: &[u8],
        kind: ImageKind,
        hints: &CoverHints,
    ) -> Result<GeneratedCover, String>;
}

/// Parses the `MEDIA_COVER_GENERATOR` value. `None` means the feature is off.
pub fn from_setting(
    setting: &str,
    token: Option<String>,
) -> Result<Option<Arc<dyn CoverGenerator>>, String> {
    let setting = setting.trim();
    match setting {
        "" | "none" | "off" => Ok(None),
        "passthrough" => Ok(Some(Arc::new(Passthrough))),
        url if url.starts_with("http://") || url.starts_with("https://") => {
            #[cfg(feature = "net")]
            {
                Ok(Some(Arc::new(HttpGenerator::new(url, token))))
            }
            #[cfg(not(feature = "net"))]
            {
                let _ = token;
                Err("HTTP cover generators need the `net` feature".into())
            }
        }
        other => Err(format!(
            "unknown cover generator {other:?}: use none, passthrough or an http(s):// URL"
        )),
    }
}

/// Returns the photo unchanged. No AI: for trying out the review flow.
pub struct Passthrough;

impl CoverGenerator for Passthrough {
    fn describe(&self) -> String {
        "Passthrough (no AI: uses the photo as it is, for testing)".into()
    }

    fn generate(
        &self,
        photo: &[u8],
        kind: ImageKind,
        _hints: &CoverHints,
    ) -> Result<GeneratedCover, String> {
        Ok(GeneratedCover {
            data: photo.to_vec(),
            kind,
            generator: "passthrough".into(),
        })
    }
}

/// A cover generator reached over HTTP.
///
/// Protocol: `POST <url>` with `multipart/form-data` holding `photo` (the
/// image file) and `hints` (JSON, see [`CoverHints`]), and
/// `Authorization: Bearer <token>` when a token is configured. The answer is
/// `200` with an `image/jpeg`, `image/png` or `image/webp` body; an
/// `X-Generator` header names the model and version. Any other status is a
/// failure whose body is shown as the reason.
#[cfg(feature = "net")]
pub struct HttpGenerator {
    url: String,
    token: Option<String>,
    http: crate::client::HttpClient,
}

#[cfg(feature = "net")]
impl HttpGenerator {
    pub fn new(url: &str, token: Option<String>) -> Self {
        Self {
            url: url.to_owned(),
            token,
            // Image models can be slow.
            http: crate::client::HttpClient::new(std::time::Duration::from_secs(180)),
        }
    }
}

#[cfg(feature = "net")]
impl CoverGenerator for HttpGenerator {
    fn describe(&self) -> String {
        let host = self.url.split('/').nth(2).unwrap_or(&self.url);
        format!("Cover generator service at {host}")
    }

    fn generate(
        &self,
        photo: &[u8],
        kind: ImageKind,
        hints: &CoverHints,
    ) -> Result<GeneratedCover, String> {
        let boundary = format!("----media-inventory-{}", crate::token::random_hex(12));
        let mut body = Vec::new();
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"photo.{}\"\r\nContent-Type: {}\r\n\r\n",
                kind.extension(),
                kind.mime_type()
            )
            .as_bytes(),
        );
        body.extend_from_slice(photo);
        body.extend_from_slice(
            format!("\r\n--{boundary}\r\nContent-Disposition: form-data; name=\"hints\"\r\nContent-Type: application/json\r\n\r\n").as_bytes(),
        );
        body.extend_from_slice(&serde_json::to_vec(hints).map_err(|e| e.to_string())?);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

        let content_type = format!("multipart/form-data; boundary={boundary}");
        let auth = self.token.as_ref().map(|t| format!("Bearer {t}"));
        let mut headers = vec![
            ("Content-Type", content_type.as_str()),
            ("Accept", "image/*"),
        ];
        if let Some(auth) = &auth {
            headers.push(("Authorization", auth));
        }
        let response = self.http.send("POST", &self.url, &headers, Some(&body))?;
        if !response.is_success() {
            let reason = String::from_utf8_lossy(&response.body);
            let reason: String = reason.chars().take(300).collect();
            return Err(format!(
                "the cover generator answered {}: {reason}",
                response.status
            ));
        }
        let kind = ImageKind::sniff(&response.body)
            .ok_or("the cover generator did not return an image")?;
        Ok(GeneratedCover {
            data: response.body,
            kind,
            generator: self.describe(),
        })
    }
}

/// Generates a cover from a stored photo and saves it as pending review.
pub fn generate_from_photo(
    store: &mut dyn Store,
    generator: &dyn CoverGenerator,
    photo_id: i64,
) -> Result<Cover, StoreError> {
    let (photo, data) = store.photo_data(photo_id)?.ok_or(StoreError::NotFound)?;
    let copy = store.get_copy(photo.copy_id)?.ok_or(StoreError::NotFound)?;
    let work = store.get_work(copy.work_id)?.ok_or(StoreError::NotFound)?;
    let kind = ImageKind::sniff(&data)
        .ok_or_else(|| StoreError::Backend("the photo is not a supported image".into()))?;
    let hints = CoverHints::for_work(&work, copy.format);
    let generated = generator
        .generate(&data, kind, &hints)
        .map_err(|e| StoreError::Backend(format!("cover generation failed: {e}")))?;
    store.add_cover(
        work.id,
        &NewImage::new(&generated.data, generated.kind),
        &NewCover {
            source: CoverSource::Generated,
            source_photo_id: Some(photo_id),
            generator: Some(generated.generator),
            status: CoverStatus::Pending,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::sqlite::SqliteStore;
    use crate::store::sqlite::tests::{TempDir, copy_input, work_input};

    #[test]
    fn generates_pending_cover_from_photo() {
        let dir = TempDir::new();
        let mut store = SqliteStore::open_in_memory(&dir.0).unwrap();
        let work = store
            .create_work(
                &work_input(Category::Book, &[("title", "Dune")]),
                &[copy_input(Category::Book, &[("format", "paperback")])],
            )
            .unwrap();
        let photo = store
            .add_photo(
                work.copies[0].id,
                &NewImage::new(b"\xFF\xD8\xFF\xE0jpeg", ImageKind::Jpeg),
            )
            .unwrap();
        let generator = from_setting("passthrough", None).unwrap().unwrap();
        let cover = generate_from_photo(&mut store, generator.as_ref(), photo.id).unwrap();
        assert_eq!(cover.status, CoverStatus::Pending);
        assert_eq!(cover.source_photo_id, Some(photo.id));
        assert!(store.get_work(work.id).unwrap().unwrap().cover().is_none());
        assert!(from_setting("none", None).unwrap().is_none());
        assert!(from_setting("magic", None).is_err());
    }
}
