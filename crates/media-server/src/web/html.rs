//! HTML building blocks: page layout, escaping and form fields.
//!
//! Plain semantic HTML with browser-default styling, and no JavaScript:
//! every control has a visible label, hints and errors are tied to their
//! fields with `aria-describedby`, and errors are summarised at the top.

use std::fmt::{self, Write as _};

use media_core::model::{
    Applies, Category, FieldError, FieldKind, FieldSpec, PLATFORM_GROUPS, plain_text,
};
use serde_json::Value;

pub const APP_NAME: &str = "Media Inventory";

/// Appends formatted text to a `String` (which cannot fail).
macro_rules! w {
    ($out:expr, $($arg:tt)*) => {{
        let _ = write!($out, $($arg)*);
    }};
}
pub(crate) use w;

/// Displays text with HTML special characters escaped.
pub struct Esc<'a>(pub &'a str);

impl fmt::Display for Esc<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut rest = self.0;
        while let Some(pos) = rest.find(['&', '<', '>', '"', '\'']) {
            f.write_str(&rest[..pos])?;
            f.write_str(match rest.as_bytes()[pos] {
                b'&' => "&amp;",
                b'<' => "&lt;",
                b'>' => "&gt;",
                b'"' => "&quot;",
                _ => "&#39;",
            })?;
            rest = &rest[pos + 1..];
        }
        f.write_str(rest)
    }
}

/// Percent-encodes a URL query value.
pub fn url(value: &str) -> String {
    crate::http::form::percent_encode(value)
}

/// Which main navigation entry is the current page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    Inventory,
    Add,
    Settings,
    None,
}

/// A one-off message shown after a redirect (`?notice=key`). Only these
/// fixed messages can be shown, so the URL cannot inject text.
#[derive(Clone, Copy, Debug)]
pub enum Notice {
    Success(&'static str),
    Error(&'static str),
}

impl Notice {
    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "created" => Self::Success("Title added."),
            "updated" => Self::Success("Changes saved."),
            "deleted" => Self::Success("Title deleted."),
            "copy-added" => Self::Success("Copy added."),
            "copy-updated" => Self::Success("Copy saved."),
            "copy-deleted" => Self::Success("Copy deleted."),
            "photos-added" => Self::Success("Photos added."),
            "photo-updated" => Self::Success("Photo description saved."),
            "photo-deleted" => Self::Success("Photo deleted."),
            "cover-added" => Self::Success("Cover image added."),
            "cover-accepted" => Self::Success("Cover accepted. It is now shown for this title."),
            "cover-rejected" => Self::Success("Cover rejected. It is no longer shown."),
            "cover-deleted" => Self::Success("Cover deleted."),
            "created-photo-cover" => {
                Self::Success("Title added. Your photo of the front is its cover.")
            }
            "created-photo-cover-found" => Self::Success(
                "Title added. Your photo of the front is its cover. A cover was also found online: review it under “Cover image” if you prefer it.",
            ),
            "cover-found" => Self::Success(
                "Title added. A cover was found online: review it under “Cover image”.",
            ),
            "cover-found-again" => {
                Self::Success("A cover was found online. Review it under “Cover image”.")
            }
            "cover-already-have" => {
                Self::Success("The cover found online is already one of this title's covers.")
            }
            "cover-not-found" => Self::Error("No cover was found online for this title."),
            "cover-lookup-failed" => {
                Self::Error("Could not look for a cover online. Try again later.")
            }
            "token-revoked" => {
                Self::Success("API token revoked. Apps using it can no longer connect.")
            }
            "integration-saved" => Self::Success("Integration saved."),
            "integration-deleted" => Self::Success("Integration removed."),
            _ => return None,
        })
    }
}

/// Wraps page content in the document, header, navigation and footer.
pub fn layout(title: &str, nav: Nav, notice: Option<&Notice>, body: &str) -> String {
    let mut out = String::with_capacity(body.len() + 2000);
    w!(
        out,
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <meta name=\"color-scheme\" content=\"light dark\">\n\
         <title>{} – {APP_NAME}</title>\n<link rel=\"stylesheet\" href=\"/static/style.css?v={}\">\n\
         </head>\n<body>\n<a class=\"skip-link\" href=\"#main\">Skip to main content</a>\n\
         <header>\n<p class=\"site-name\"><a href=\"/\">{APP_NAME}</a></p>\n<nav aria-label=\"Main\">\n<ul>\n",
        Esc(title),
        super::stylesheet_version()
    );
    for (href, label, entry) in [
        ("/", "Inventory", Nav::Inventory),
        ("/works/new", "Add a title", Nav::Add),
        ("/settings", "Settings and data", Nav::Settings),
    ] {
        let current = if nav == entry {
            " aria-current=\"page\""
        } else {
            ""
        };
        w!(out, "<li><a href=\"{href}\"{current}>{label}</a></li>\n");
    }
    out.push_str("</ul>\n</nav>\n</header>\n<main id=\"main\" tabindex=\"-1\">\n");
    match notice {
        Some(Notice::Success(text)) => {
            w!(
                out,
                "<div class=\"notice\" role=\"status\"><p>{text}</p></div>\n"
            );
        }
        Some(Notice::Error(text)) => {
            w!(
                out,
                "<div class=\"notice\" role=\"alert\"><p><strong>Error:</strong> {text}</p></div>\n"
            );
        }
        None => {}
    }
    out.push_str(body);
    out.push_str(
        "</main>\n<footer>\n<ul class=\"inline-list\">\n\
         <li><a href=\"/accessibility\">Accessibility</a></li>\n\
         <li><a href=\"/api\">API for your data</a></li>\n\
         <li><a href=\"/settings#export-heading\">Export your data</a></li>\n\
         </ul>\n</footer>\n</body>\n</html>\n",
    );
    out
}

/// Shows a timestamp like `2026-12-02T08:55:12Z` as `2026-12-02 08:55 UTC`.
pub fn timestamp(out: &mut String, iso: &str) {
    let short = iso
        .get(..16)
        .map_or_else(|| iso.to_owned(), |s| s.replace('T', " "));
    w!(
        out,
        "<time datetime=\"{}\">{} UTC</time>",
        Esc(iso),
        Esc(&short)
    );
}

pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub fn error_page(title: &str, message: &str) -> String {
    let body = format!(
        "<h1>{}</h1>\n<p>{}</p>\n<p><a href=\"/\">Back to the inventory</a></p>\n",
        Esc(title),
        Esc(message)
    );
    layout(title, Nav::None, None, &body)
}

/// The "There is a problem" box linking to each invalid field.
pub fn error_summary(out: &mut String, errors: &[FieldError]) {
    if errors.is_empty() {
        return;
    }
    out.push_str(
        "<div class=\"error-summary\" role=\"alert\" aria-labelledby=\"error-summary-title\">\n\
         <h2 id=\"error-summary-title\">There is a problem</h2>\n<ul>\n",
    );
    for error in errors {
        let target = if error.field.is_empty() {
            "main"
        } else {
            &error.field
        };
        w!(
            out,
            "<li><a href=\"#{}\">{}</a></li>\n",
            Esc(target),
            Esc(&error.message)
        );
    }
    out.push_str("</ul>\n</div>\n");
}

fn find_error<'a>(errors: &'a [FieldError], id: &str) -> Option<&'a FieldError> {
    errors.iter().find(|e| e.field == id)
}

/// `aria-describedby` and `aria-invalid` attributes for a control.
pub fn described_by(id: &str, has_hint: bool, errors: &[FieldError]) -> String {
    let has_error = find_error(errors, id).is_some();
    let mut ids = Vec::new();
    if has_hint {
        ids.push(format!("{id}-hint"));
    }
    if has_error {
        ids.push(format!("{id}-error"));
    }
    let mut attrs = String::new();
    if !ids.is_empty() {
        w!(attrs, " aria-describedby=\"{}\"", ids.join(" "));
    }
    if has_error {
        attrs.push_str(" aria-invalid=\"true\"");
    }
    attrs
}

/// Opens a field wrapper and writes its label, hint and error message.
pub fn field_start(out: &mut String, id: &str, label: &str, hint: &str, errors: &[FieldError]) {
    w!(
        out,
        "<div class=\"field\">\n<label for=\"{id}\">{}</label>\n",
        Esc(label)
    );
    hint_and_error(out, id, hint, errors);
}

fn hint_and_error(out: &mut String, id: &str, hint: &str, errors: &[FieldError]) {
    if !hint.is_empty() {
        w!(
            out,
            "<p class=\"hint\" id=\"{id}-hint\">{}</p>\n",
            Esc(hint)
        );
    }
    if let Some(error) = find_error(errors, id) {
        w!(
            out,
            "<p class=\"error\" id=\"{id}-error\"><strong>Error:</strong> {}</p>\n",
            Esc(&error.message)
        );
    }
}

/// A labelled one-line text input.
pub fn input(
    out: &mut String,
    id: &str,
    label: &str,
    value: &str,
    hint: &str,
    errors: &[FieldError],
    attrs: &str,
) {
    field_start(out, id, label, hint, errors);
    w!(
        out,
        "<input id=\"{id}\" name=\"{id}\" value=\"{}\" {attrs}{}>\n</div>\n",
        Esc(value),
        described_by(id, !hint.is_empty(), errors)
    );
}

/// A labelled select with an optional empty first option.
#[allow(clippy::too_many_arguments)]
pub fn select(
    out: &mut String,
    id: &str,
    label: &str,
    value: &str,
    hint: &str,
    empty_option: Option<&str>,
    options: &[(&str, &str)],
    errors: &[FieldError],
) {
    field_start(out, id, label, hint, errors);
    w!(
        out,
        "<select id=\"{id}\" name=\"{id}\"{}>\n",
        described_by(id, !hint.is_empty(), errors)
    );
    if let Some(empty) = empty_option {
        w!(out, "<option value=\"\">{}</option>\n", Esc(empty));
    }
    for (key, text) in options {
        let selected = if *key == value { " selected" } else { "" };
        w!(
            out,
            "<option value=\"{}\"{selected}>{}</option>\n",
            Esc(key),
            Esc(text)
        );
    }
    out.push_str("</select>\n</div>\n");
}

/// A group of radio buttons in a fieldset.
#[allow(clippy::too_many_arguments)]
pub fn radios(
    out: &mut String,
    name: &str,
    legend: &str,
    value: &str,
    hint: &str,
    options: &[(&str, &str)],
    errors: &[FieldError],
    required: bool,
) {
    let has_hint = !hint.is_empty();
    let described = described_by(name, has_hint, errors);
    w!(
        out,
        "<fieldset class=\"field\" id=\"{name}\"{described}>\n<legend>{}</legend>\n",
        Esc(legend)
    );
    hint_and_error(out, name, hint, errors);
    out.push_str("<div class=\"choices\">\n");
    for (i, (key, text)) in options.iter().enumerate() {
        let checked = if *key == value { " checked" } else { "" };
        let req = if required { " required" } else { "" };
        w!(
            out,
            "<div class=\"choice\">\n<input type=\"radio\" id=\"{name}-{i}\" name=\"{name}\" value=\"{}\"{checked}{req}>\n\
             <label for=\"{name}-{i}\">{}</label>\n</div>\n",
            Esc(key),
            Esc(text)
        );
    }
    out.push_str("</div>\n</fieldset>\n");
}

/// A labelled checkbox.
pub fn checkbox(
    out: &mut String,
    id: &str,
    label: &str,
    checked: bool,
    hint: &str,
    errors: &[FieldError],
) {
    let state = if checked { " checked" } else { "" };
    w!(
        out,
        "<div class=\"field choice\">\n<input type=\"checkbox\" id=\"{id}\" name=\"{id}\" value=\"yes\"{state}{}>\n\
         <label for=\"{id}\">{}</label>\n",
        described_by(id, !hint.is_empty(), errors),
        Esc(label)
    );
    hint_and_error(out, id, hint, errors);
    out.push_str("</div>\n");
}

/// The text shown in an input for a draft value.
pub fn draft_text(value: Option<&Value>) -> String {
    value.map(plain_text).unwrap_or_default()
}

/// Renders one schema field as a form control. `prefix` keeps work and copy
/// fields apart when they share a form.
pub fn schema_field(
    out: &mut String,
    category: Category,
    spec: &FieldSpec,
    prefix: &str,
    value: Option<&Value>,
    errors: &[FieldError],
    known_platforms: &[String],
) {
    // Fields that only apply to some formats, or after a box is ticked, are
    // wrapped so the stylesheet can hide them until they are relevant (browsers
    // without `:has()` just show every field).
    let mut attrs = String::new();
    if !matches!(spec.applies, Applies::Always) {
        let keys: Vec<&str> = category
            .formats()
            .iter()
            .filter(|f| spec.applies.includes(**f))
            .map(|f| f.key())
            .collect();
        w!(
            attrs,
            " data-format-field=\"{prefix}format\" data-formats=\"{}\"",
            keys.join(" ")
        );
    }
    if let Some(other) = spec.depends_on {
        if spec.depends_values.is_empty() {
            w!(attrs, " data-flag-field=\"{prefix}{other}\"");
        } else {
            w!(
                attrs,
                " data-choice-field=\"{prefix}{other}\" data-choice-values=\"{}\"",
                spec.depends_values.join(" ")
            );
        }
    }
    if attrs.is_empty() {
        schema_field_inner(out, category, spec, prefix, value, errors, known_platforms);
    } else {
        w!(out, "<div class=\"conditional\"{attrs}>\n");
        schema_field_inner(out, category, spec, prefix, value, errors, known_platforms);
        out.push_str("</div>\n");
    }
}

fn schema_field_inner(
    out: &mut String,
    category: Category,
    spec: &FieldSpec,
    prefix: &str,
    value: Option<&Value>,
    errors: &[FieldError],
    known_platforms: &[String],
) {
    let id = format!("{prefix}{}", spec.key);
    let label = if spec.required {
        format!("{} (required)", spec.label)
    } else {
        spec.label.to_owned()
    };
    let mut hint = spec.hint.to_owned();
    if let Some(note) = spec.applies.note() {
        if !hint.is_empty() {
            hint.push(' ');
        }
        hint.push_str(note);
    }
    let text = draft_text(value);
    let required = if spec.required { " required" } else { "" };
    match spec.kind {
        FieldKind::Text { max } => {
            let mut attrs = format!("type=\"text\" maxlength=\"{max}\"{required}");
            if spec.key == "platform" {
                attrs.push_str(" list=\"platform-suggestions\" autocomplete=\"off\"");
            }
            if spec.key == "identifier" {
                attrs.push_str(" autocomplete=\"off\" spellcheck=\"false\"");
            }
            input(out, &id, &label, &text, &hint, errors, &attrs);
            if spec.key == "platform" {
                platform_suggestions(out, known_platforms);
            }
        }
        FieldKind::LongText { max } => {
            field_start(out, &id, &label, &hint, errors);
            w!(
                out,
                "<textarea id=\"{id}\" name=\"{id}\" rows=\"4\" maxlength=\"{max}\"{}>{}</textarea>\n</div>\n",
                described_by(&id, !hint.is_empty(), errors),
                Esc(&text)
            );
        }
        FieldKind::Number { .. } | FieldKind::Year => {
            let pattern = if spec.kind == FieldKind::Year {
                " pattern=\"[0-9]{4}\" maxlength=\"4\""
            } else {
                " pattern=\"[0-9]*\""
            };
            input(
                out,
                &id,
                &label,
                &text,
                &hint,
                errors,
                &format!(
                    "type=\"text\" inputmode=\"numeric\"{pattern} autocomplete=\"off\"{required}"
                ),
            );
        }
        FieldKind::Date => input(out, &id, &label, &text, &hint, errors, "type=\"date\""),
        FieldKind::Flag => {
            let checked = matches!(value, Some(Value::Bool(true)))
                || matches!(value, Some(Value::String(s)) if matches!(s.as_str(), "yes" | "on" | "true"));
            checkbox(out, &id, spec.label, checked, &hint, errors);
        }
        FieldKind::Choice(options) => {
            select(
                out,
                &id,
                &label,
                &text,
                &hint,
                Some("Not specified"),
                options,
                errors,
            );
        }
        FieldKind::Storefront => {
            select(
                out,
                &id,
                &label,
                &text,
                &hint,
                Some("Not specified"),
                category.storefronts(),
                errors,
            );
        }
        FieldKind::Format => {
            let options: Vec<(&str, &str)> = category
                .formats()
                .iter()
                .map(|f| (f.key(), f.label()))
                .collect();
            radios(
                out,
                &id,
                &label,
                &text,
                &hint,
                &options,
                errors,
                spec.required,
            );
        }
        FieldKind::List => {
            let examples = if spec.key == "genres" {
                category.genre_suggestions()
            } else {
                &[]
            };
            field_start(out, &id, &label, &hint, errors);
            let mut ids = Vec::new();
            if !hint.is_empty() {
                ids.push(format!("{id}-hint"));
            }
            if !examples.is_empty() {
                w!(
                    out,
                    "<p class=\"hint\" id=\"{id}-examples\">For example: {}.</p>\n",
                    Esc(&examples.join(", "))
                );
                ids.push(format!("{id}-examples"));
            }
            let invalid = find_error(errors, &id).is_some();
            if invalid {
                ids.push(format!("{id}-error"));
            }
            w!(
                out,
                "<input id=\"{id}\" name=\"{id}\" value=\"{}\" type=\"text\" maxlength=\"2000\"",
                Esc(&text)
            );
            if !ids.is_empty() {
                w!(out, " aria-describedby=\"{}\"", ids.join(" "));
            }
            if invalid {
                out.push_str(" aria-invalid=\"true\"");
            }
            out.push_str(">\n</div>\n");
        }
    }
}

fn platform_suggestions(out: &mut String, known: &[String]) {
    out.push_str("<datalist id=\"platform-suggestions\">\n");
    let mut all: Vec<&str> = known.iter().map(String::as_str).collect();
    for (_, platforms) in PLATFORM_GROUPS {
        for p in *platforms {
            if !all.iter().any(|a| a.eq_ignore_ascii_case(p)) {
                all.push(p);
            }
        }
    }
    for p in all {
        w!(out, "<option value=\"{}\"></option>\n", Esc(p));
    }
    out.push_str("</datalist>\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_html() {
        assert_eq!(
            Esc("<a href=\"x\">Tom & Jerry's</a>").to_string(),
            "&lt;a href=&quot;x&quot;&gt;Tom &amp; Jerry&#39;s&lt;/a&gt;"
        );
    }

    #[test]
    fn links_errors_to_fields() {
        let errors = vec![FieldError::new("title", "Enter a title")];
        let mut out = String::new();
        error_summary(&mut out, &errors);
        input(&mut out, "title", "Title", "", "", &errors, "type=\"text\"");
        assert!(out.contains("<a href=\"#title\">Enter a title</a>"));
        assert!(out.contains("aria-describedby=\"title-error\" aria-invalid=\"true\""));
    }
}
