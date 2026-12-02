//! HTML pages. Plain semantic HTML with browser-default styling; every
//! control has a visible label and errors are linked to their fields.

use std::fmt::{self, Write as _};

use crate::db::Sort;
use crate::http::form::percent_encode;
use crate::model::{
    CONDITIONS, FieldError, Item, ItemDraft, MediaType, Photo, SUGGESTED_PLATFORMS,
};
use crate::photos::ACCEPTED_FORMATS;

const APP_NAME: &str = "Media Inventory";

/// Appends formatted text to a `String` (which cannot fail).
macro_rules! w {
    ($out:expr, $($arg:tt)*) => {
        let _ = write!($out, $($arg)*);
    };
}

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

/// Which main navigation entry is the current page.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    Inventory,
    AddItem,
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
            "created" => Self::Success("Item added."),
            "updated" => Self::Success("Changes saved."),
            "deleted" => Self::Success("Item deleted."),
            "photos-added" => Self::Success("Photos added."),
            "photo-deleted" => Self::Success("Photo deleted."),
            _ => return None,
        })
    }
}

fn layout(title: &str, nav: Nav, notice: Option<&Notice>, body: &str) -> String {
    let mut out = String::with_capacity(body.len() + 1500);
    w!(
        out,
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{} – {APP_NAME}</title>\n<link rel=\"stylesheet\" href=\"/static/style.css\">\n\
         </head>\n<body>\n<a class=\"skip-link\" href=\"#main\">Skip to main content</a>\n\
         <header>\n<nav aria-label=\"Main\">\n<ul>\n",
        Esc(title)
    );
    for (href, label, entry) in [
        ("/", "Inventory", Nav::Inventory),
        ("/items/new", "Add item", Nav::AddItem),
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
    out.push_str("</main>\n</body>\n</html>\n");
    out
}

/// Shows a timestamp like `2026-12-02T08:55:12Z` as `2026-12-02 08:55 UTC`.
fn timestamp(out: &mut String, iso: &str) {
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

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

// ---------------------------------------------------------------------------
// Inventory list
// ---------------------------------------------------------------------------

pub struct IndexPage<'a> {
    pub query: &'a str,
    pub media_type: Option<MediaType>,
    pub platform: Option<&'a str>,
    pub sort: Sort,
    pub type_counts: &'a [(MediaType, i64)],
    pub platforms: &'a [(String, i64)],
    pub total_items: i64,
    pub items: &'a [Item],
    pub notice: Option<Notice>,
}

pub fn index(page: &IndexPage<'_>) -> String {
    let mut out = String::new();
    out.push_str("<h1>Inventory</h1>\n");

    // Search and filters.
    out.push_str(
        "<search>\n<form method=\"get\" action=\"/\" aria-label=\"Search and filter the inventory\">\n",
    );
    w!(
        out,
        "<div class=\"field\">\n<label for=\"q\">Search</label>\n\
         <p class=\"hint\" id=\"q-hint\">Title, creator, platform, ISBN or notes. Typos are fine; \
         the closest matches are listed first.</p>\n\
         <input type=\"search\" id=\"q\" name=\"q\" value=\"{}\" aria-describedby=\"q-hint\" \
         autocomplete=\"off\" spellcheck=\"false\">\n</div>\n",
        Esc(page.query)
    );
    out.push_str("<fieldset class=\"filters\">\n<legend>Filters</legend>\n");

    out.push_str("<div class=\"field\">\n<label for=\"type\">Media type</label>\n<select id=\"type\" name=\"type\">\n");
    w!(
        out,
        "<option value=\"\">All types ({})</option>\n",
        page.total_items
    );
    for (media_type, count) in page.type_counts {
        let selected = if page.media_type == Some(*media_type) {
            " selected"
        } else {
            ""
        };
        w!(
            out,
            "<option value=\"{}\"{selected}>{} ({count})</option>\n",
            media_type.key(),
            media_type.label()
        );
    }
    out.push_str("</select>\n</div>\n");

    out.push_str(
        "<div class=\"field\">\n<label for=\"platform\">Platform or console</label>\n\
         <select id=\"platform\" name=\"platform\">\n<option value=\"\">All platforms</option>\n",
    );
    let mut platform_listed = false;
    for (platform, count) in page.platforms {
        let selected = page
            .platform
            .is_some_and(|p| p.eq_ignore_ascii_case(platform));
        platform_listed |= selected;
        w!(
            out,
            "<option value=\"{}\"{}>{} ({count})</option>\n",
            Esc(platform),
            if selected { " selected" } else { "" },
            Esc(platform)
        );
    }
    if let Some(platform) = page.platform.filter(|_| !platform_listed) {
        w!(
            out,
            "<option value=\"{0}\" selected>{0} (0)</option>\n",
            Esc(platform)
        );
    }
    out.push_str("</select>\n</div>\n");

    out.push_str("<div class=\"field\">\n<label for=\"sort\">Sort by</label>\n<select id=\"sort\" name=\"sort\">\n");
    for sort in Sort::ALL {
        let selected = if sort == page.sort { " selected" } else { "" };
        w!(
            out,
            "<option value=\"{}\"{selected}>{}</option>\n",
            sort.key(),
            sort.label()
        );
    }
    out.push_str("</select>\n</div>\n</fieldset>\n");
    out.push_str(
        "<div class=\"actions\">\n<button type=\"submit\">Search</button>\n\
         <a href=\"/\">Clear search and filters</a>\n</div>\n</form>\n</search>\n",
    );

    // Results.
    let filtered = !page.query.is_empty() || page.media_type.is_some() || page.platform.is_some();
    let count = page.items.len();
    out.push_str("<h2 id=\"results-heading\">Results</h2>\n<p id=\"results-summary\">");
    if filtered {
        w!(out, "{} found", plural(count, "item", "items"));
        if !page.query.is_empty() {
            w!(out, " for “{}”", Esc(page.query));
        }
        if let Some(t) = page.media_type {
            w!(out, ", type {}", t.label());
        }
        if let Some(p) = page.platform {
            w!(out, ", platform {}", Esc(p));
        }
        w!(out, " (out of {}).", page.total_items);
    } else {
        w!(out, "{} in your inventory.", plural(count, "item", "items"));
    }
    out.push_str("</p>\n");

    if page.items.is_empty() {
        if filtered {
            out.push_str(
                "<p>Nothing matched. Try fewer or different words, or \
                 <a href=\"/\">clear the search and filters</a>.</p>\n",
            );
        } else {
            out.push_str(
                "<p>Your inventory is empty. <a href=\"/items/new\">Add your first item</a>.</p>\n",
            );
        }
    } else {
        items_table(&mut out, page.items);
    }

    let title = if page.query.is_empty() {
        format!("Inventory ({})", plural(count, "item", "items"))
    } else {
        format!(
            "{} for “{}”",
            plural(count, "result", "results"),
            page.query
        )
    };
    layout(&title, Nav::Inventory, page.notice.as_ref(), &out)
}

fn items_table(out: &mut String, items: &[Item]) {
    out.push_str(
        "<div class=\"table-scroll\" role=\"region\" aria-labelledby=\"results-heading\" tabindex=\"0\">\n\
         <table aria-describedby=\"results-summary\">\n<thead>\n<tr>\
         <th scope=\"col\">Title</th><th scope=\"col\">Type</th><th scope=\"col\">Platform</th>\
         <th scope=\"col\">Creator</th><th scope=\"col\">Year</th><th scope=\"col\">Photos</th>\
         </tr>\n</thead>\n<tbody>\n",
    );
    for item in items {
        w!(
            out,
            "<tr>\n<th scope=\"row\"><a href=\"/items/{}\">{}</a></th>\n<td><a href=\"/?type={}\" \
             aria-label=\"Show all: {}\">{}</a></td>\n<td>",
            item.id,
            Esc(&item.title),
            item.media_type.key(),
            item.media_type.label(),
            item.media_type.label()
        );
        if let Some(platform) = &item.platform {
            w!(
                out,
                "<a href=\"/?platform={}\" aria-label=\"Show all: {}\">{}</a>",
                percent_encode(platform),
                Esc(platform),
                Esc(platform)
            );
        }
        w!(
            out,
            "</td>\n<td>{}</td>\n<td>{}</td>\n<td>{}</td>\n</tr>\n",
            Esc(item.creator.as_deref().unwrap_or("")),
            item.release_year.map(|y| y.to_string()).unwrap_or_default(),
            item.photo_count
        );
    }
    out.push_str("</tbody>\n</table>\n</div>\n");
}

// ---------------------------------------------------------------------------
// Add / edit form
// ---------------------------------------------------------------------------

pub enum FormMode<'a> {
    New,
    Edit { id: i64, title: &'a str },
}

pub struct ItemFormPage<'a> {
    pub mode: FormMode<'a>,
    pub draft: &'a ItemDraft,
    pub errors: &'a [FieldError],
    /// Platforms already in use, offered as suggestions.
    pub known_platforms: &'a [(String, i64)],
}

pub fn item_form(page: &ItemFormPage<'_>) -> String {
    let mut out = String::new();
    let (heading, action, submit, cancel) = match page.mode {
        FormMode::New => (
            "Add an item".to_owned(),
            "/items".to_owned(),
            "Add item",
            "/".to_owned(),
        ),
        FormMode::Edit { id, title } => (
            format!("Edit “{title}”"),
            format!("/items/{id}"),
            "Save changes",
            format!("/items/{id}"),
        ),
    };
    w!(out, "<h1>{}</h1>\n", Esc(&heading));
    error_summary(&mut out, page.errors);
    if !page.errors.is_empty() && matches!(page.mode, FormMode::New) {
        out.push_str("<p>Any photos you chose need to be selected again.</p>\n");
    }
    w!(
        out,
        "<form method=\"post\" action=\"{action}\" enctype=\"multipart/form-data\">\n\
         <p>Fields marked “required” must be filled in. Everything else is optional.</p>\n"
    );
    let draft = page.draft;
    let errors = page.errors;

    input(
        &mut out,
        "title",
        "Title (required)",
        &draft.title,
        None,
        errors,
        "type=\"text\" required maxlength=\"500\" autocomplete=\"off\"",
    );

    let options: Vec<(&str, &str)> = MediaType::ALL
        .iter()
        .map(|t| (t.key(), t.label()))
        .collect();
    select(
        &mut out,
        "media_type",
        "Media type (required)",
        &draft.media_type,
        Some("Choose a media type"),
        &options,
        errors,
        "required",
    );

    input(
        &mut out,
        "platform",
        "Platform or console",
        &draft.platform,
        Some(
            "For video games, e.g. Nintendo Switch or PlayStation 4. Pick a suggestion or type your own.",
        ),
        errors,
        "type=\"text\" list=\"platform-suggestions\" maxlength=\"100\" autocomplete=\"off\"",
    );
    out.push_str("<datalist id=\"platform-suggestions\">\n");
    let mut suggestions: Vec<&str> = page
        .known_platforms
        .iter()
        .map(|(p, _)| p.as_str())
        .collect();
    for platform in SUGGESTED_PLATFORMS {
        if !suggestions.iter().any(|s| s.eq_ignore_ascii_case(platform)) {
            suggestions.push(platform);
        }
    }
    for platform in suggestions {
        w!(out, "<option value=\"{}\"></option>\n", Esc(platform));
    }
    out.push_str("</datalist>\n");

    input(
        &mut out,
        "creator",
        "Creator",
        &draft.creator,
        Some("Author, artist, director, studio or developer."),
        errors,
        "type=\"text\" maxlength=\"300\"",
    );
    input(
        &mut out,
        "release_year",
        "Release year",
        &draft.release_year,
        Some("4 digits, e.g. 2017."),
        errors,
        "type=\"text\" inputmode=\"numeric\" pattern=\"[0-9]{4}\" maxlength=\"4\" autocomplete=\"off\"",
    );
    input(
        &mut out,
        "identifier",
        "ISBN or barcode",
        &draft.identifier,
        None,
        errors,
        "type=\"text\" maxlength=\"100\" autocomplete=\"off\"",
    );

    let conditions: Vec<(&str, &str)> = CONDITIONS.iter().map(|c| (*c, *c)).collect();
    select(
        &mut out,
        "condition",
        "Condition",
        &draft.condition,
        Some("Not specified"),
        &conditions,
        errors,
        "",
    );

    input(
        &mut out,
        "location",
        "Location",
        &draft.location,
        Some("Where it is kept, e.g. “Living room shelf 2”."),
        errors,
        "type=\"text\" maxlength=\"200\"",
    );

    field_start(&mut out, "notes", "Notes", None, errors);
    w!(
        out,
        "<textarea id=\"notes\" name=\"notes\" rows=\"5\" maxlength=\"10000\"{}>{}</textarea>\n</div>\n",
        described_by("notes", false, errors),
        Esc(&draft.notes)
    );

    if matches!(page.mode, FormMode::New) {
        photo_inputs(&mut out, "Photos (optional)", errors);
    }

    w!(
        out,
        "<div class=\"actions\">\n<button type=\"submit\">{submit}</button>\n<a href=\"{cancel}\">Cancel</a>\n</div>\n</form>\n"
    );

    let title = if errors.is_empty() {
        heading
    } else {
        format!("Error: {heading}")
    };
    let nav = if matches!(page.mode, FormMode::New) {
        Nav::AddItem
    } else {
        Nav::None
    };
    layout(&title, nav, None, &out)
}

/// The two ways to add photos: the camera (on phones) or existing files.
fn photo_inputs(out: &mut String, legend: &str, errors: &[FieldError]) {
    let error = errors.iter().find(|e| e.field == "photos");
    w!(
        out,
        "<fieldset id=\"photos-fieldset\">\n<legend>{}</legend>\n",
        Esc(legend)
    );
    w!(
        out,
        "<p class=\"hint\" id=\"photos-hint\">{ACCEPTED_FORMATS} images.</p>\n"
    );
    if let Some(error) = error {
        w!(
            out,
            "<p class=\"error\" id=\"photos-error\"><strong>Error:</strong> {}</p>\n",
            Esc(&error.message)
        );
    }
    let described = if error.is_some() {
        "photos-hint photos-error"
    } else {
        "photos-hint"
    };
    let invalid = if error.is_some() {
        " aria-invalid=\"true\""
    } else {
        ""
    };
    w!(
        out,
        "<div class=\"field\">\n<label for=\"camera\">Take a photo</label>\n\
         <p class=\"hint\" id=\"camera-hint\">Opens the camera on phones and tablets.</p>\n\
         <input type=\"file\" id=\"camera\" name=\"camera\" accept=\"image/*\" capture=\"environment\" \
         aria-describedby=\"camera-hint {described}\"{invalid}>\n</div>\n\
         <div class=\"field\">\n<label for=\"photos\">Upload photos</label>\n\
         <p class=\"hint\" id=\"photos-multi-hint\">You can choose several files at once.</p>\n\
         <input type=\"file\" id=\"photos\" name=\"photos\" accept=\"image/*\" multiple \
         aria-describedby=\"photos-multi-hint {described}\"{invalid}>\n</div>\n</fieldset>\n"
    );
}

fn error_summary(out: &mut String, errors: &[FieldError]) {
    if errors.is_empty() {
        return;
    }
    out.push_str(
        "<div class=\"error-summary\" role=\"alert\" aria-labelledby=\"error-summary-title\">\n\
         <h2 id=\"error-summary-title\">There is a problem</h2>\n<ul>\n",
    );
    for error in errors {
        w!(
            out,
            "<li><a href=\"#{}\">{}</a></li>\n",
            error.field,
            Esc(&error.message)
        );
    }
    out.push_str("</ul>\n</div>\n");
}

fn described_by(id: &str, has_hint: bool, errors: &[FieldError]) -> String {
    let has_error = errors.iter().any(|e| e.field == id);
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
fn field_start(out: &mut String, id: &str, label: &str, hint: Option<&str>, errors: &[FieldError]) {
    w!(
        out,
        "<div class=\"field\">\n<label for=\"{id}\">{label}</label>\n"
    );
    if let Some(hint) = hint {
        w!(
            out,
            "<p class=\"hint\" id=\"{id}-hint\">{}</p>\n",
            Esc(hint)
        );
    }
    if let Some(error) = errors.iter().find(|e| e.field == id) {
        w!(
            out,
            "<p class=\"error\" id=\"{id}-error\"><strong>Error:</strong> {}</p>\n",
            Esc(&error.message)
        );
    }
}

fn input(
    out: &mut String,
    id: &str,
    label: &str,
    value: &str,
    hint: Option<&str>,
    errors: &[FieldError],
    attrs: &str,
) {
    field_start(out, id, label, hint, errors);
    w!(
        out,
        "<input id=\"{id}\" name=\"{id}\" value=\"{}\" {attrs}{}>\n</div>\n",
        Esc(value),
        described_by(id, hint.is_some(), errors)
    );
}

#[allow(clippy::too_many_arguments)]
fn select(
    out: &mut String,
    id: &str,
    label: &str,
    value: &str,
    empty_option: Option<&str>,
    options: &[(&str, &str)],
    errors: &[FieldError],
    attrs: &str,
) {
    field_start(out, id, label, None, errors);
    w!(
        out,
        "<select id=\"{id}\" name=\"{id}\" {attrs}{}>\n",
        described_by(id, false, errors)
    );
    if let Some(empty) = empty_option {
        w!(out, "<option value=\"\">{empty}</option>\n");
    }
    for (option_value, option_label) in options {
        let selected = if *option_value == value {
            " selected"
        } else {
            ""
        };
        w!(
            out,
            "<option value=\"{}\"{selected}>{}</option>\n",
            Esc(option_value),
            Esc(option_label)
        );
    }
    out.push_str("</select>\n</div>\n");
}

// ---------------------------------------------------------------------------
// Item detail
// ---------------------------------------------------------------------------

pub struct ItemPage<'a> {
    pub item: &'a Item,
    pub photos: &'a [Photo],
    pub notice: Option<Notice>,
    /// Problem with the last "add photos" submission, if any.
    pub photo_error: Option<&'a FieldError>,
}

pub fn item(page: &ItemPage<'_>) -> String {
    let item = page.item;
    let mut out = String::new();
    w!(out, "<h1>{}</h1>\n", Esc(&item.title));
    w!(
        out,
        "<ul class=\"inline-actions\">\n<li><a href=\"/items/{0}/edit\">Edit<span class=\"visually-hidden\"> {1}</span></a></li>\n\
         <li><a href=\"/items/{0}/delete\">Delete<span class=\"visually-hidden\"> {1}</span></a></li>\n</ul>\n",
        item.id,
        Esc(&item.title)
    );

    out.push_str("<h2>Details</h2>\n<dl class=\"details\">\n");
    let mut row = |label: &str, value: &str| {
        if !value.is_empty() {
            w!(out, "<div><dt>{label}</dt><dd>{}</dd></div>\n", Esc(value));
        }
    };
    row("Media type", item.media_type.label());
    row(
        "Platform or console",
        item.platform.as_deref().unwrap_or(""),
    );
    row("Creator", item.creator.as_deref().unwrap_or(""));
    row(
        "Release year",
        &item.release_year.map(|y| y.to_string()).unwrap_or_default(),
    );
    row("ISBN or barcode", item.identifier.as_deref().unwrap_or(""));
    row("Condition", item.condition.as_deref().unwrap_or(""));
    row("Location", item.location.as_deref().unwrap_or(""));
    if let Some(notes) = &item.notes {
        w!(
            out,
            "<div><dt>Notes</dt><dd class=\"notes\">{}</dd></div>\n",
            Esc(notes)
        );
    }
    out.push_str("<div><dt>Added</dt><dd>");
    timestamp(&mut out, &item.created_at);
    out.push_str("</dd></div>\n<div><dt>Last changed</dt><dd>");
    timestamp(&mut out, &item.updated_at);
    out.push_str("</dd></div>\n</dl>\n");

    // Photos.
    w!(
        out,
        "<section aria-labelledby=\"photos-heading\">\n<h2 id=\"photos-heading\" tabindex=\"-1\">Photos ({})</h2>\n",
        page.photos.len()
    );
    if page.photos.is_empty() {
        out.push_str("<p>No photos yet.</p>\n");
    } else {
        out.push_str("<ul class=\"photo-grid\">\n");
        let total = page.photos.len();
        for (index, photo) in page.photos.iter().enumerate() {
            let n = index + 1;
            let alt = format!("Photo {n} of {total}: {}", item.title);
            w!(
                out,
                "<li>\n<figure>\n<a href=\"/photos/{id}\"><img src=\"/photos/{id}\" alt=\"{alt}\" loading=\"lazy\"></a>\n\
                 <figcaption>Photo {n}",
                id = photo.id,
                alt = Esc(&alt)
            );
            if let Some(name) = &photo.original_name {
                w!(out, " ({})", Esc(name));
            }
            out.push_str(", added ");
            timestamp(&mut out, &photo.created_at);
            w!(
                out,
                "</figcaption>\n</figure>\n<form method=\"post\" action=\"/photos/{}/delete\">\n\
                 <button type=\"submit\">Delete photo {n}</button>\n</form>\n</li>\n",
                photo.id
            );
        }
        out.push_str("</ul>\n");
    }

    w!(
        out,
        "<h3 id=\"add-photos\">Add photos</h3>\n<form method=\"post\" action=\"/items/{}/photos\" \
         enctype=\"multipart/form-data\" aria-labelledby=\"add-photos\">\n",
        item.id
    );
    let errors: Vec<FieldError> = page.photo_error.cloned().into_iter().collect();
    photo_inputs(&mut out, "New photos", &errors);
    out.push_str("<div class=\"actions\">\n<button type=\"submit\">Upload photos</button>\n</div>\n</form>\n</section>\n");
    out.push_str("<p><a href=\"/\">Back to inventory</a></p>\n");

    let notice = page
        .photo_error
        .map(|_| Notice::Error("The photos could not be added. See the “Add photos” form."))
        .or(page.notice);
    let title = if page.photo_error.is_some() {
        format!("Error: {}", item.title)
    } else {
        item.title.clone()
    };
    layout(&title, Nav::None, notice.as_ref(), &out)
}

// ---------------------------------------------------------------------------
// Delete confirmation and errors
// ---------------------------------------------------------------------------

pub fn confirm_delete(item: &Item) -> String {
    let mut out = String::new();
    w!(out, "<h1>Delete “{}”?</h1>\n", Esc(&item.title));
    w!(
        out,
        "<p>This permanently deletes the item{}. It cannot be undone.</p>\n\
         <form method=\"post\" action=\"/items/{}/delete\">\n<div class=\"actions\">\n\
         <button type=\"submit\">Yes, delete it</button>\n<a href=\"/items/{}\">No, go back</a>\n</div>\n</form>\n",
        if item.photo_count > 0 {
            format!(
                " and its {}",
                plural(item.photo_count as usize, "photo", "photos")
            )
        } else {
            String::new()
        },
        item.id,
        item.id
    );
    layout(&format!("Delete {}?", item.title), Nav::None, None, &out)
}

pub fn error_page(title: &str, message: &str) -> String {
    let body = format!(
        "<h1>{}</h1>\n<p>{}</p>\n<p><a href=\"/\">Back to inventory</a></p>\n",
        Esc(title),
        Esc(message)
    );
    layout(title, Nav::None, None, &body)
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
        assert_eq!(Esc("plain").to_string(), "plain");
    }

    #[test]
    fn form_links_errors_to_fields() {
        let draft = ItemDraft::default();
        let errors = draft.validate().unwrap_err();
        let html = item_form(&ItemFormPage {
            mode: FormMode::New,
            draft: &draft,
            errors: &errors,
            known_platforms: &[],
        });
        assert!(html.contains("<title>Error: Add an item"));
        assert!(html.contains("<a href=\"#title\">Enter a title</a>"));
        assert!(html.contains("aria-describedby=\"title-error\" aria-invalid=\"true\""));
        assert!(html.contains("capture=\"environment\""));
    }
}
