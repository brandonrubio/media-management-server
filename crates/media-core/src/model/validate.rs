//! Validation of raw field values against the category schema.
//!
//! Input is a [`Draft`]: a JSON object of field values as entered. Web forms
//! produce strings, the API produces native JSON, the CLI produces strings.
//! Values are coerced (e.g. `"2017"` → `2017`, `"on"` → `true`, `"a, b"` →
//! `["a", "b"]`) and checked, and every problem is reported at once.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Map, Value};

use super::schema::{Category, FieldKind, FieldSpec, Format, normalize_key};
use super::{CopyInput, WorkInput};

/// Raw field values keyed by schema field key.
pub type Draft = Map<String, Value>;

/// A validation problem. `field` is the form control's name (the field key,
/// with a prefix when work and copy fields share a form).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FieldError {
    pub field: String,
    pub message: String,
}

impl FieldError {
    pub fn new(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
        }
    }
}

const MAX_LIST_ITEMS: usize = 50;
const MAX_LIST_ITEM_CHARS: usize = 200;

/// Keys that may appear in API input but are not schema fields.
const IGNORED_KEYS: &[&str] = &[
    "id",
    "work_id",
    "category",
    "copies",
    "covers",
    "photos",
    "version",
    "created_at",
    "updated_at",
];

/// Validates a work. With `strict`, unknown keys are errors (for the API);
/// otherwise they are ignored (for forms).
pub fn validate_work(
    category: Category,
    draft: &Draft,
    prefix: &str,
    strict: bool,
) -> Result<WorkInput, Vec<FieldError>> {
    let fields = category.work_fields();
    let mut errors = Vec::new();
    let mut clean = clean_fields(category, fields, None, draft, prefix, &mut errors);
    let external_ids = external_ids(draft.get("external_ids"), prefix, &mut errors);
    if strict {
        unknown_keys(fields, draft, &["external_ids"], prefix, &mut errors);
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let title = take_text(&mut clean, "title").unwrap_or_default();
    Ok(WorkInput {
        category,
        title,
        year: clean.remove("year").and_then(|v| v.as_i64()),
        creators: take_list(&mut clean, "creators"),
        genres: take_list(&mut clean, "genres"),
        notes: take_text(&mut clean, "notes"),
        details: clean,
        external_ids,
    })
}

/// Validates a copy of a work in `category`.
pub fn validate_copy(
    category: Category,
    draft: &Draft,
    prefix: &str,
    strict: bool,
) -> Result<CopyInput, Vec<FieldError>> {
    let fields = category.copy_fields();
    let mut errors = Vec::new();
    // The format decides which other fields apply, so check it first.
    let format_spec = fields
        .iter()
        .find(|f| f.key == "format")
        .expect("every category has a format field");
    let format = match coerce(category, format_spec, draft.get("format")) {
        Ok(Some(Value::String(key))) => Format::from_key(&key),
        Ok(_) => {
            errors.push(FieldError::new(
                format!("{prefix}format"),
                "Select a format",
            ));
            None
        }
        Err(message) => {
            errors.push(FieldError::new(format!("{prefix}format"), message));
            None
        }
    };
    let others: Vec<FieldSpec> = fields
        .iter()
        .copied()
        .filter(|f| f.key != "format")
        .collect();
    let mut clean = clean_fields(category, &others, format, draft, prefix, &mut errors);
    check_order(
        &clean,
        ("season_from", "season_to"),
        prefix,
        "Must be the same as or after “From season”",
        &mut errors,
    );
    check_order(
        &clean,
        ("part", "parts"),
        prefix,
        "Must be at least the part number",
        &mut errors,
    );
    if strict {
        unknown_keys(fields, draft, &[], prefix, &mut errors);
    }
    match format {
        Some(format) if errors.is_empty() => Ok(CopyInput {
            format,
            platform: take_text(&mut clean, "platform"),
            storefront: take_text(&mut clean, "storefront"),
            edition: take_text(&mut clean, "edition"),
            identifier: take_text(&mut clean, "identifier"),
            condition: take_text(&mut clean, "condition"),
            location: take_text(&mut clean, "location"),
            notes: take_text(&mut clean, "notes"),
            details: clean,
        }),
        _ => Err(errors),
    }
}

/// Coerces and checks every field. Values for fields that do not apply to
/// `format` are dropped, so switching a copy from Blu-ray to digital simply
/// forgets its disc count.
fn clean_fields(
    category: Category,
    fields: &[FieldSpec],
    format: Option<Format>,
    draft: &Draft,
    prefix: &str,
    errors: &mut Vec<FieldError>,
) -> Map<String, Value> {
    let mut clean = Map::new();
    for spec in fields {
        if let Some(format) = format
            && !spec.applies.includes(format)
        {
            continue;
        }
        if let Some(other) = spec.depends_on
            && !condition_met(spec, draft.get(other))
        {
            continue;
        }
        match coerce(category, spec, draft.get(spec.key)) {
            Ok(Some(value)) => {
                clean.insert(spec.key.to_owned(), value);
            }
            Ok(None) if spec.required => errors.push(FieldError::new(
                format!("{prefix}{}", spec.key),
                format!("Enter a {}", spec.label.to_lowercase()),
            )),
            Ok(None) => {}
            Err(message) => errors.push(FieldError::new(format!("{prefix}{}", spec.key), message)),
        }
    }
    clean
}

/// Reports `later` when it is smaller than `earlier` (both cleaned numbers).
fn check_order(
    clean: &Map<String, Value>,
    (earlier, later): (&str, &str),
    prefix: &str,
    message: &str,
    errors: &mut Vec<FieldError>,
) {
    let number = |key: &str| clean.get(key).and_then(Value::as_i64);
    if let (Some(a), Some(b)) = (number(earlier), number(later))
        && b < a
    {
        errors.push(FieldError::new(format!("{prefix}{later}"), message));
    }
}

/// Whether the field `spec` depends on has a value that shows `spec`.
fn condition_met(spec: &FieldSpec, value: Option<&Value>) -> bool {
    if spec.depends_values.is_empty() {
        return is_ticked(value);
    }
    let choice = value.and_then(Value::as_str).map(normalize_key);
    choice.is_some_and(|c| spec.depends_values.contains(&c.as_str()))
}

/// Whether a flag field's draft value means "yes".
fn is_ticked(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => matches!(s.trim().to_lowercase().as_str(), "yes" | "on" | "true"),
        _ => false,
    }
}

fn unknown_keys(
    fields: &[FieldSpec],
    draft: &Draft,
    extra: &[&str],
    prefix: &str,
    errors: &mut Vec<FieldError>,
) {
    for key in draft.keys() {
        let known = fields.iter().any(|f| f.key == key)
            || extra.contains(&key.as_str())
            || IGNORED_KEYS.contains(&key.as_str());
        if !known {
            errors.push(FieldError::new(
                format!("{prefix}{key}"),
                format!("Unknown field “{key}” for this category"),
            ));
        }
    }
}

/// Turns one raw value into its stored form. `Ok(None)` means empty.
fn coerce(
    category: Category,
    spec: &FieldSpec,
    raw: Option<&Value>,
) -> Result<Option<Value>, String> {
    let label = spec.label;
    let Some(raw) = raw.filter(|v| !is_blank(v)) else {
        return Ok(None);
    };
    let text = || match raw {
        Value::String(s) => Ok(s.trim().to_owned()),
        Value::Number(n) => Ok(n.to_string()),
        _ => Err(format!("{label} must be text")),
    };
    match spec.kind {
        FieldKind::Text { max } | FieldKind::LongText { max } => {
            let value = text()?;
            // Single-line fields never keep line breaks.
            let value = if matches!(spec.kind, FieldKind::Text { .. }) {
                value.split_whitespace().collect::<Vec<_>>().join(" ")
            } else {
                value
            };
            if value.chars().count() > max {
                return Err(format!("{label} must be {max} characters or fewer"));
            }
            Ok(Some(Value::String(value)))
        }
        FieldKind::Number { min, max } => {
            let n = as_integer(raw).filter(|n| (min..=max).contains(n));
            n.map(|n| Some(Value::from(n)))
                .ok_or_else(|| format!("{label} must be a whole number from {min} to {max}"))
        }
        FieldKind::Year => as_integer(raw)
            .filter(|y| (1000..=9999).contains(y))
            .map(|y| Some(Value::from(y)))
            .ok_or_else(|| format!("{label} must be a 4-digit year, like 2017")),
        FieldKind::Date => {
            let value = text()?;
            if is_valid_date(&value) {
                Ok(Some(Value::String(value)))
            } else {
                Err(format!(
                    "{label} must be a real date written year-month-day, like 2024-03-17"
                ))
            }
        }
        FieldKind::Flag => match raw {
            Value::Bool(b) => Ok(b.then_some(Value::Bool(true))),
            Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                "on" | "true" | "yes" | "y" | "1" => Ok(Some(Value::Bool(true))),
                "off" | "false" | "no" | "n" | "0" => Ok(None),
                _ => Err(format!("{label} must be yes or no")),
            },
            _ => Err(format!("{label} must be yes or no")),
        },
        FieldKind::Choice(options) => {
            let value = text()?;
            find_option(options, &value)
                .map(|key| Some(Value::String(key.to_owned())))
                .ok_or_else(|| format!("Select a {} from the list", label.to_lowercase()))
        }
        FieldKind::Storefront => {
            let value = text()?;
            find_option(category.storefronts(), &value)
                .map(|key| Some(Value::String(key.to_owned())))
                .ok_or_else(|| "Select a store from the list".to_owned())
        }
        FieldKind::Format => {
            let value = text()?;
            let formats = category.formats();
            formats
                .iter()
                .find(|f| {
                    f.key() == normalize_key(&value) || f.label().eq_ignore_ascii_case(&value)
                })
                .map(|f| Some(Value::String(f.key().to_owned())))
                .ok_or_else(|| {
                    let names: Vec<&str> = formats.iter().map(|f| f.label()).collect();
                    format!("Select a format: {}", names.join(", "))
                })
        }
        FieldKind::List => {
            let items: Vec<String> = match raw {
                Value::Array(items) => items
                    .iter()
                    .map(|v| match v {
                        Value::String(s) => Ok(s.clone()),
                        _ => Err(format!("{label} must be a list of text")),
                    })
                    .collect::<Result<_, _>>()?,
                Value::String(s) => s.split([',', '\n', ';']).map(str::to_owned).collect(),
                _ => return Err(format!("{label} must be a list of text")),
            };
            let mut clean: Vec<String> = Vec::new();
            for item in items {
                let item = item.split_whitespace().collect::<Vec<_>>().join(" ");
                if item.is_empty() || clean.iter().any(|c| c.eq_ignore_ascii_case(&item)) {
                    continue;
                }
                if item.chars().count() > MAX_LIST_ITEM_CHARS {
                    return Err(format!(
                        "Each entry in {} must be {MAX_LIST_ITEM_CHARS} characters or fewer",
                        label.to_lowercase()
                    ));
                }
                clean.push(item);
            }
            if clean.len() > MAX_LIST_ITEMS {
                return Err(format!("{label} can have at most {MAX_LIST_ITEMS} entries"));
            }
            Ok((!clean.is_empty()).then(|| Value::from(clean)))
        }
    }
}

fn is_blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(a) => a.is_empty(),
        _ => false,
    }
}

fn as_integer(raw: &Value) -> Option<i64> {
    match raw {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// Matches an option by key (any case, `-` or `_`) or by label.
fn find_option(
    options: &'static [(&'static str, &'static str)],
    value: &str,
) -> Option<&'static str> {
    let key = normalize_key(value);
    options
        .iter()
        .find(|(k, label)| *k == key || label.eq_ignore_ascii_case(value.trim()))
        .map(|(k, _)| *k)
}

/// Checks `YYYY-MM-DD`, including the number of days in the month.
fn is_valid_date(value: &str) -> bool {
    let parts: Vec<&str> = value.split('-').collect();
    let [y, m, d] = parts.as_slice() else {
        return false;
    };
    if y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return false;
    }
    let (Ok(y), Ok(m), Ok(d)) = (y.parse::<u32>(), m.parse::<u32>(), d.parse::<u32>()) else {
        return false;
    };
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    y >= 1000 && (1..=days).contains(&d)
}

fn external_ids(
    raw: Option<&Value>,
    prefix: &str,
    errors: &mut Vec<FieldError>,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let field = format!("{prefix}external_ids");
    match raw {
        None | Some(Value::Null) => {}
        Some(Value::Object(map)) => {
            for (key, value) in map {
                let key_ok = (1..=60).contains(&key.len())
                    && key
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | '.'));
                let value = match value {
                    Value::String(s) => s.trim().to_owned(),
                    Value::Number(n) => n.to_string(),
                    _ => String::new(),
                };
                if !key_ok || value.is_empty() || value.chars().count() > 300 {
                    errors.push(FieldError::new(
                        field.clone(),
                        format!("External id “{key}” is not valid"),
                    ));
                } else {
                    out.insert(key.clone(), value);
                }
            }
        }
        Some(_) => errors.push(FieldError::new(
            field,
            "External ids must be an object of names to ids",
        )),
    }
    out
}

fn take_text(map: &mut Map<String, Value>, key: &str) -> Option<String> {
    match map.remove(key) {
        Some(Value::String(s)) => Some(s),
        _ => None,
    }
}

fn take_list(map: &mut Map<String, Value>, key: &str) -> Vec<String> {
    match map.remove(key) {
        Some(Value::Array(items)) => items
            .into_iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(pairs: &[(&str, Value)]) -> Draft {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect()
    }

    #[test]
    fn coerces_form_strings() {
        let d = draft(&[
            ("title", "  The Hobbit ".into()),
            ("year", "1937".into()),
            ("creators", "J. R. R. Tolkien".into()),
            ("genres", "Fantasy, Classics, fantasy".into()),
            ("pages", "310".into()),
            ("series_number", "3".into()),
        ]);
        let w = validate_work(Category::Book, &d, "", false).unwrap();
        assert_eq!(w.title, "The Hobbit");
        assert_eq!(w.year, Some(1937));
        assert_eq!(w.genres, ["Fantasy", "Classics"]);
        assert_eq!(w.details.get("pages"), Some(&Value::from(310)));
        // Not part of a series, so the number is dropped.
        assert!(!w.details.contains_key("series_number"));
    }

    #[test]
    fn reports_every_problem() {
        let d = draft(&[
            ("year", "20".into()),
            ("pages", "lots".into()),
            ("kind", "x".into()),
        ]);
        let fields: Vec<String> = validate_work(Category::Book, &d, "", false)
            .unwrap_err()
            .into_iter()
            .map(|e| e.field)
            .collect();
        assert_eq!(fields, ["title", "year", "pages"]);
        let strict = validate_work(Category::Book, &d, "w_", true).unwrap_err();
        assert!(strict.iter().any(|e| e.field == "w_kind"));
    }

    #[test]
    fn copy_fields_depend_on_format() {
        let d = draft(&[
            ("format", "Digital".into()),
            ("platform", "PC (Windows)".into()),
            ("storefront", "Steam".into()),
            ("condition", "like_new".into()),
            ("complete_in_box", "on".into()),
        ]);
        let c = validate_copy(Category::VideoGame, &d, "", false).unwrap();
        assert_eq!(c.format, Format::DigitalGame);
        assert_eq!(c.storefront.as_deref(), Some("steam"));
        // Physical-only fields are dropped for digital copies.
        assert_eq!(c.condition, None);
        assert!(c.details.is_empty());

        let disc = draft(&[
            ("format", "uhd-blu-ray".into()),
            ("discs", 0.into()),
            ("storefront", "apple_tv".into()),
        ]);
        let errors = validate_copy(Category::FilmTv, &disc, "copy_", false).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].field, "copy_discs");

        let missing = validate_copy(Category::FilmTv, &Draft::new(), "", false).unwrap_err();
        assert_eq!(missing[0].message, "Select a format");
        // A format from another category is rejected.
        let wrong = draft(&[("format", "cartridge".into())]);
        assert!(validate_copy(Category::Book, &wrong, "", false).is_err());
    }

    #[test]
    fn validates_dates() {
        assert!(is_valid_date("2024-02-29"));
        assert!(!is_valid_date("2023-02-29"));
        assert!(!is_valid_date("2024-13-01"));
        assert!(!is_valid_date("24-01-01"));
    }

    #[test]
    fn package_contents_depend_on_the_choice() {
        let draft = |pairs: &[(&str, &str)]| -> Draft {
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), Value::String((*v).to_owned())))
                .collect()
        };
        let copy = validate_copy(
            Category::FilmTv,
            &draft(&[
                ("format", "blu_ray"),
                ("contents", "season_part"),
                ("season", "1"),
                ("part", "2"),
                ("parts", "2"),
                ("season_to", "4"),
            ]),
            "",
            false,
        )
        .unwrap();
        assert_eq!(copy.details["season"], 1);
        assert_eq!(copy.details["part"], 2);
        // Not shown for "Part of a season", so dropped.
        assert!(!copy.details.contains_key("season_to"));

        let copy = validate_copy(
            Category::FilmTv,
            &draft(&[("format", "dvd"), ("season", "3"), ("part", "1")]),
            "",
            false,
        )
        .unwrap();
        assert!(copy.details.is_empty());

        let errors = validate_copy(
            Category::FilmTv,
            &draft(&[
                ("format", "dvd"),
                ("contents", "seasons"),
                ("season_from", "3"),
                ("season_to", "2"),
            ]),
            "copy_",
            false,
        )
        .unwrap_err();
        assert_eq!(errors[0].field, "copy_season_to");

        let errors = validate_copy(
            Category::FilmTv,
            &draft(&[
                ("format", "dvd"),
                ("contents", "season_part"),
                ("part", "3"),
                ("parts", "2"),
            ]),
            "",
            false,
        )
        .unwrap_err();
        assert_eq!(errors[0].field, "parts");
    }
}
