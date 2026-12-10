//! Domain types: works (titles), owned copies, photos and covers.
//!
//! A **work** is the title itself: a film, a TV season, a book, a game. A
//! **copy** is one edition of it you own in a given format. So *Blade
//! Runner* can be one work with DVD, Blu-ray and 4K Ultra HD copies, and
//! *Hades* one work with a Switch cartridge and a Steam copy.

mod schema;
mod validate;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

mod describe;

pub use describe::categories_json;
pub use schema::{
    Applies, CONDITIONS, Category, FieldKind, FieldSpec, Format, PLATFORM_GROUPS, normalize_key,
};
pub use validate::{Draft, FieldError, validate_copy, validate_work};

/// A title in the inventory, with everything owned of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Work {
    pub id: i64,
    pub category: Category,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub year: Option<i64>,
    /// Directors, authors, writers or developers, depending on the category.
    #[serde(default)]
    pub creators: Vec<String>,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Category-specific fields (see [`Category::work_fields`]).
    #[serde(default)]
    pub details: Map<String, Value>,
    /// Identifiers in other systems, e.g. `tmdb`, `imdb`, `isbn`,
    /// `steam_app_id`, or `jellyfin:<integration id>`.
    #[serde(default)]
    pub external_ids: BTreeMap<String, String>,
    #[serde(default)]
    pub copies: Vec<Copy>,
    #[serde(default)]
    pub covers: Vec<Cover>,
    /// Incremented on every change; used for optimistic concurrency (ETags).
    #[serde(default = "one")]
    pub version: i64,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

const fn one() -> i64 {
    1
}

/// One owned copy of a work.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Copy {
    pub id: i64,
    pub work_id: i64,
    pub format: Format,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storefront: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edition: Option<String>,
    /// ISBN, UPC or EAN.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identifier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    /// Category-specific fields (see [`Category::copy_fields`]).
    #[serde(default)]
    pub details: Map<String, Value>,
    #[serde(default)]
    pub photos: Vec<Photo>,
    #[serde(default = "one")]
    pub version: i64,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub updated_at: String,
}

/// A photo of a copy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Photo {
    pub id: i64,
    pub copy_id: i64,
    pub content_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_name: Option<String>,
    /// Text alternative written by the user; a default is used when empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt_text: Option<String>,
    #[serde(default)]
    pub byte_size: i64,
    #[serde(default)]
    pub created_at: String,
}

/// Where a cover image came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverSource {
    /// Uploaded as a finished cover image.
    Upload,
    /// Made from one of the copy photos by a cover generator.
    Generated,
    /// Taken from a linked service (Jellyfin, an OPDS library, …).
    Integration,
}

impl CoverSource {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Upload => "upload",
            Self::Generated => "generated",
            Self::Integration => "integration",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        [Self::Upload, Self::Generated, Self::Integration]
            .into_iter()
            .find(|s| s.key() == key)
    }
}

/// Review state of a cover. A work shows at most one accepted cover.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverStatus {
    Pending,
    Accepted,
    Rejected,
}

impl CoverStatus {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        [Self::Pending, Self::Accepted, Self::Rejected]
            .into_iter()
            .find(|s| s.key() == key)
    }
}

/// A cover image for a work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cover {
    pub id: i64,
    pub work_id: i64,
    pub content_type: String,
    #[serde(default)]
    pub byte_size: i64,
    pub source: CoverSource,
    /// The photo it was generated from, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_photo_id: Option<i64>,
    /// Generator name and version, kept so covers can be regenerated later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generator: Option<String>,
    pub status: CoverStatus,
    #[serde(default)]
    pub created_at: String,
}

/// Validated values for creating or replacing a work.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkInput {
    pub category: Category,
    pub title: String,
    pub year: Option<i64>,
    pub creators: Vec<String>,
    pub genres: Vec<String>,
    pub notes: Option<String>,
    pub details: Map<String, Value>,
    pub external_ids: BTreeMap<String, String>,
}

/// Validated values for creating or replacing a copy.
#[derive(Clone, Debug, PartialEq)]
pub struct CopyInput {
    pub format: Format,
    pub platform: Option<String>,
    pub storefront: Option<String>,
    pub edition: Option<String>,
    pub identifier: Option<String>,
    pub condition: Option<String>,
    pub location: Option<String>,
    pub notes: Option<String>,
    pub details: Map<String, Value>,
}

fn put_text(map: &mut Map<String, Value>, key: &str, value: Option<&String>) {
    if let Some(v) = value {
        map.insert(key.to_owned(), Value::String(v.clone()));
    }
}

fn put_list(map: &mut Map<String, Value>, key: &str, values: &[String]) {
    if !values.is_empty() {
        map.insert(
            key.to_owned(),
            Value::Array(values.iter().cloned().map(Value::String).collect()),
        );
    }
}

impl Work {
    /// The value of a schema field, from its column or from `details`.
    pub fn value(&self, key: &str) -> Option<Value> {
        match key {
            "title" => Some(Value::String(self.title.clone())),
            "year" => self.year.map(Value::from),
            "creators" => (!self.creators.is_empty()).then(|| Value::from(self.creators.clone())),
            "genres" => (!self.genres.is_empty()).then(|| Value::from(self.genres.clone())),
            "notes" => self.notes.clone().map(Value::String),
            other => self.details.get(other).cloned(),
        }
    }

    /// All field values as a draft, e.g. to prefill an edit form or to
    /// apply a partial update on top of.
    pub fn to_draft(&self) -> Draft {
        WorkInput::from(self).to_draft()
    }

    /// The accepted cover, if any.
    pub fn cover(&self) -> Option<&Cover> {
        self.covers
            .iter()
            .find(|c| c.status == CoverStatus::Accepted)
    }

    /// Distinct formats owned, in the category's order.
    pub fn formats(&self) -> Vec<Format> {
        self.category
            .formats()
            .iter()
            .copied()
            .filter(|f| self.copies.iter().any(|c| c.format == *f))
            .collect()
    }

    pub fn photo_count(&self) -> usize {
        self.copies.iter().map(|c| c.photos.len()).sum()
    }

    /// The title as shown in headings.
    pub fn display_title(&self) -> String {
        self.title.clone()
    }

    /// Moves a title-level TV season (from before seasons were recorded per
    /// package) onto copies that do not say what they hold, and makes the
    /// old "TV season" kind a TV series. Used when reading old exports.
    pub fn move_season_to_copies(&mut self) {
        if self.category != Category::FilmTv {
            return;
        }
        if self.details.get("kind").and_then(Value::as_str) == Some("tv_season") {
            self.details
                .insert("kind".into(), Value::String("tv_series".into()));
        }
        let Some(season) = self.details.remove("season") else {
            return;
        };
        let Some(season) = season.as_i64() else {
            return;
        };
        for copy in &mut self.copies {
            if !copy.details.contains_key("contents") {
                copy.details
                    .insert("contents".into(), Value::String("season".into()));
                copy.details.insert("season".into(), Value::from(season));
            }
        }
    }

    /// Texts fuzzy search looks at, with their relative importance.
    pub fn search_texts(&self) -> Vec<(String, f32)> {
        let mut texts = vec![
            (self.title.clone(), 1.0),
            (self.creators.join(" "), 0.8),
            (self.genres.join(" "), 0.6),
            (self.category.plural().to_owned(), 0.5),
        ];
        for key in ["cast", "artists", "publisher", "studio"] {
            if let Some(value) = self.details.get(key) {
                texts.push((plain_text(value), 0.6));
            }
        }
        if let Some(notes) = &self.notes {
            texts.push((notes.clone(), 0.5));
        }
        for copy in &self.copies {
            texts.push((copy.format.label().to_owned(), 0.6));
            if let Some(contents) = copy.contents_label() {
                texts.push((contents, 0.6));
            }
            for (value, weight) in [
                (&copy.platform, 0.8),
                (&copy.identifier, 0.9),
                (&copy.edition, 0.5),
                (&copy.location, 0.4),
                (&copy.notes, 0.4),
            ] {
                if let Some(v) = value {
                    texts.push((v.clone(), weight));
                }
            }
            if let Some(store) = &copy.storefront {
                texts.push((storefront_label(self.category, store).to_owned(), 0.6));
            }
        }
        texts
    }
}

impl Copy {
    pub fn value(&self, key: &str) -> Option<Value> {
        let text = |v: &Option<String>| v.clone().map(Value::String);
        match key {
            "format" => Some(Value::String(self.format.key().to_owned())),
            "platform" => text(&self.platform),
            "storefront" => text(&self.storefront),
            "edition" => text(&self.edition),
            "identifier" => text(&self.identifier),
            "condition" => text(&self.condition),
            "location" => text(&self.location),
            "notes" => text(&self.notes),
            other => self.details.get(other).cloned(),
        }
    }

    pub fn to_draft(&self) -> Draft {
        CopyInput::from(self).to_draft()
    }

    /// e.g. "4K UHD", "Digital (Steam)", "Cartridge, Nintendo Switch".
    pub fn summary(&self, category: Category) -> String {
        let mut out = self.format.short_label().to_owned();
        if let Some(platform) = &self.platform {
            out.push_str(", ");
            out.push_str(platform);
        }
        if let Some(store) = &self.storefront {
            out.push_str(&format!(" ({})", storefront_label(category, store)));
        }
        if let Some(contents) = self.contents_label() {
            out.push_str(" · ");
            out.push_str(&contents);
        }
        out
    }

    /// What a TV package holds, e.g. "Season 1, part 2 of 2" or
    /// "Seasons 1–3". `None` when not recorded.
    pub fn contents_label(&self) -> Option<String> {
        let number = |key: &str| self.details.get(key).and_then(Value::as_i64);
        let contents = self.details.get("contents").and_then(Value::as_str)?;
        Some(match contents {
            "complete_series" => "Complete series".to_owned(),
            "season" => match number("season") {
                Some(n) => format!("Season {n}"),
                None => "One season".to_owned(),
            },
            "seasons" => match (number("season_from"), number("season_to")) {
                (Some(a), Some(b)) if a == b => format!("Season {a}"),
                (Some(a), Some(b)) => format!("Seasons {a}–{b}"),
                (Some(a), None) => format!("Seasons {a} onwards"),
                (None, Some(b)) => format!("Seasons up to {b}"),
                (None, None) => "Several seasons".to_owned(),
            },
            "season_part" => {
                let mut out = match number("season") {
                    Some(n) => format!("Season {n}, part"),
                    None => "Part".to_owned(),
                };
                match (number("part"), number("parts")) {
                    (Some(p), Some(t)) => out.push_str(&format!(" {p} of {t}")),
                    (Some(p), None) => out.push_str(&format!(" {p}")),
                    (None, _) if out == "Part" => out = "Part of a season".to_owned(),
                    (None, _) => out = out.trim_end_matches(", part").to_owned() + " (part)",
                }
                out
            }
            _ => return None,
        })
    }
}

impl From<&Work> for WorkInput {
    fn from(work: &Work) -> Self {
        Self {
            category: work.category,
            title: work.title.clone(),
            year: work.year,
            creators: work.creators.clone(),
            genres: work.genres.clone(),
            notes: work.notes.clone(),
            details: work.details.clone(),
            external_ids: work.external_ids.clone(),
        }
    }
}

impl From<&Copy> for CopyInput {
    fn from(copy: &Copy) -> Self {
        Self {
            format: copy.format,
            platform: copy.platform.clone(),
            storefront: copy.storefront.clone(),
            edition: copy.edition.clone(),
            identifier: copy.identifier.clone(),
            condition: copy.condition.clone(),
            location: copy.location.clone(),
            notes: copy.notes.clone(),
            details: copy.details.clone(),
        }
    }
}

impl WorkInput {
    /// The values as a draft (the inverse of [`validate_work`]).
    pub fn to_draft(&self) -> Draft {
        let mut map = self.details.clone();
        map.insert("title".into(), Value::String(self.title.clone()));
        if let Some(year) = self.year {
            map.insert("year".into(), Value::from(year));
        }
        put_list(&mut map, "creators", &self.creators);
        put_list(&mut map, "genres", &self.genres);
        put_text(&mut map, "notes", self.notes.as_ref());
        if !self.external_ids.is_empty() {
            map.insert(
                "external_ids".into(),
                serde_json::to_value(&self.external_ids).unwrap_or_default(),
            );
        }
        map
    }
}

impl CopyInput {
    /// The values as a draft (the inverse of [`validate_copy`]).
    pub fn to_draft(&self) -> Draft {
        let mut map = self.details.clone();
        map.insert("format".into(), Value::String(self.format.key().to_owned()));
        put_text(&mut map, "platform", self.platform.as_ref());
        put_text(&mut map, "storefront", self.storefront.as_ref());
        put_text(&mut map, "edition", self.edition.as_ref());
        put_text(&mut map, "identifier", self.identifier.as_ref());
        put_text(&mut map, "condition", self.condition.as_ref());
        put_text(&mut map, "location", self.location.as_ref());
        put_text(&mut map, "notes", self.notes.as_ref());
        map
    }
}

/// The label for a storefront key in a category (the key if unknown).
pub fn storefront_label(category: Category, key: &str) -> &str {
    category
        .storefronts()
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(key, |(_, label)| label)
}

/// The label for a condition key (the key if unknown).
pub fn condition_label(key: &str) -> &str {
    CONDITIONS
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(key, |(_, label)| label)
}

/// Renders a stored field value for people, e.g. a choice's label, "Yes"
/// for a flag, or a comma-separated list.
pub fn display_value(category: Category, spec: &FieldSpec, value: &Value) -> String {
    match (spec.kind, value) {
        (FieldKind::Choice(options), Value::String(key)) => options
            .iter()
            .find(|(k, _)| k == key)
            .map_or_else(|| key.clone(), |(_, label)| (*label).to_owned()),
        (FieldKind::Format, Value::String(key)) => {
            Format::from_key(key).map_or_else(|| key.clone(), |f| f.label().to_owned())
        }
        (FieldKind::Storefront, Value::String(key)) => storefront_label(category, key).to_owned(),
        (FieldKind::Flag, Value::Bool(b)) => if *b { "Yes" } else { "No" }.to_owned(),
        _ => plain_text(value),
    }
}

/// Text of a JSON value: strings as-is, lists joined with commas.
pub fn plain_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Array(items) => items.iter().map(plain_text).collect::<Vec<_>>().join(", "),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// The current time as `YYYY-MM-DDTHH:MM:SSZ`.
pub fn now_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    iso_from_unix(secs)
}

/// Formats Unix seconds as an ISO-8601 UTC timestamp.
pub fn iso_from_unix(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Howard Hinnant's civil-from-days algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_iso_timestamps() {
        assert_eq!(iso_from_unix(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_from_unix(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(iso_from_unix(1_798_761_599), "2026-12-31T23:59:59Z");
    }

    #[test]
    fn draft_round_trips_through_validation() {
        let mut draft = Draft::new();
        draft.insert("title".into(), "Blade Runner".into());
        draft.insert("year".into(), "1982".into());
        draft.insert("creators".into(), "Ridley Scott".into());
        draft.insert("kind".into(), "film".into());
        let input = validate_work(Category::FilmTv, &draft, "", false).unwrap();
        let work = Work {
            id: 1,
            category: input.category,
            title: input.title.clone(),
            year: input.year,
            creators: input.creators.clone(),
            genres: input.genres.clone(),
            notes: input.notes.clone(),
            details: input.details.clone(),
            external_ids: input.external_ids.clone(),
            copies: Vec::new(),
            covers: Vec::new(),
            version: 1,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let again = validate_work(Category::FilmTv, &work.to_draft(), "", true).unwrap();
        assert_eq!(again, input);
        assert_eq!(work.value("kind"), Some(Value::from("film")));
    }

    #[test]
    fn package_contents_labels() {
        let copy = |details: serde_json::Value| Copy {
            id: 1,
            work_id: 1,
            format: Format::BluRay,
            platform: None,
            storefront: None,
            edition: None,
            identifier: None,
            condition: None,
            location: None,
            notes: None,
            details: details.as_object().unwrap().clone(),
            photos: Vec::new(),
            version: 1,
            created_at: String::new(),
            updated_at: String::new(),
        };
        let label = |d| copy(d).contents_label();
        assert_eq!(label(serde_json::json!({})), None);
        assert_eq!(
            label(serde_json::json!({"contents": "complete_series"})).unwrap(),
            "Complete series"
        );
        assert_eq!(
            label(serde_json::json!({"contents": "season", "season": 2})).unwrap(),
            "Season 2"
        );
        assert_eq!(
            label(serde_json::json!({"contents": "season"})).unwrap(),
            "One season"
        );
        assert_eq!(
            label(serde_json::json!({"contents": "seasons", "season_from": 1, "season_to": 3}))
                .unwrap(),
            "Seasons 1–3"
        );
        assert_eq!(
            label(
                serde_json::json!({"contents": "season_part", "season": 1, "part": 2, "parts": 2})
            )
            .unwrap(),
            "Season 1, part 2 of 2"
        );
        assert_eq!(
            label(serde_json::json!({"contents": "season_part", "season": 1, "part": 1})).unwrap(),
            "Season 1, part 1"
        );
        assert_eq!(
            label(serde_json::json!({"contents": "season_part"})).unwrap(),
            "Part of a season"
        );
        assert_eq!(
            copy(serde_json::json!({"contents": "season", "season": 2})).summary(Category::FilmTv),
            "Blu-ray · Season 2"
        );
    }
}
