//! Photo autofill: fill in the add form from photos of the front, back and
//! spine of a book, disc case or game box.
//!
//! A [`PhotoReader`] (an AI model) reads the photos and answers with field
//! values shaped by [`reading_schema`], which is built from the category's
//! own fields, so it can only fill fields that exist. The answer is then
//! cleaned ([`clean_reading`]): unknown keys and out-of-range values are
//! dropped and the barcode's check digit is verified. For books, a valid
//! ISBN is looked up ([`crate::isbn::BookLookup`]) and those values win.
//!
//! Readers are pluggable, like cover generators:
//!
//! - `none` (default): the feature is hidden.
//! - `demo`: no AI; always suggests the same sample title. For trying the
//!   flow and for tests.
//! - `anthropic`: Claude, through the Anthropic API ([`AnthropicReader`]).
//! - `http(s)://…`: any service speaking the protocol in [`HttpReader`],
//!   e.g. a local model on your own hardware.
//!
//! Nothing is saved by autofill: it only proposes values that the person
//! checks on the form before adding the title.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::isbn::{self, BookLookup};
use crate::model::{Category, Draft, FieldKind, FieldSpec};
use crate::photos::ImageKind;

/// Which side of the item a photo shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Front,
    Back,
    Spine,
}

impl Side {
    pub const ALL: [Self; 3] = [Self::Front, Self::Back, Self::Spine];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Front => "front",
            Self::Back => "back",
            Self::Spine => "spine",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Front => "Front",
            Self::Back => "Back",
            Self::Spine => "Spine",
        }
    }
}

/// One photo to read.
#[derive(Clone, Debug)]
pub struct ScanPhoto {
    pub side: Side,
    pub data: Vec<u8>,
    pub kind: ImageKind,
}

/// Where a suggested value came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// Read from the photos by the AI.
    Photos,
    /// Looked up by ISBN on Open Library.
    OpenLibrary,
}

/// Proposed field values. Nothing here has been saved.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Suggestion {
    /// Work fields, keyed by field key.
    pub work: Draft,
    /// Copy fields, keyed by field key.
    pub copy: Draft,
    /// Where each value came from, keyed by form control name: the field
    /// key for work fields, `copy_` + key for copy fields.
    pub sources: BTreeMap<String, Source>,
    /// Things the person should know, e.g. an unreadable barcode.
    pub notes: Vec<String>,
}

impl Suggestion {
    /// How many fields were filled in.
    pub fn len(&self) -> usize {
        self.work.len() + self.copy.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Reads photos and answers with a JSON object shaped by
/// [`reading_schema`]: `{"work": {…}, "copy": {…}, "barcode": "…"}`.
pub trait PhotoReader: Send + Sync {
    /// Short description shown in settings.
    fn describe(&self) -> String;
    fn read(&self, category: Category, photos: &[ScanPhoto]) -> Result<Value, String>;
}

/// A reader plus an optional book lookup: what the server holds.
pub struct Autofill {
    reader: Arc<dyn PhotoReader>,
    lookup: Option<Arc<dyn BookLookup>>,
}

impl Autofill {
    pub fn new(reader: Arc<dyn PhotoReader>, lookup: Option<Arc<dyn BookLookup>>) -> Self {
        Self { reader, lookup }
    }

    pub fn describe(&self) -> String {
        match &self.lookup {
            Some(lookup) => format!(
                "{}, with book lookups on {}",
                self.reader.describe(),
                lookup.name()
            ),
            None => self.reader.describe(),
        }
    }

    /// Reads the photos and returns cleaned suggestions.
    pub fn suggest(&self, category: Category, photos: &[ScanPhoto]) -> Result<Suggestion, String> {
        if photos.is_empty() {
            return Err("Take or choose at least one photo".into());
        }
        let reading = self.reader.read(category, photos)?;
        let mut suggestion = clean_reading(category, &reading);
        let isbn = suggestion
            .copy
            .get("identifier")
            .and_then(Value::as_str)
            .filter(|code| isbn::is_isbn(code))
            .map(str::to_owned);
        if let (Some(isbn), Some(lookup)) = (isbn, &self.lookup)
            && matches!(category, Category::Book | Category::GraphicNovel)
            && let Some(found) = lookup.lookup(&isbn, category)
        {
            merge_lookup(&mut suggestion, category, found, lookup.name());
        }
        Ok(suggestion)
    }
}

/// Puts looked-up work fields over the ones read from the photos.
fn merge_lookup(suggestion: &mut Suggestion, category: Category, found: Draft, name: &str) {
    let mut count = 0;
    for (key, value) in found {
        if category
            .work_fields()
            .iter()
            .any(|f| f.key == key && fillable(f))
        {
            suggestion.sources.insert(key.clone(), Source::OpenLibrary);
            suggestion.work.insert(key, value);
            count += 1;
        }
    }
    if count > 0 {
        suggestion
            .notes
            .push(format!("Some details were looked up on {name} by ISBN."));
    }
}

/// Fields the AI should not fill: they are about the person's own copy,
/// not what is printed on it. The barcode is asked for separately.
fn fillable(spec: &FieldSpec) -> bool {
    !matches!(spec.key, "notes" | "condition" | "location" | "identifier")
}

fn nullable(schema: Value) -> Value {
    json!({"anyOf": [schema, {"type": "null"}]})
}

fn field_schema(category: Category, spec: &FieldSpec) -> Value {
    let keys = |list: &[(&str, &str)]| -> Vec<String> {
        list.iter().map(|(k, _)| (*k).to_owned()).collect()
    };
    let inner = match spec.kind {
        FieldKind::Text { .. } | FieldKind::LongText { .. } => json!({"type": "string"}),
        FieldKind::Date => json!({"type": "string", "description": "YYYY-MM-DD"}),
        FieldKind::Number { .. } | FieldKind::Year => json!({"type": "integer"}),
        FieldKind::Flag => json!({"type": "boolean"}),
        FieldKind::List => json!({"type": "array", "items": {"type": "string"}}),
        FieldKind::Choice(list) => json!({"type": "string", "enum": keys(list)}),
        FieldKind::Storefront => json!({"type": "string", "enum": keys(category.storefronts())}),
        FieldKind::Format => {
            let formats: Vec<&str> = category.formats().iter().map(|f| f.key()).collect();
            json!({"type": "string", "enum": formats})
        }
    };
    let mut description = spec.label.to_owned();
    if !spec.hint.is_empty() {
        description.push_str(". ");
        description.push_str(spec.hint);
    }
    let mut schema = nullable(inner);
    schema["description"] = Value::String(description);
    schema
}

fn object_schema(category: Category, fields: &[FieldSpec]) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for spec in fields.iter().filter(|f| fillable(f)) {
        properties.insert(spec.key.to_owned(), field_schema(category, spec));
        required.push(Value::String(spec.key.to_owned()));
    }
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

/// The JSON Schema a reader's answer must match, built from the category's
/// fields. Every property is required and nullable.
pub fn reading_schema(category: Category) -> Value {
    json!({
        "type": "object",
        "properties": {
            "work": object_schema(category, category.work_fields()),
            "copy": object_schema(category, category.copy_fields()),
            "barcode": nullable(json!({
                "type": "string",
                "description": "The digits printed under the barcode, or the ISBN printed near it, exactly as printed.",
            })),
        },
        "required": ["work", "copy", "barcode"],
        "additionalProperties": false,
    })
}

const MAX_LIST_ITEMS: usize = 50;
const MAX_LIST_ITEM_CHARS: usize = 200;

fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn as_int(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn in_list<'a>(s: &str, mut keys: impl Iterator<Item = &'a str>) -> bool {
    keys.any(|k| k == s)
}

/// One cleaned value, or `None` to leave the field empty.
fn clean_value(category: Category, spec: &FieldSpec, value: &Value) -> Option<Value> {
    let text = || value.as_str().map(str::trim).filter(|s| !s.is_empty());
    match spec.kind {
        FieldKind::Text { max } | FieldKind::LongText { max } => {
            text().map(|s| Value::String(truncate(s, max)))
        }
        FieldKind::Date => text()
            .filter(|s| s.len() == 10 && s.as_bytes()[4] == b'-' && s.as_bytes()[7] == b'-')
            .map(|s| Value::String(s.to_owned())),
        FieldKind::Year => as_int(value)
            .filter(|y| (1000..=2200).contains(y))
            .map(Value::from),
        FieldKind::Number { min, max } => as_int(value)
            .filter(|n| (min..=max).contains(n))
            .map(Value::from),
        FieldKind::Flag => (value.as_bool() == Some(true)).then_some(Value::Bool(true)),
        FieldKind::List => {
            let items: Vec<Value> = value
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .take(MAX_LIST_ITEMS)
                .map(|s| Value::String(truncate(s, MAX_LIST_ITEM_CHARS)))
                .collect();
            (!items.is_empty()).then_some(Value::Array(items))
        }
        FieldKind::Choice(list) => text()
            .filter(|s| in_list(s, list.iter().map(|(k, _)| *k)))
            .map(|s| Value::String(s.to_owned())),
        FieldKind::Storefront => text()
            .filter(|s| in_list(s, category.storefronts().iter().map(|(k, _)| *k)))
            .map(|s| Value::String(s.to_owned())),
        FieldKind::Format => text()
            .filter(|s| in_list(s, category.formats().iter().map(|f| f.key())))
            .map(|s| Value::String(s.to_owned())),
    }
}

fn clean_object(
    category: Category,
    fields: &[FieldSpec],
    raw: Option<&Value>,
    prefix: &str,
    sources: &mut BTreeMap<String, Source>,
) -> Draft {
    let mut draft = Draft::new();
    let Some(raw) = raw.and_then(Value::as_object) else {
        return draft;
    };
    for spec in fields.iter().filter(|f| fillable(f)) {
        if let Some(value) = raw
            .get(spec.key)
            .and_then(|v| clean_value(category, spec, v))
        {
            draft.insert(spec.key.to_owned(), value);
            sources.insert(format!("{prefix}{}", spec.key), Source::Photos);
        }
    }
    draft
}

/// Turns a reader's answer into suggestions for `category`: drops unknown
/// keys and values outside a field's range or choices, and keeps the
/// barcode only when its check digit is right.
pub fn clean_reading(category: Category, reading: &Value) -> Suggestion {
    let mut sources = BTreeMap::new();
    let work = clean_object(
        category,
        category.work_fields(),
        reading.get("work"),
        "",
        &mut sources,
    );
    let mut copy = clean_object(
        category,
        category.copy_fields(),
        reading.get("copy"),
        "copy_",
        &mut sources,
    );
    let mut notes = Vec::new();
    let has_identifier = category.copy_fields().iter().any(|f| f.key == "identifier");
    if let Some(raw) = reading.get("barcode").and_then(Value::as_str)
        && !raw.trim().is_empty()
        && has_identifier
    {
        match isbn::normalize(raw) {
            Some(code) => {
                copy.insert("identifier".into(), Value::String(code));
                sources.insert("copy_identifier".into(), Source::Photos);
            }
            None => notes.push(
                "The barcode number could not be read reliably, so it was left out.".to_owned(),
            ),
        }
    }
    Suggestion {
        work,
        copy,
        sources,
        notes,
    }
}

/// Instructions for the AI. Kept short: the schema carries the fields.
pub const INSTRUCTIONS: &str = "\
You read photos of one item from a personal media collection (a book, graphic novel, \
film or TV disc case, or video game box) and fill in catalogue fields.

- Use only what is printed and visible in the photos. Do not add people, dates, \
numbers or other details from your own knowledge.
- When a field is not visible, or you are not sure, use null.
- Write titles and names as printed, but in normal capitalisation rather than all capitals.
- For the format, go by the logos and packaging (for example the Blu-ray or 4K Ultra HD logo, \
or a hardback or paperback binding).
- For a TV show, say what this package holds from its wording (\"The Complete Series\", \"Season 2\", \"Seasons 1-3\", \"Season 1 Part 2\").
- For barcode, copy the digits printed under the barcode, or the ISBN printed near it, \
exactly as printed. Use null if none is readable.";

#[cfg_attr(not(feature = "net"), allow(dead_code))]
/// Formats Claude reads. HEIC and AVIF are not among them.
fn readable_by_claude(kind: ImageKind) -> bool {
    matches!(
        kind,
        ImageKind::Jpeg | ImageKind::Png | ImageKind::Gif | ImageKind::Webp
    )
}

/// The API's limit is 10 MB per image after base64, which adds a third.
pub const MAX_PHOTO_BYTES: usize = 7 * 1024 * 1024;

/// Standard (RFC 4648) base64 with padding.
pub fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Parses the `MEDIA_AUTOFILL` value. `None` means the feature is off.
///
/// `token` is the Anthropic API key for `anthropic`, or the bearer token for
/// an HTTP service. `model` is used by `anthropic` only. `book_lookup` turns
/// ISBN lookups on Open Library on or off.
pub fn from_setting(
    setting: &str,
    token: Option<String>,
    model: &str,
    book_lookup: bool,
) -> Result<Option<Arc<Autofill>>, String> {
    let reader: Arc<dyn PhotoReader> = match setting.trim() {
        "" | "none" | "off" => return Ok(None),
        "demo" => Arc::new(Demo),
        #[cfg(feature = "net")]
        "anthropic" | "claude" => {
            let key = token.filter(|t| !t.trim().is_empty()).ok_or(
                "autofill with anthropic needs an API key in MEDIA_AUTOFILL_TOKEN or MEDIA_AUTOFILL_TOKEN_FILE",
            )?;
            Arc::new(AnthropicReader::new(&key, model))
        }
        #[cfg(feature = "net")]
        url if url.starts_with("http://") || url.starts_with("https://") => {
            Arc::new(HttpReader::new(url, token))
        }
        #[cfg(not(feature = "net"))]
        "anthropic" | "claude" => return Err("autofill needs the `net` feature".into()),
        #[cfg(not(feature = "net"))]
        url if url.starts_with("http://") || url.starts_with("https://") => {
            let _ = (token, model);
            return Err("autofill needs the `net` feature".into());
        }
        other => {
            return Err(format!(
                "unknown autofill setting {other:?}: use none, anthropic, demo or an http(s):// URL"
            ));
        }
    };
    #[cfg(feature = "net")]
    let lookup: Option<Arc<dyn BookLookup>> =
        book_lookup.then(|| Arc::new(isbn::OpenLibrary::new()) as Arc<dyn BookLookup>);
    #[cfg(not(feature = "net"))]
    let lookup: Option<Arc<dyn BookLookup>> = {
        let _ = book_lookup;
        None
    };
    Ok(Some(Arc::new(Autofill::new(reader, lookup))))
}

/// No AI: suggests the same sample title whatever the photos show, for
/// trying the flow and for tests.
pub struct Demo;

impl PhotoReader for Demo {
    fn describe(&self) -> String {
        "Demo (no AI: always suggests a sample title)".into()
    }

    fn read(&self, _category: Category, _photos: &[ScanPhoto]) -> Result<Value, String> {
        Ok(json!({
            "work": {"title": "Sample title from photos", "year": 2001},
            "copy": {},
            "barcode": null,
        }))
    }
}

/// Default model for `anthropic`.
pub const DEFAULT_MODEL: &str = "claude-sonnet-5-5";

/// Claude, through the Anthropic Messages API.
#[cfg(feature = "net")]
pub struct AnthropicReader {
    key: String,
    model: String,
    base: String,
    http: crate::client::HttpClient,
}

#[cfg(feature = "net")]
impl AnthropicReader {
    pub fn new(key: &str, model: &str) -> Self {
        Self::with_base(key, model, "https://api.anthropic.com")
    }

    /// For tests against a local server.
    pub fn with_base(key: &str, model: &str, base: &str) -> Self {
        let model = model.trim();
        Self {
            key: key.trim().to_owned(),
            model: if model.is_empty() {
                DEFAULT_MODEL
            } else {
                model
            }
            .to_owned(),
            base: base.trim_end_matches('/').to_owned(),
            http: crate::client::HttpClient::new(std::time::Duration::from_secs(120)),
        }
    }

    /// Models that take server-side fallbacks when a request is declined.
    fn takes_fallbacks(&self) -> bool {
        [
            "claude-sonnet-5-5",
            "claude-opus-5",
            "claude-fable-5-1",
            "claude-fable-5-2",
        ]
        .iter()
        .any(|m| self.model == *m || self.model.starts_with(&format!("{m}-")))
    }

    /// The request body: photos first, labelled, then the task.
    pub fn request_body(&self, category: Category, photos: &[ScanPhoto]) -> Value {
        let mut content = Vec::new();
        for photo in photos {
            content.push(json!({"type": "text", "text": format!("{} photo:", photo.side.label())}));
            content.push(json!({
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": photo.kind.mime_type(),
                    "data": base64_encode(&photo.data),
                },
            }));
        }
        content.push(json!({
            "type": "text",
            "text": format!(
                "This is a {}. Fill in the fields from these photos.",
                category.noun()
            ),
        }));
        let mut body = json!({
            "model": self.model,
            "max_tokens": 16000,
            "system": INSTRUCTIONS,
            "output_config": {
                "effort": "low",
                "format": {"type": "json_schema", "schema": reading_schema(category)},
            },
            "messages": [{"role": "user", "content": content}],
        });
        if self.takes_fallbacks() {
            body["fallbacks"] = Value::String("default".into());
        }
        body
    }
}

/// Reads the answer of the Messages API.
pub fn parse_messages_response(status: u16, body: &[u8]) -> Result<Value, String> {
    let parsed: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        let message = parsed
            .pointer("/error/message")
            .and_then(Value::as_str)
            .map_or_else(
                || String::from_utf8_lossy(body).chars().take(300).collect(),
                str::to_owned,
            );
        return Err(match status {
            401 | 403 => format!("the Anthropic API key was not accepted ({message})"),
            429 => "the Anthropic API is busy or the account's limit was reached; try again in a minute".into(),
            _ => format!("the Anthropic API answered {status}: {message}"),
        });
    }
    match parsed.get("stop_reason").and_then(Value::as_str) {
        Some("refusal") => return Err("the AI declined to read these photos".into()),
        Some("max_tokens") => return Err("the AI's answer was cut off; try again".into()),
        _ => {}
    }
    let text = parsed
        .get("content")
        .and_then(Value::as_array)
        .and_then(|blocks| {
            blocks
                .iter()
                .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                .find_map(|b| b.get("text").and_then(Value::as_str))
        })
        .ok_or("the AI answered without any fields")?;
    serde_json::from_str(text).map_err(|e| format!("the AI's answer was not valid JSON: {e}"))
}

/// Checks photos before sending them to Claude.
#[cfg_attr(not(feature = "net"), allow(dead_code))]
fn check_photos_for_claude(photos: &[ScanPhoto]) -> Result<(), String> {
    for photo in photos {
        let side = photo.side.label();
        if !readable_by_claude(photo.kind) {
            return Err(format!(
                "The {} photo is {}, which the AI cannot read. Use JPEG, PNG or WebP (on iPhone: Settings, Camera, Formats, Most Compatible).",
                side.to_lowercase(),
                photo.kind.extension().to_uppercase()
            ));
        }
        if photo.data.len() > MAX_PHOTO_BYTES {
            return Err(format!(
                "The {} photo is too large for the AI ({} MB; the limit is 7 MB). Take it at a lower resolution.",
                side.to_lowercase(),
                photo.data.len().div_ceil(1024 * 1024)
            ));
        }
    }
    Ok(())
}

#[cfg(feature = "net")]
impl PhotoReader for AnthropicReader {
    fn describe(&self) -> String {
        format!("Claude ({}) through the Anthropic API", self.model)
    }

    fn read(&self, category: Category, photos: &[ScanPhoto]) -> Result<Value, String> {
        check_photos_for_claude(photos)?;
        let body =
            serde_json::to_vec(&self.request_body(category, photos)).map_err(|e| e.to_string())?;
        let mut headers = vec![
            ("Content-Type", "application/json"),
            ("x-api-key", self.key.as_str()),
            ("anthropic-version", "2026-10-21"),
        ];
        if self.takes_fallbacks() {
            headers.push(("anthropic-beta", "server-side-fallback-2026-07-01"));
        }
        let url = format!("{}/v1/messages", self.base);
        let response = self.http.send("POST", &url, &headers, Some(&body))?;
        parse_messages_response(response.status, &response.body)
    }
}

/// A reader reached over HTTP, e.g. your own model.
///
/// Protocol: `POST <url>` with `multipart/form-data` holding `category`
/// (e.g. `book`), `schema` (the JSON Schema the answer must match), and one
/// image file per photo named `front`, `back` and/or `spine`.
/// `Authorization: Bearer <token>` is sent when a token is configured. The
/// answer is `200` with a JSON body matching the schema:
/// `{"work": {…}, "copy": {…}, "barcode": "…"}`. Any other status is a
/// failure whose body is shown as the reason.
#[cfg(feature = "net")]
pub struct HttpReader {
    url: String,
    token: Option<String>,
    http: crate::client::HttpClient,
}

#[cfg(feature = "net")]
impl HttpReader {
    pub fn new(url: &str, token: Option<String>) -> Self {
        Self {
            url: url.to_owned(),
            token,
            http: crate::client::HttpClient::new(std::time::Duration::from_secs(180)),
        }
    }
}

#[cfg(feature = "net")]
impl PhotoReader for HttpReader {
    fn describe(&self) -> String {
        let host = self.url.split('/').nth(2).unwrap_or(&self.url);
        format!("Autofill service at {host}")
    }

    fn read(&self, category: Category, photos: &[ScanPhoto]) -> Result<Value, String> {
        let boundary = format!("----media-inventory-{}", crate::token::random_hex(12));
        let mut body = Vec::new();
        let mut part = |name: &str, filename: Option<&str>, content_type: &str, data: &[u8]| {
            let filename = filename.map_or(String::new(), |f| format!("; filename=\"{f}\""));
            body.extend_from_slice(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"{filename}\r\nContent-Type: {content_type}\r\n\r\n"
                )
                .as_bytes(),
            );
            body.extend_from_slice(data);
            body.extend_from_slice(b"\r\n");
        };
        part("category", None, "text/plain", category.key().as_bytes());
        let schema = serde_json::to_vec(&reading_schema(category)).map_err(|e| e.to_string())?;
        part("schema", None, "application/json", &schema);
        for photo in photos {
            let filename = format!("{}.{}", photo.side.key(), photo.kind.extension());
            part(
                photo.side.key(),
                Some(&filename),
                photo.kind.mime_type(),
                &photo.data,
            );
        }
        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());

        let content_type = format!("multipart/form-data; boundary={boundary}");
        let auth = self.token.as_ref().map(|t| format!("Bearer {t}"));
        let mut headers = vec![
            ("Content-Type", content_type.as_str()),
            ("Accept", "application/json"),
        ];
        if let Some(auth) = &auth {
            headers.push(("Authorization", auth));
        }
        let response = self.http.send("POST", &self.url, &headers, Some(&body))?;
        if !response.is_success() {
            let reason: String = String::from_utf8_lossy(&response.body)
                .chars()
                .take(300)
                .collect();
            return Err(format!(
                "the autofill service answered {}: {reason}",
                response.status
            ));
        }
        response.json()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_vectors() {
        // RFC 4648, section 10.
        for (plain, encoded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64_encode(plain.as_bytes()), encoded);
        }
    }

    #[test]
    fn schema_covers_fillable_fields() {
        for category in Category::ALL {
            let schema = reading_schema(category);
            for (part, fields) in [
                ("work", category.work_fields()),
                ("copy", category.copy_fields()),
            ] {
                let props = schema["properties"][part]["properties"]
                    .as_object()
                    .unwrap();
                let required = schema["properties"][part]["required"].as_array().unwrap();
                for spec in fields {
                    assert_eq!(
                        props.contains_key(spec.key),
                        fillable(spec),
                        "{part}.{}",
                        spec.key
                    );
                }
                assert_eq!(props.len(), required.len());
                assert_eq!(schema["properties"][part]["additionalProperties"], false);
            }
            let formats = &schema["properties"]["copy"]["properties"]["format"]["anyOf"][0]["enum"];
            assert_eq!(formats.as_array().unwrap().len(), category.formats().len());
        }
    }

    #[test]
    fn cleaning_drops_unknown_and_invalid_values() {
        let reading = json!({
            "work": {
                "title": "  The Hobbit ",
                "creators": ["J.R.R. Tolkien", " ", 7],
                "year": "1937",
                "pages": 0,
                "is_series": false,
                "made_up": "x",
                "notes": "should not be filled"
            },
            "copy": {"format": "laserdisc", "edition": "Anniversary edition"},
            "barcode": "978-0-261-10235-4"
        });
        let s = clean_reading(Category::Book, &reading);
        assert_eq!(s.work["title"], "The Hobbit");
        assert_eq!(s.work["creators"], json!(["J.R.R. Tolkien"]));
        assert_eq!(s.work["year"], 1937);
        assert!(!s.work.contains_key("pages"));
        assert!(!s.work.contains_key("is_series"));
        assert!(!s.work.contains_key("made_up"));
        assert!(!s.work.contains_key("notes"));
        assert!(!s.copy.contains_key("format"));
        assert_eq!(s.copy["edition"], "Anniversary edition");
        assert_eq!(s.copy["identifier"], "9780261102354");
        assert_eq!(s.sources["copy_identifier"], Source::Photos);
        assert_eq!(s.sources["title"], Source::Photos);
        assert!(s.notes.is_empty());
    }

    #[test]
    fn bad_barcode_is_left_out_with_a_note() {
        let reading = json!({"work": {}, "copy": {}, "barcode": "9780261102344"});
        let s = clean_reading(Category::Book, &reading);
        assert!(!s.copy.contains_key("identifier"));
        assert_eq!(s.notes.len(), 1);
    }

    #[test]
    fn film_format_choice_is_kept() {
        let reading = json!({
            "work": {"title": "Blade Runner", "kind": "film", "runtime_minutes": 117},
            "copy": {"format": "uhd_blu_ray", "discs": 2},
            "barcode": null
        });
        let s = clean_reading(Category::FilmTv, &reading);
        assert!(!s.copy.contains_key("identifier"));
        assert_eq!(s.copy["format"], "uhd_blu_ray");
        assert_eq!(s.copy["discs"], 2);
        assert_eq!(s.work["runtime_minutes"], 117);
        assert_eq!(s.len(), 5);
    }

    #[test]
    fn film_barcode_is_kept() {
        // A UPC-A code, as on most North American discs.
        let reading = json!({"work": {}, "copy": {"format": "blu_ray"}, "barcode": "045496590420"});
        let s = clean_reading(Category::FilmTv, &reading);
        assert_eq!(s.copy["identifier"], "045496590420");
        assert_eq!(s.sources["copy_identifier"], Source::Photos);
    }

    struct Fixed(Value);
    impl PhotoReader for Fixed {
        fn describe(&self) -> String {
            "fixed".into()
        }
        fn read(&self, _: Category, _: &[ScanPhoto]) -> Result<Value, String> {
            Ok(self.0.clone())
        }
    }

    struct Library;
    impl BookLookup for Library {
        fn name(&self) -> &'static str {
            "Test Library"
        }
        fn lookup(&self, isbn: &str, _: Category) -> Option<Draft> {
            assert_eq!(isbn, "9780261102354");
            let mut d = Draft::new();
            d.insert("title".into(), json!("The Fellowship of the Ring"));
            d.insert("pages".into(), json!(423));
            d.insert("not_a_field".into(), json!("x"));
            Some(d)
        }
    }

    fn photo() -> Vec<ScanPhoto> {
        vec![ScanPhoto {
            side: Side::Back,
            data: vec![0xFF, 0xD8, 0xFF],
            kind: ImageKind::Jpeg,
        }]
    }

    #[test]
    fn lookup_wins_over_photos() {
        let reader = Fixed(json!({
            "work": {"title": "FELLOWSHIP", "publisher": "Allen & Unwin"},
            "copy": {"format": "paperback"},
            "barcode": "9780261102354"
        }));
        let autofill = Autofill::new(Arc::new(reader), Some(Arc::new(Library)));
        let s = autofill.suggest(Category::Book, &photo()).unwrap();
        assert_eq!(s.work["title"], "The Fellowship of the Ring");
        assert_eq!(s.sources["title"], Source::OpenLibrary);
        assert_eq!(s.work["publisher"], "Allen & Unwin");
        assert_eq!(s.sources["publisher"], Source::Photos);
        assert_eq!(s.work["pages"], 423);
        assert!(!s.work.contains_key("not_a_field"));
        assert_eq!(s.notes.len(), 1);
    }

    #[test]
    fn no_lookup_for_films() {
        struct Never;
        impl BookLookup for Never {
            fn name(&self) -> &'static str {
                "never"
            }
            fn lookup(&self, _: &str, _: Category) -> Option<Draft> {
                panic!("films are not looked up");
            }
        }
        let reader = Fixed(json!({"work": {}, "copy": {}, "barcode": "9780261102354"}));
        let autofill = Autofill::new(Arc::new(reader), Some(Arc::new(Never)));
        autofill.suggest(Category::Other, &photo()).unwrap();
    }

    #[test]
    fn needs_a_photo() {
        let autofill = Autofill::new(Arc::new(Fixed(json!({}))), None);
        assert!(autofill.suggest(Category::Book, &[]).is_err());
    }

    #[test]
    fn settings() {
        assert!(from_setting("none", None, "", true).unwrap().is_none());
        assert!(from_setting("", None, "", true).unwrap().is_none());
        assert!(from_setting("gpt", None, "", true).is_err());
        let demo = from_setting("demo", None, "", false).unwrap().unwrap();
        let s = demo.suggest(Category::FilmTv, &photo()).unwrap();
        assert_eq!(s.work["title"], "Sample title from photos");
        #[cfg(feature = "net")]
        {
            assert!(from_setting("anthropic", None, "", true).is_err());
            let a = from_setting("anthropic", Some("k".into()), "", false)
                .unwrap()
                .unwrap();
            assert!(a.describe().contains(DEFAULT_MODEL));
            let h = from_setting("https://ai.example/read", None, "", true)
                .unwrap()
                .unwrap();
            assert!(h.describe().contains("ai.example"));
            assert!(h.describe().contains("Open Library"));
        }
    }

    #[test]
    fn claude_photo_checks() {
        let heic = ScanPhoto {
            side: Side::Front,
            data: vec![0; 10],
            kind: ImageKind::Heic,
        };
        assert!(
            check_photos_for_claude(&[heic])
                .unwrap_err()
                .contains("HEIC")
        );
        let big = ScanPhoto {
            side: Side::Spine,
            data: vec![0; MAX_PHOTO_BYTES + 1],
            kind: ImageKind::Jpeg,
        };
        assert!(
            check_photos_for_claude(&[big])
                .unwrap_err()
                .contains("too large")
        );
        assert!(check_photos_for_claude(&photo()).is_ok());
    }

    #[test]
    fn messages_responses() {
        let ok = json!({
            "stop_reason": "end_turn",
            "content": [
                {"type": "thinking", "thinking": ""},
                {"type": "text", "text": "{\"work\":{\"title\":\"Hades\"},\"copy\":{},\"barcode\":null}"}
            ]
        });
        let v = parse_messages_response(200, ok.to_string().as_bytes()).unwrap();
        assert_eq!(v["work"]["title"], "Hades");

        let refused = json!({"stop_reason": "refusal", "content": []});
        assert!(
            parse_messages_response(200, refused.to_string().as_bytes())
                .unwrap_err()
                .contains("declined")
        );

        let bad_key = json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}});
        assert!(
            parse_messages_response(401, bad_key.to_string().as_bytes())
                .unwrap_err()
                .contains("not accepted")
        );
    }

    #[cfg(feature = "net")]
    #[test]
    fn request_body_shape() {
        let reader = AnthropicReader::new("k", "");
        let body = reader.request_body(Category::FilmTv, &photo());
        assert_eq!(body["model"], DEFAULT_MODEL);
        assert_eq!(body["fallbacks"], "default");
        assert_eq!(body["output_config"]["format"]["type"], "json_schema");
        let content = body["messages"][0]["content"].as_array().unwrap();
        assert_eq!(content[0]["text"], "Back photo:");
        assert_eq!(content[1]["source"]["media_type"], "image/jpeg");
        assert_eq!(content[1]["source"]["data"], "/9j/");
        let haiku = AnthropicReader::new("k", "claude-haiku-5-5");
        assert!(
            haiku
                .request_body(Category::Book, &photo())
                .get("fallbacks")
                .is_none()
        );
    }
}
