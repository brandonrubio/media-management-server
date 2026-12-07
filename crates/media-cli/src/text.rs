//! Plain-text output: one fact per line, "Label: value", no tables, colour
//! or decoration, so it reads well in screen readers and pipes.

use std::fmt::Write as _;

use media_core::model::{CoverStatus, FieldError, Work, display_value};
use media_core::store::StoreError;

/// "12  Blade Runner (1982). Film or TV: DVD, 4K Blu-ray"
pub fn work_line(work: &Work) -> String {
    let mut out = format!("{}  {}", work.id, work.display_title());
    if let Some(year) = work.year {
        let _ = write!(out, " ({year})");
    }
    let copies: Vec<String> = work
        .copies
        .iter()
        .map(|c| c.summary(work.category))
        .collect();
    let _ = write!(out, ". {}", work.category.label());
    if !copies.is_empty() {
        let _ = write!(out, ": {}", copies.join("; "));
    }
    out
}

/// Every field of a work and its copies.
pub fn work_details(work: &Work) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{}", work.display_title());
    let _ = writeln!(out, "ID: {}", work.id);
    let _ = writeln!(out, "Category: {}", work.category.label());
    for spec in work
        .category
        .work_fields()
        .iter()
        .filter(|s| s.key != "title")
    {
        if let Some(value) = work.value(spec.key) {
            let shown = display_value(work.category, spec, &value);
            if !shown.is_empty() {
                let _ = writeln!(out, "{}: {}", spec.label, shown);
            }
        }
    }
    for (key, id) in &work.external_ids {
        let _ = writeln!(out, "Linked {key}: {id}");
    }
    match work.cover() {
        Some(c) => {
            let _ = writeln!(out, "Cover: image {} ({})", c.id, c.source.key());
        }
        None => {
            let pending = work
                .covers
                .iter()
                .filter(|c| c.status == CoverStatus::Pending)
                .count();
            if pending > 0 {
                let _ = writeln!(out, "Cover: {pending} waiting for review");
            }
        }
    }
    let _ = writeln!(out, "Version: {}", work.version);
    let _ = writeln!(out, "Copies: {}", work.copies.len());
    for (n, copy) in work.copies.iter().enumerate() {
        let _ = writeln!(
            out,
            "\nCopy {}: {} (copy ID {})",
            n + 1,
            copy.summary(work.category),
            copy.id
        );
        for spec in work.category.copy_fields() {
            if spec.key == "format" || !spec.applies.includes(copy.format) {
                continue;
            }
            if let Some(value) = copy.value(spec.key) {
                let shown = display_value(work.category, spec, &value);
                if !shown.is_empty() {
                    let _ = writeln!(out, "  {}: {}", spec.label, shown);
                }
            }
        }
        for photo in &copy.photos {
            let alt = photo.alt_text.as_deref().unwrap_or("no description");
            let _ = writeln!(out, "  Photo {}: {alt}", photo.id);
        }
    }
    out
}

pub fn field_errors(errors: &[FieldError]) -> String {
    errors
        .iter()
        .map(|e| {
            if e.field.is_empty() {
                e.message.clone()
            } else {
                format!("{}: {}", e.field, e.message)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A store error as a sentence (or one line per field).
pub fn error(err: &StoreError) -> String {
    match err {
        StoreError::NotFound => "not found".into(),
        StoreError::Conflict { current_version } => format!(
            "changed by someone else (now version {current_version}); read it again and retry"
        ),
        StoreError::Invalid(errors) => field_errors(errors),
        other => other.to_string(),
    }
}

/// "1 title", "3 titles".
pub fn count(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
