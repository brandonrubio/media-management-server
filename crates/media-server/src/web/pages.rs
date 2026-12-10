//! Inventory pages: browsing, a title's page, and the add/edit forms.

use std::fmt::Write as _;

use media_core::model::{
    Category, Copy, Cover, CoverSource, CoverStatus, Draft, FieldError, FieldSpec, Format, Work,
    condition_label, display_value, plain_text,
};
use media_core::photos::ACCEPTED_FORMATS;
use media_core::query::{Facets, Ownership, Sort, WorkQuery};
use serde_json::Value;

use super::html::{
    Esc, Nav, Notice, error_summary, layout, plural, schema_field, select, timestamp, url, w,
};

// ---------------------------------------------------------------------------
// Browse
// ---------------------------------------------------------------------------

pub struct IndexPage<'a> {
    pub query: &'a WorkQuery,
    pub facets: &'a Facets,
    /// Every matching work; only the current page is shown.
    pub works: &'a [Work],
    /// 1-based page number (out-of-range numbers show the last page).
    pub page: usize,
    pub notice: Option<Notice>,
}

/// Titles shown per page of results.
pub const PAGE_SIZE: usize = 50;

/// The query string for `q` on `page`, e.g. `?category=book&q=dune&page=2`.
pub fn query_string(q: &WorkQuery, page: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut add = |name: &str, value: &str| parts.push(format!("{name}={}", url(value)));
    if let Some(c) = q.category {
        add("category", c.key());
    }
    if !q.text.trim().is_empty() {
        add("q", q.text.trim());
    }
    if let Some(f) = q.format {
        add("format", f.key());
    }
    if let Some(p) = &q.platform {
        add("platform", p);
    }
    if let Some(s) = &q.storefront {
        add("storefront", s);
    }
    if let Some(g) = &q.genre {
        add("genre", g);
    }
    if let Some(o) = q.ownership {
        add("ownership", o.key());
    }
    if let Some(s) = q.sort {
        add("sort", s.key());
    }
    if page > 1 {
        add("page", &page.to_string());
    }
    if parts.is_empty() {
        "/".to_owned()
    } else {
        format!("/?{}", parts.join("&amp;"))
    }
}

pub fn index(page: &IndexPage<'_>) -> String {
    let q = page.query;
    let f = page.facets;
    let mut out = String::new();
    let heading = q.category.map_or("Inventory", Category::plural);
    w!(out, "<h1>{heading}</h1>\n");

    // Category tabs (plain links; the current one is marked for screen readers).
    out.push_str("<nav aria-label=\"Categories\">\n<ul class=\"tabs\">\n");
    let current = |is: bool| if is { " aria-current=\"page\"" } else { "" };
    w!(
        out,
        "<li><a href=\"/\"{}>Everything ({})</a></li>\n",
        current(q.category.is_none()),
        f.total
    );
    for c in &f.categories {
        w!(
            out,
            "<li><a href=\"/?category={}\"{}>{} ({})</a></li>\n",
            c.value.key(),
            current(q.category == Some(c.value)),
            c.label,
            c.count
        );
    }
    out.push_str("</ul>\n</nav>\n");

    // Search and filters.
    out.push_str(
        "<search>\n<form method=\"get\" action=\"/\" aria-labelledby=\"search-heading\">\n",
    );
    out.push_str("<h2 id=\"search-heading\" class=\"visually-hidden\">Search and filter</h2>\n");
    if let Some(c) = q.category {
        w!(
            out,
            "<input type=\"hidden\" name=\"category\" value=\"{}\">\n",
            c.key()
        );
    }
    w!(
        out,
        "<div class=\"field\">\n<label for=\"q\">Search</label>\n\
         <p class=\"hint\" id=\"q-hint\">Title, people, platform, ISBN, barcode or notes. Typos are fine; \
         the closest matches are listed first.</p>\n\
         <input type=\"search\" id=\"q\" name=\"q\" value=\"{}\" aria-describedby=\"q-hint\" \
         autocomplete=\"off\" spellcheck=\"false\">\n</div>\n",
        Esc(&q.text)
    );
    out.push_str("<details class=\"filters\"");
    let open = q.format.is_some()
        || q.platform.is_some()
        || q.storefront.is_some()
        || q.genre.is_some()
        || q.ownership.is_some()
        || q.sort.is_some();
    if open {
        out.push_str(" open");
    }
    out.push_str(
        ">\n<summary>Filters and sorting</summary>\n<fieldset>\n<legend>Filters</legend>\n",
    );
    let formats: Vec<(String, String)> = f
        .formats
        .iter()
        .map(|c| {
            (
                c.value.key().to_owned(),
                format!("{} ({})", c.label, c.count),
            )
        })
        .collect();
    fn opts(list: &[(String, String)]) -> Vec<(&str, &str)> {
        list.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect()
    }
    select(
        &mut out,
        "format",
        "Format",
        q.format.map_or("", Format::key),
        "",
        Some("Any format"),
        &opts(&formats),
        &[],
    );
    let ownership = [("physical", "Physical"), ("digital", "Digital")];
    select(
        &mut out,
        "ownership",
        "Physical or digital",
        q.ownership.map_or("", Ownership::key),
        "",
        Some("Both"),
        &ownership,
        &[],
    );
    let facet = |list: &[media_core::query::Count<String>]| -> Vec<(String, String)> {
        list.iter()
            .map(|c| (c.value.clone(), format!("{} ({})", c.label, c.count)))
            .collect()
    };
    let platforms = facet(&f.platforms);
    if !platforms.is_empty() || q.platform.is_some() {
        select(
            &mut out,
            "platform",
            "Platform",
            q.platform.as_deref().unwrap_or(""),
            "",
            Some("Any platform"),
            &opts(&platforms),
            &[],
        );
    }
    let stores = facet(&f.storefronts);
    if !stores.is_empty() || q.storefront.is_some() {
        select(
            &mut out,
            "storefront",
            "Store",
            q.storefront.as_deref().unwrap_or(""),
            "",
            Some("Any store"),
            &opts(&stores),
            &[],
        );
    }
    let genres = facet(&f.genres);
    if !genres.is_empty() || q.genre.is_some() {
        select(
            &mut out,
            "genre",
            "Genre",
            q.genre.as_deref().unwrap_or(""),
            "",
            Some("Any genre"),
            &opts(&genres),
            &[],
        );
    }
    out.push_str("</fieldset>\n");
    let sorts: Vec<(&str, &str)> = Sort::ALL.iter().map(|s| (s.key(), s.label())).collect();
    select(
        &mut out,
        "sort",
        "Sort by",
        q.effective_sort().key(),
        "",
        None,
        &sorts,
        &[],
    );
    out.push_str("</details>\n");
    let clear = q
        .category
        .map_or_else(|| "/".to_owned(), |c| format!("/?category={}", c.key()));
    w!(
        out,
        "<div class=\"actions\">\n<button type=\"submit\">Search</button>\n<a href=\"{clear}\">Clear search and filters</a>\n</div>\n</form>\n</search>\n"
    );

    // Results.
    let count = page.works.len();
    let pages = count.div_ceil(PAGE_SIZE).max(1);
    let current = page.page.clamp(1, pages);
    let first = (current - 1) * PAGE_SIZE;
    let shown = &page.works[first.min(count)..(first + PAGE_SIZE).min(count)];
    out.push_str(
        "<h2 id=\"results-heading\">Results</h2>\n<p id=\"results-summary\" role=\"status\">",
    );
    if q.is_filtered() {
        w!(out, "{} found", plural(count, "title", "titles"));
        if !q.text.trim().is_empty() {
            w!(out, " for “{}”", Esc(q.text.trim()));
        }
        w!(out, ".");
    } else {
        w!(
            out,
            "{} in your inventory.",
            plural(count, "title", "titles")
        );
    }
    if pages > 1 {
        w!(
            out,
            " Showing {}–{}, page {current} of {pages}.",
            first + 1,
            first + shown.len()
        );
    }
    out.push_str("</p>\n");

    if page.works.is_empty() {
        if f.total == 0 {
            out.push_str("<p>Your inventory is empty. <a href=\"/works/new\">Add your first title</a>.</p>\n");
        } else {
            w!(
                out,
                "<p>Nothing matched. Try fewer or different words, or <a href=\"{clear}\">clear the search and filters</a>.</p>\n"
            );
        }
    } else {
        works_table(&mut out, shown, q.category.is_none());
        pagination(&mut out, q, current, pages);
    }

    let mut title = if q.text.trim().is_empty() {
        format!("{heading} ({})", plural(count, "title", "titles"))
    } else {
        format!(
            "{} for “{}”",
            plural(count, "result", "results"),
            q.text.trim()
        )
    };
    if pages > 1 {
        w!(title, ", page {current} of {pages}");
    }
    layout(&title, Nav::Inventory, page.notice.as_ref(), &out)
}

/// Previous, next and nearby page links. Plain links, so they work without
/// JavaScript and can be bookmarked.
fn pagination(out: &mut String, q: &WorkQuery, current: usize, pages: usize) {
    if pages <= 1 {
        return;
    }
    out.push_str("<nav class=\"pagination\" aria-label=\"Result pages\">\n<ul>\n");
    if current > 1 {
        w!(
            out,
            "<li><a href=\"{}\" rel=\"prev\">Previous<span class=\"visually-hidden\"> page</span></a></li>\n",
            query_string(q, current - 1)
        );
    }
    // First, last, and two either side of the current page.
    let mut last_shown = 0;
    for n in 1..=pages {
        if n != 1 && n != pages && n.abs_diff(current) > 2 {
            continue;
        }
        if n > last_shown + 1 {
            out.push_str("<li aria-hidden=\"true\">…</li>\n");
        }
        last_shown = n;
        if n == current {
            w!(
                out,
                "<li><a href=\"{}\" aria-current=\"page\"><span class=\"visually-hidden\">Page </span>{n}</a></li>\n",
                query_string(q, n)
            );
        } else {
            w!(
                out,
                "<li><a href=\"{}\"><span class=\"visually-hidden\">Page </span>{n}</a></li>\n",
                query_string(q, n)
            );
        }
    }
    if current < pages {
        w!(
            out,
            "<li><a href=\"{}\" rel=\"next\">Next<span class=\"visually-hidden\"> page</span></a></li>\n",
            query_string(q, current + 1)
        );
    }
    out.push_str("</ul>\n</nav>\n");
}

/// The results table. On narrow screens CSS shows each row as a stacked
/// block with its column names; the explicit roles keep it a table for
/// screen readers, since some browsers drop table semantics when the
/// display type changes.
fn works_table(out: &mut String, works: &[Work], show_category: bool) {
    out.push_str(
        "<div class=\"table-scroll\" role=\"region\" aria-labelledby=\"results-heading\" tabindex=\"0\">\n\
         <table class=\"stack\" role=\"table\" aria-describedby=\"results-summary\">\n<thead role=\"rowgroup\">\n\
         <tr role=\"row\"><th scope=\"col\" role=\"columnheader\">Title</th>",
    );
    if show_category {
        out.push_str("<th scope=\"col\" role=\"columnheader\">Category</th>");
    }
    out.push_str(
        "<th scope=\"col\" role=\"columnheader\">Owned as</th><th scope=\"col\" role=\"columnheader\">People</th>\
         <th scope=\"col\" role=\"columnheader\">Year</th></tr>\n</thead>\n<tbody role=\"rowgroup\">\n",
    );
    for work in works {
        w!(
            out,
            "<tr role=\"row\">\n<th scope=\"row\" role=\"rowheader\"><a href=\"/works/{}\">{}</a></th>\n",
            work.id,
            Esc(&work.display_title())
        );
        if show_category {
            w!(
                out,
                "<td role=\"cell\" data-label=\"Category\">{}</td>\n",
                work.category.label()
            );
        }
        let owned: Vec<String> = work
            .copies
            .iter()
            .map(|c| c.summary(work.category))
            .collect();
        let owned = if owned.is_empty() {
            "No copies recorded".to_owned()
        } else {
            owned.join("; ")
        };
        w!(
            out,
            "<td role=\"cell\" data-label=\"Owned as\">{}</td>\n\
             <td role=\"cell\" data-label=\"People\">{}</td>\n\
             <td role=\"cell\" data-label=\"Year\">{}</td>\n</tr>\n",
            Esc(&owned),
            Esc(&work.creators.join(", ")),
            work.year.map(|y| y.to_string()).unwrap_or_default()
        );
    }
    out.push_str("</tbody>\n</table>\n</div>\n");
}

// ---------------------------------------------------------------------------
// Adding: choose a category, then the form
// ---------------------------------------------------------------------------

pub fn choose_category(error: bool) -> String {
    let mut out = String::from("<h1>Add a title</h1>\n");
    let errors = if error {
        vec![FieldError::new("category", "Choose what you are adding")]
    } else {
        Vec::new()
    };
    error_summary(&mut out, &errors);
    out.push_str("<form method=\"get\" action=\"/works/new\">\n");
    let options: Vec<(&str, &str)> = [
        (
            Category::FilmTv,
            "Film or TV (DVD, Blu-ray, 4K Ultra HD or digital)",
        ),
        (Category::Book, "Book (print, e-book or audiobook)"),
        (Category::GraphicNovel, "Graphic novel or comic"),
        (
            Category::VideoGame,
            "Video game (console, PC, physical or digital)",
        ),
        (Category::Other, "Something else"),
    ]
    .iter()
    .map(|(c, label)| (c.key(), *label))
    .collect();
    super::html::radios(
        &mut out,
        "category",
        "What are you adding?",
        "",
        "The next page asks for the details that fit what you choose.",
        &options,
        &errors,
        true,
    );
    out.push_str("<div class=\"actions\">\n<button type=\"submit\">Continue</button>\n<a href=\"/\">Cancel</a>\n</div>\n</form>\n");
    let title = if error {
        "Error: Add a title"
    } else {
        "Add a title"
    };
    layout(title, Nav::Add, None, &out)
}

pub enum WorkFormMode<'a> {
    New,
    Edit { work: &'a Work },
}

pub struct WorkFormPage<'a> {
    pub mode: WorkFormMode<'a>,
    pub category: Category,
    pub work: &'a Draft,
    /// The first copy's values (new titles only).
    pub copy: &'a Draft,
    pub errors: &'a [FieldError],
    pub known_platforms: &'a [String],
    /// Photo autofill (new titles only).
    pub scan: ScanState<'a>,
}

/// The "Fill in from photos" part of the add form.
#[derive(Default)]
pub struct ScanState<'a> {
    /// Show the scan form (autofill is configured).
    pub enabled: bool,
    /// Scan photos kept on the server until the title is added.
    pub pending: &'a [String],
    /// Which of them is the front, used as the cover.
    pub front: Option<&'a str>,
    /// Whether "save the scan photos" is ticked.
    pub keep: bool,
    /// What the scan filled in, one paragraph each.
    pub summary: &'a [String],
}

/// Form controls of the scan form, and where its errors point.
pub const SCAN_SIDES: [(&str, &str); 3] = [
    ("scan_front", "Front"),
    ("scan_back", "Back"),
    ("scan_spine", "Spine"),
];

fn scan_form(out: &mut String, category: Category, errors: &[FieldError]) {
    let error = errors.iter().find(|e| e.field.starts_with("scan_"));
    w!(
        out,
        "<form method=\"post\" action=\"/works/new/scan\" enctype=\"multipart/form-data\" novalidate>\n\
         <input type=\"hidden\" name=\"category\" value=\"{}\">\n\
         <fieldset id=\"scan\" class=\"field\">\n<legend>Fill in from photos</legend>\n\
         <p class=\"hint\" id=\"scan-hint\">Do this first. Take a photo of the front, back and spine, \
         or any of them, and the form below is filled in from what is printed on them. \
         It can take up to a minute. Check every field before adding. JPEG, PNG or WebP images, up to 7 MB each.</p>\n",
        category.key()
    );
    if let Some(error) = error {
        w!(
            out,
            "<p class=\"error\" id=\"scan-error\"><strong>Error:</strong> {}</p>\n",
            Esc(&error.message)
        );
    }
    let (described, invalid) = if error.is_some() {
        ("scan-hint scan-error", " aria-invalid=\"true\"")
    } else {
        ("scan-hint", "")
    };
    for (id, label) in SCAN_SIDES {
        w!(
            out,
            "<div class=\"field\">\n<label for=\"{id}\">{label}</label>\n\
             <input type=\"file\" id=\"{id}\" name=\"{id}\" accept=\"image/*\" capture=\"environment\" \
             aria-describedby=\"{described}\"{invalid}>\n</div>\n"
        );
    }
    out.push_str(
        "</fieldset>\n<div class=\"actions\">\n<button type=\"submit\">Fill in from photos</button>\n</div>\n</form>\n",
    );
}

fn pending_photos(out: &mut String, scan: &ScanState<'_>, errors: &[FieldError]) {
    if scan.pending.is_empty() {
        return;
    }
    for name in scan.pending {
        w!(
            out,
            "<input type=\"hidden\" name=\"pending_photo\" value=\"{}\">\n",
            Esc(name)
        );
    }
    if let Some(front) = scan.front.filter(|f| scan.pending.iter().any(|p| p == f)) {
        w!(
            out,
            "<input type=\"hidden\" name=\"pending_front\" value=\"{}\">\n",
            Esc(front)
        );
    }
    let mut label = match scan.pending.len() {
        1 => "Save the photo from “Fill in from photos” with this copy".to_owned(),
        n => format!("Save the {n} photos from “Fill in from photos” with this copy"),
    };
    if scan.front.is_some() {
        label.push_str(", and use the front as the cover");
    }
    super::html::checkbox(out, "keep_scan_photos", &label, scan.keep, "", errors);
}

fn fields_block(
    out: &mut String,
    category: Category,
    fields: &[FieldSpec],
    prefix: &str,
    draft: &Draft,
    errors: &[FieldError],
    known_platforms: &[String],
) {
    for spec in fields {
        schema_field(
            out,
            category,
            spec,
            prefix,
            draft.get(spec.key),
            errors,
            known_platforms,
        );
    }
}

pub fn work_form(page: &WorkFormPage<'_>) -> String {
    let c = page.category;
    let mut out = String::new();
    let (heading, action, submit, cancel) = match page.mode {
        WorkFormMode::New => (
            format!("Add a {}", c.noun()),
            "/works".to_owned(),
            "Add title",
            "/works/new".to_owned(),
        ),
        WorkFormMode::Edit { work } => (
            format!("Edit “{}”", work.display_title()),
            format!("/works/{}", work.id),
            "Save changes",
            format!("/works/{}", work.id),
        ),
    };
    w!(out, "<h1>{}</h1>\n", Esc(&heading));
    error_summary(&mut out, page.errors);
    let is_new = matches!(page.mode, WorkFormMode::New);
    if !page.scan.summary.is_empty() {
        out.push_str("<div class=\"notice\" role=\"status\">\n");
        for line in page.scan.summary {
            w!(out, "<p>{}</p>\n", Esc(line));
        }
        out.push_str("</div>\n");
    }
    let form_errors = page.errors.iter().any(|e| !e.field.starts_with("scan_"));
    if form_errors && is_new && !page.scan.enabled {
        out.push_str("<p>Any photos you chose below need to be selected again.</p>\n");
    }
    if is_new && page.scan.enabled {
        scan_form(&mut out, c, page.errors);
    }
    w!(
        out,
        "<form method=\"post\" action=\"{action}\" enctype=\"multipart/form-data\" novalidate>\n\
         <input type=\"hidden\" name=\"category\" value=\"{}\">\n\
         <p>Only fields marked “required” must be filled in.</p>\n",
        c.key()
    );
    if let WorkFormMode::Edit { work } = page.mode {
        w!(
            out,
            "<input type=\"hidden\" name=\"version\" value=\"{}\">\n",
            work.version
        );
    }
    out.push_str("<fieldset>\n<legend>About the title</legend>\n");
    fields_block(
        &mut out,
        c,
        c.work_fields(),
        "",
        page.work,
        page.errors,
        page.known_platforms,
    );
    out.push_str("</fieldset>\n");
    if is_new {
        out.push_str(
            "<fieldset>\n<legend>The copy you own</legend>\n\
             <p class=\"hint\">If you own it in more than one format, add the others from the title's page afterwards.</p>\n",
        );
        fields_block(
            &mut out,
            c,
            c.copy_fields(),
            "copy_",
            page.copy,
            page.errors,
            page.known_platforms,
        );
        pending_photos(&mut out, &page.scan, page.errors);
        // With autofill, photos are taken at the top of the form instead.
        if !page.scan.enabled {
            photo_inputs(&mut out, "Photos of this copy (optional)", page.errors);
        }
        out.push_str("</fieldset>\n");
    }
    w!(
        out,
        "<div class=\"actions\">\n<button type=\"submit\">{submit}</button>\n<a href=\"{cancel}\">Cancel</a>\n</div>\n</form>\n"
    );
    let title = if page.errors.is_empty() {
        heading
    } else {
        format!("Error: {heading}")
    };
    let nav = if is_new { Nav::Add } else { Nav::None };
    layout(&title, nav, None, &out)
}

pub struct CopyFormPage<'a> {
    pub work: &'a Work,
    /// `None` when adding a new copy.
    pub copy: Option<&'a Copy>,
    pub draft: &'a Draft,
    pub errors: &'a [FieldError],
    pub known_platforms: &'a [String],
}

pub fn copy_form(page: &CopyFormPage<'_>) -> String {
    let work = page.work;
    let c = work.category;
    let mut out = String::new();
    let (heading, action, submit) = match page.copy {
        None => (
            format!("Add a copy of “{}”", work.display_title()),
            format!("/works/{}/copies", work.id),
            "Add copy",
        ),
        Some(copy) => (
            format!(
                "Edit copy: {} of “{}”",
                copy.summary(c),
                work.display_title()
            ),
            format!("/copies/{}", copy.id),
            "Save copy",
        ),
    };
    w!(out, "<h1>{}</h1>\n", Esc(&heading));
    error_summary(&mut out, page.errors);
    w!(
        out,
        "<form method=\"post\" action=\"{action}\" enctype=\"multipart/form-data\" novalidate>\n\
         <p>Only fields marked “required” must be filled in.</p>\n"
    );
    if let Some(copy) = page.copy {
        w!(
            out,
            "<input type=\"hidden\" name=\"version\" value=\"{}\">\n",
            copy.version
        );
    }
    fields_block(
        &mut out,
        c,
        c.copy_fields(),
        "",
        page.draft,
        page.errors,
        page.known_platforms,
    );
    if page.copy.is_none() {
        photo_inputs(&mut out, "Photos of this copy (optional)", page.errors);
    }
    w!(
        out,
        "<div class=\"actions\">\n<button type=\"submit\">{submit}</button>\n<a href=\"/works/{}\">Cancel</a>\n</div>\n</form>\n",
        work.id
    );
    let title = if page.errors.is_empty() {
        heading
    } else {
        format!("Error: {heading}")
    };
    layout(&title, Nav::None, None, &out)
}

/// The two ways to add photos: the camera (on phones) or existing files.
pub fn photo_inputs(out: &mut String, legend: &str, errors: &[FieldError]) {
    let error = errors.iter().find(|e| e.field == "photos");
    w!(
        out,
        "<fieldset id=\"photos-fieldset\" class=\"field\">\n<legend>{}</legend>\n",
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

// ---------------------------------------------------------------------------
// A title's page
// ---------------------------------------------------------------------------

/// A link to the title in another service, e.g. "Play in Jellyfin (Home)".
pub struct ExternalLink {
    pub label: String,
    pub url: String,
}

pub struct WorkPage<'a> {
    pub work: &'a Work,
    pub notice: Option<Notice>,
    pub links: &'a [ExternalLink],
    pub can_generate_covers: bool,
    /// Official cover art can be looked up online for this title.
    pub can_find_covers: bool,
    /// An error from the last photo or cover action, shown on its form.
    pub error: Option<(&'a str, &'a FieldError)>,
}

fn details_list(
    out: &mut String,
    category: Category,
    fields: &[FieldSpec],
    value: impl Fn(&str) -> Option<Value>,
) {
    out.push_str("<dl class=\"details\">\n");
    for spec in fields {
        if spec.key == "title" {
            continue;
        }
        let Some(v) = value(spec.key) else { continue };
        let text = match spec.key {
            "condition" => condition_label(&plain_text(&v)).to_owned(),
            _ => display_value(category, spec, &v),
        };
        if text.is_empty() {
            continue;
        }
        let class = if spec.key == "notes" {
            " class=\"notes\""
        } else {
            ""
        };
        w!(
            out,
            "<div><dt>{}</dt><dd{class}>{}</dd></div>\n",
            Esc(spec.label),
            Esc(&text)
        );
    }
    out.push_str("</dl>\n");
}

pub fn work(page: &WorkPage<'_>) -> String {
    let work = page.work;
    let c = work.category;
    let title = work.display_title();
    let mut out = String::new();
    w!(out, "<h1>{}</h1>\n", Esc(&title));
    w!(
        out,
        "<p class=\"lede\">{}{}</p>\n",
        c.label(),
        work.year.map(|y| format!(", {y}")).unwrap_or_default()
    );
    w!(
        out,
        "<ul class=\"inline-actions\">\n\
         <li><a href=\"/works/{0}/edit\">Edit details<span class=\"visually-hidden\"> of {1}</span></a></li>\n\
         <li><a href=\"/works/{0}/copies/new\">Add another copy or format</a></li>\n\
         <li><a href=\"/works/{0}/delete\">Delete<span class=\"visually-hidden\"> {1}</span></a></li>\n</ul>\n",
        work.id,
        Esc(&title)
    );
    // With a cover, wider screens show it beside the details.
    let cover = work.cover();
    if let Some(cover) = cover {
        w!(
            out,
            "<div class=\"work-summary\">\n<figure class=\"cover\">\n\
             <img src=\"/covers/{}\" alt=\"Cover of {}\" decoding=\"async\">\n</figure>\n<div>\n",
            cover.id,
            Esc(&title)
        );
    }

    out.push_str("<h2>Details</h2>\n");
    details_list(&mut out, c, c.work_fields(), |k| work.value(k));
    if !page.links.is_empty() || !work.external_ids.is_empty() {
        out.push_str("<h3>Elsewhere</h3>\n<ul>\n");
        for link in page.links {
            w!(
                out,
                "<li><a href=\"{}\" rel=\"noreferrer\">{}</a></li>\n",
                Esc(&link.url),
                Esc(&link.label)
            );
        }
        for (scheme, id) in &work.external_ids {
            if !scheme.contains(':') {
                w!(
                    out,
                    "<li>{}: {}</li>\n",
                    Esc(&scheme.replace('_', " ").to_uppercase()),
                    Esc(id)
                );
            }
        }
        out.push_str("</ul>\n");
    }
    if cover.is_some() {
        out.push_str("</div>\n</div>\n");
    }

    // Copies.
    w!(
        out,
        "<h2 id=\"copies-heading\">Copies you own ({})</h2>\n",
        work.copies.len()
    );
    if work.copies.is_empty() {
        w!(
            out,
            "<p>No copies recorded. <a href=\"/works/{}/copies/new\">Add a copy</a>.</p>\n",
            work.id
        );
    }
    for (n, copy) in work.copies.iter().enumerate() {
        copy_section(&mut out, page, copy, n + 1);
    }

    // Covers.
    cover_section(&mut out, page);

    out.push_str("<p><a href=\"/\">Back to the inventory</a></p>\n");
    let notice = page
        .error
        .map(|_| Notice::Error("That did not work. The reason is shown next to the form below."))
        .or(page.notice);
    let page_title = if page.error.is_some() {
        format!("Error: {title}")
    } else {
        title
    };
    layout(&page_title, Nav::None, notice.as_ref(), &out)
}

fn copy_section(out: &mut String, page: &WorkPage<'_>, copy: &Copy, n: usize) {
    let work = page.work;
    let c = work.category;
    let summary = copy.summary(c);
    w!(
        out,
        "<section class=\"copy\" aria-labelledby=\"copy-{0}-heading\">\n<h3 id=\"copy-{0}-heading\" tabindex=\"-1\">Copy {n}: {1}</h3>\n",
        copy.id,
        Esc(&summary)
    );
    w!(
        out,
        "<ul class=\"inline-actions\">\n\
         <li><a href=\"/copies/{0}/edit\">Edit<span class=\"visually-hidden\"> copy {n}</span></a></li>\n\
         <li><a href=\"/copies/{0}/delete\">Delete<span class=\"visually-hidden\"> copy {n}</span></a></li>\n</ul>\n",
        copy.id
    );
    details_list(out, c, c.copy_fields(), |k| copy.value(k));

    let total = copy.photos.len();
    w!(out, "<h4>Photos ({total})</h4>\n");
    if total > 0 {
        out.push_str("<ul class=\"photo-grid\">\n");
        for (i, photo) in copy.photos.iter().enumerate() {
            let alt = photo.alt_text.clone().unwrap_or_else(|| {
                format!(
                    "Photo {} of {total}, copy {n} of {}",
                    i + 1,
                    work.display_title()
                )
            });
            w!(
                out,
                "<li>\n<figure>\n<a href=\"/photos/{id}\"><img src=\"/photos/{id}\" alt=\"{alt}\" loading=\"lazy\"></a>\n</figure>\n",
                id = photo.id,
                alt = Esc(&alt),
            );
            w!(
                out,
                "<ul class=\"inline-actions\">\n\
                 <li><a href=\"/photos/{id}/edit\">Describe photo {num}<span class=\"visually-hidden\"> for screen readers</span></a></li>\n</ul>\n",
                id = photo.id,
                num = i + 1
            );
            if page.can_generate_covers {
                w!(
                    out,
                    "<form method=\"post\" action=\"/photos/{}/cover\">\n<button type=\"submit\">Make a cover from photo {}</button>\n</form>\n",
                    photo.id,
                    i + 1
                );
                if let Some((form, error)) = page.error
                    && form == format!("cover-{}", photo.id)
                {
                    w!(
                        out,
                        "<p class=\"error\" role=\"alert\"><strong>Error:</strong> {}</p>\n",
                        Esc(&error.message)
                    );
                }
            }
            w!(
                out,
                "<form method=\"post\" action=\"/photos/{}/delete\">\n<button type=\"submit\">Delete photo {}</button>\n</form>\n</li>\n",
                photo.id,
                i + 1
            );
        }
        out.push_str("</ul>\n");
    }
    if page.can_generate_covers && total > 0 {
        out.push_str(
            "<p class=\"hint\">Making a cover sends the photo to the cover generator set up for this server, \
             and can take up to a minute. You review the result before it is used; the photo is kept.</p>\n",
        );
    }
    w!(
        out,
        "<form method=\"post\" action=\"/copies/{}/photos\" enctype=\"multipart/form-data\" aria-label=\"Add photos to copy {n}\">\n",
        copy.id
    );
    let errors: Vec<FieldError> = page
        .error
        .filter(|(form, _)| *form == format!("photos-{}", copy.id))
        .map(|(_, e)| e.clone())
        .into_iter()
        .collect();
    photo_inputs(out, &format!("Add photos to copy {n}"), &errors);
    out.push_str("<div class=\"actions\">\n<button type=\"submit\">Upload photos</button>\n</div>\n</form>\n</section>\n");
}

fn cover_section(out: &mut String, page: &WorkPage<'_>) {
    let work = page.work;
    out.push_str("<section aria-labelledby=\"cover-heading\">\n<h2 id=\"cover-heading\" tabindex=\"-1\">Cover image</h2>\n");
    match work.cover() {
        Some(_) => out.push_str("<p>The cover shown at the top of this page.</p>\n"),
        None => out.push_str("<p>No cover image yet.</p>\n"),
    }
    let pending: Vec<&Cover> = work
        .covers
        .iter()
        .filter(|c| c.status == CoverStatus::Pending)
        .collect();
    if !pending.is_empty() {
        w!(
            out,
            "<p>{} waiting for your review:</p>\n<ul>\n",
            plural(pending.len(), "cover is", "covers are")
        );
        for cover in pending {
            w!(
                out,
                "<li><a href=\"/covers/{}/review\">Review cover {} on ",
                cover.id,
                match (cover.source, cover.generator.as_deref()) {
                    (CoverSource::Integration, Some(from)) => format!("from {}, found", Esc(from)),
                    _ => "made".to_owned(),
                }
            );
            timestamp(out, &cover.created_at);
            out.push_str("</a></li>\n");
        }
        out.push_str("</ul>\n");
    }
    let others: Vec<&Cover> = work
        .covers
        .iter()
        .filter(|c| c.status == CoverStatus::Rejected)
        .collect();
    if !others.is_empty() {
        w!(
            out,
            "<details>\n<summary>Earlier covers ({})</summary>\n<ul>\n",
            others.len()
        );
        for cover in others {
            w!(
                out,
                "<li><a href=\"/covers/{}/review\">Cover added ",
                cover.id
            );
            timestamp(out, &cover.created_at);
            out.push_str("</a></li>\n");
        }
        out.push_str("</ul>\n</details>\n");
    }
    w!(
        out,
        "<form method=\"post\" action=\"/works/{}/covers\" enctype=\"multipart/form-data\">\n\
         <div class=\"field\">\n<label for=\"cover\">Upload a cover image</label>\n\
         <p class=\"hint\" id=\"cover-hint\">A finished image of the front cover, e.g. a scan. It replaces the current cover. {ACCEPTED_FORMATS}.</p>\n",
        work.id
    );
    let error = page
        .error
        .filter(|(form, _)| *form == "cover-upload")
        .map(|(_, e)| e);
    if let Some(error) = error {
        w!(
            out,
            "<p class=\"error\" id=\"cover-error\"><strong>Error:</strong> {}</p>\n",
            Esc(&error.message)
        );
    }
    let (described, invalid) = if error.is_some() {
        ("cover-hint cover-error", " aria-invalid=\"true\"")
    } else {
        ("cover-hint", "")
    };
    w!(
        out,
        "<input type=\"file\" id=\"cover\" name=\"cover\" accept=\"image/*\" aria-describedby=\"{described}\"{invalid}>\n</div>\n\
         <div class=\"actions\">\n<button type=\"submit\">Upload cover</button>\n</div>\n</form>\n"
    );
    if page.can_find_covers {
        w!(
            out,
            "<form method=\"post\" action=\"/works/{}/covers/find\">\n\
             <p class=\"hint\" id=\"find-cover-hint\">Looks up the official cover art by title{}. You review it before it is used.</p>\n\
             <div class=\"actions\">\n<button type=\"submit\" aria-describedby=\"find-cover-hint\">Find a cover online</button>\n</div>\n</form>\n",
            work.id,
            match work.category {
                Category::FilmTv => " on TMDB",
                _ => " and ISBN on Open Library",
            }
        );
    }
    out.push_str("</section>\n");
}

pub struct CoverReviewPage<'a> {
    pub work: &'a Work,
    pub cover: &'a Cover,
    /// The photo it was made from, if it still exists.
    pub photo_id: Option<i64>,
    pub can_generate_covers: bool,
}

pub fn cover_review(page: &CoverReviewPage<'_>) -> String {
    let work = page.work;
    let cover = page.cover;
    let title = work.display_title();
    let mut out = String::new();
    w!(out, "<h1>Review cover for “{}”</h1>\n", Esc(&title));
    let state = match cover.status {
        CoverStatus::Pending => "Waiting for your review.",
        CoverStatus::Accepted => "Accepted: this is the cover shown for the title.",
        CoverStatus::Rejected => "Not used.",
    };
    w!(out, "<p>{state}</p>\n<div class=\"compare\">\n");
    if let Some(photo) = page.photo_id {
        w!(
            out,
            "<figure>\n<img src=\"/photos/{photo}\" alt=\"Your original photo of the cover of {}\">\n<figcaption>Your photo</figcaption>\n</figure>\n",
            Esc(&title)
        );
    }
    w!(
        out,
        "<figure>\n<img src=\"/covers/{}\" alt=\"Proposed cover of {}\">\n<figcaption>Proposed cover</figcaption>\n</figure>\n</div>\n",
        cover.id,
        Esc(&title)
    );
    if let (CoverSource::Integration, Some(from)) = (cover.source, cover.generator.as_deref()) {
        w!(
            out,
            "<p>Found on {}. It may show a different edition or season from yours.</p>\n",
            Esc(from)
        );
    }
    out.push_str("<p>Check the title, names and artwork against your copy before accepting it.</p>\n<div class=\"actions\">\n");
    if cover.status != CoverStatus::Accepted {
        w!(
            out,
            "<form method=\"post\" action=\"/covers/{}/status\">\n<input type=\"hidden\" name=\"status\" value=\"accepted\">\n\
             <button type=\"submit\">Accept and use this cover</button>\n</form>\n",
            cover.id
        );
    }
    if cover.status != CoverStatus::Rejected {
        w!(
            out,
            "<form method=\"post\" action=\"/covers/{}/status\">\n<input type=\"hidden\" name=\"status\" value=\"rejected\">\n\
             <button type=\"submit\">Reject</button>\n</form>\n",
            cover.id
        );
    }
    if let (Some(photo), true) = (page.photo_id, page.can_generate_covers) {
        w!(
            out,
            "<form method=\"post\" action=\"/photos/{photo}/cover\">\n<button type=\"submit\">Try again</button>\n</form>\n"
        );
    }
    w!(
        out,
        "<form method=\"post\" action=\"/covers/{}/delete\">\n<button type=\"submit\">Delete this cover</button>\n</form>\n</div>\n\
         <p><a href=\"/works/{}#cover-heading\">Back to “{}”</a></p>\n",
        cover.id,
        work.id,
        Esc(&title)
    );
    layout(&format!("Review cover for {title}"), Nav::None, None, &out)
}

pub fn photo_alt_form(
    work: &Work,
    photo: &media_core::model::Photo,
    error: Option<&FieldError>,
) -> String {
    let mut out = String::new();
    let title = work.display_title();
    w!(out, "<h1>Describe a photo of “{}”</h1>\n", Esc(&title));
    let errors: Vec<FieldError> = error.cloned().into_iter().collect();
    error_summary(&mut out, &errors);
    w!(
        out,
        "<figure>\n<img src=\"/photos/{0}\" alt=\"\">\n</figure>\n\
         <form method=\"post\" action=\"/photos/{0}/alt\">\n",
        photo.id
    );
    super::html::field_start(
        &mut out,
        "alt_text",
        "Description",
        "Screen readers read this instead of showing the photo. Say what matters, e.g. “Back of the box, with a small tear at the top”. Leave empty to use a standard description.",
        &errors,
    );
    w!(
        out,
        "<textarea id=\"alt_text\" name=\"alt_text\" rows=\"3\" maxlength=\"500\"{}>{}</textarea>\n</div>\n\
         <div class=\"actions\">\n<button type=\"submit\">Save description</button>\n<a href=\"/works/{}\">Cancel</a>\n</div>\n</form>\n",
        super::html::described_by("alt_text", true, &errors),
        Esc(photo.alt_text.as_deref().unwrap_or("")),
        work.id
    );
    layout(
        &format!("Describe a photo of {title}"),
        Nav::None,
        None,
        &out,
    )
}

/// "Are you sure?" page for deleting something.
pub fn confirm_delete(heading: &str, explanation: &str, action: &str, back: &str) -> String {
    let mut out = String::new();
    w!(
        out,
        "<h1>{}</h1>\n<p>{}</p>\n<form method=\"post\" action=\"{}\">\n<div class=\"actions\">\n\
         <button type=\"submit\">Yes, delete it</button>\n<a href=\"{}\">No, go back</a>\n</div>\n</form>\n",
        Esc(heading),
        Esc(explanation),
        Esc(action),
        Esc(back)
    );
    layout(heading, Nav::None, None, &out)
}

/// Turns the browse page's query string into a [`WorkQuery`].
pub fn query_from(params: &[(String, String)]) -> WorkQuery {
    let get = |name: &str| {
        params
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.trim())
            .filter(|v| !v.is_empty())
    };
    WorkQuery {
        text: get("q").unwrap_or("").to_owned(),
        category: get("category").and_then(Category::from_key),
        format: get("format").and_then(Format::from_key),
        platform: get("platform").map(str::to_owned),
        storefront: get("storefront").map(str::to_owned),
        genre: get("genre").map(str::to_owned),
        ownership: get("ownership").and_then(Ownership::from_key),
        sort: get("sort").and_then(Sort::from_key),
    }
}

/// Link back to a category's list, used after deleting.
pub fn category_link(category: Category) -> String {
    format!("/?category={}", url(category.key()))
}
