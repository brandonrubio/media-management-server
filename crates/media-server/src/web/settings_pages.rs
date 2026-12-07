//! Settings, data ownership (export, import, API tokens), integrations,
//! and the accessibility statement.

use std::fmt::Write as _;

use media_core::archive::ImportReport;
use media_core::model::Category;
use media_core::store::{ApiToken, IntegrationConfig, Scope};

use super::html::{
    Esc, Nav, Notice, error_summary, input, layout, plural, radios, select, timestamp, w,
};

pub struct SettingsPage<'a> {
    pub store: &'a str,
    pub settings_store: &'a str,
    pub tokens: &'a [ApiToken],
    pub integrations: &'a [IntegrationConfig],
    pub cover_generator: Option<&'a str>,
    pub auth_enabled: bool,
    pub notice: Option<Notice>,
    pub errors: &'a [media_core::model::FieldError],
    pub can_integrate: bool,
}

pub fn settings(page: &SettingsPage<'_>) -> String {
    let mut out = String::from("<h1>Settings and data</h1>\n");
    error_summary(&mut out, page.errors);

    out.push_str("<h2>Where your data is kept</h2>\n");
    w!(
        out,
        "<p>Your inventory is stored in: <strong>{}</strong>.</p>\n\
         <p>It is your data. You can export all of it at any time in an open format, move it to another server, \
         or point this app at a server you run yourself. API tokens and integration settings are kept in: {}.</p>\n",
        Esc(page.store),
        Esc(page.settings_store)
    );
    if !page.auth_enabled {
        out.push_str(
            "<p><strong>Note:</strong> this server has no password set, so anyone who can reach it can use it. \
             That is fine on your own computer or a home network you trust.</p>\n",
        );
    }

    out.push_str("<h2 id=\"export-heading\">Export your data</h2>\n<ul>\n");
    out.push_str(
        "<li><a href=\"/export\" download>Download everything</a> (a .tar archive with all titles, copies, \
         photos and covers; open it with any archive tool, or import it into another Media Inventory)</li>\n",
    );
    for c in Category::ALL {
        w!(
            out,
            "<li><a href=\"/export.csv?category={}\" download>{} as a spreadsheet (CSV)</a></li>\n",
            c.key(),
            c.plural()
        );
    }
    out.push_str("</ul>\n");

    out.push_str(
        "<h2 id=\"import-heading\">Import</h2>\n\
         <form method=\"post\" action=\"/import\" enctype=\"multipart/form-data\">\n\
         <div class=\"field\">\n<label for=\"archive\">Archive file</label>\n\
         <p class=\"hint\" id=\"archive-hint\">A .tar file exported from Media Inventory.</p>\n\
         <input type=\"file\" id=\"archive\" name=\"archive\" accept=\".tar,application/x-tar\" aria-describedby=\"archive-hint\">\n</div>\n",
    );
    radios(
        &mut out,
        "mode",
        "How to import",
        "merge",
        "",
        &[
            ("merge", "Add to what is here already"),
            (
                "replace",
                "Replace everything here (deletes the current inventory first)",
            ),
        ],
        &[],
        false,
    );
    out.push_str(
        "<div class=\"actions\">\n<button type=\"submit\">Import</button>\n</div>\n</form>\n",
    );

    // API tokens.
    out.push_str(
        "<h2 id=\"tokens-heading\">API tokens</h2>\n\
         <p>Apps such as the Android app, the command line tool, the MCP server for AI assistants, \
         or your own scripts use a token to reach your data through the <a href=\"/api\">API</a>.</p>\n",
    );
    if page.tokens.is_empty() {
        out.push_str("<p>No tokens yet.</p>\n");
    } else {
        out.push_str(
            "<div class=\"table-scroll\" role=\"region\" aria-labelledby=\"tokens-heading\" tabindex=\"0\">\n\
             <table class=\"stack\" role=\"table\">\n<thead role=\"rowgroup\">\n<tr role=\"row\">\
             <th scope=\"col\" role=\"columnheader\">Name</th><th scope=\"col\" role=\"columnheader\">Access</th>\
             <th scope=\"col\" role=\"columnheader\">Created</th><th scope=\"col\" role=\"columnheader\">Last used</th>\
             <th scope=\"col\" role=\"columnheader\">Action</th></tr>\n</thead>\n<tbody role=\"rowgroup\">\n",
        );
        for t in page.tokens {
            w!(
                out,
                "<tr role=\"row\">\n<th scope=\"row\" role=\"rowheader\">{}</th>\n\
                 <td role=\"cell\" data-label=\"Access\">{}</td>\n<td role=\"cell\" data-label=\"Created\">",
                Esc(&t.name),
                t.scope.label()
            );
            timestamp(&mut out, &t.created_at);
            out.push_str("</td>\n<td role=\"cell\" data-label=\"Last used\">");
            match &t.last_used_at {
                Some(at) => timestamp(&mut out, at),
                None => out.push_str("Never"),
            }
            w!(
                out,
                "</td>\n<td role=\"cell\"><form method=\"post\" action=\"/settings/tokens/{}/revoke\">\
                 <button type=\"submit\">Revoke<span class=\"visually-hidden\"> {}</span></button></form></td>\n</tr>\n",
                t.id,
                Esc(&t.name)
            );
        }
        out.push_str("</tbody>\n</table>\n</div>\n");
    }
    out.push_str("<form method=\"post\" action=\"/settings/tokens\" novalidate>\n<fieldset>\n<legend>New token</legend>\n");
    input(
        &mut out,
        "token_name",
        "Name",
        "",
        "So you can tell tokens apart, e.g. “Phone” or “Backup script”.",
        page.errors,
        "type=\"text\" maxlength=\"100\" required",
    );
    radios(
        &mut out,
        "scope",
        "Access",
        "read",
        "",
        &[
            (Scope::Read.key(), Scope::Read.label()),
            (Scope::ReadWrite.key(), Scope::ReadWrite.label()),
        ],
        page.errors,
        false,
    );
    out.push_str("<div class=\"actions\">\n<button type=\"submit\">Create token</button>\n</div>\n</fieldset>\n</form>\n");

    // Integrations.
    out.push_str("<h2 id=\"integrations-heading\">Integrations</h2>\n");
    if !page.can_integrate {
        out.push_str("<p>This build of the server does not include integrations.</p>\n");
    } else {
        out.push_str(
            "<p>Link titles to Jellyfin or Emby, to e-book and comic servers (Calibre, Kavita, Komga and \
             others that offer OPDS), or import your Steam games.</p>\n",
        );
        if !page.integrations.is_empty() {
            out.push_str("<ul class=\"integrations\">\n");
            for i in page.integrations {
                let kind = media_core::integrations::kind_info(&i.kind)
                    .map_or(i.kind.as_str(), |k| k.label);
                w!(out, "<li>\n<h3>{} ({})</h3>\n<p>", Esc(&i.name), Esc(kind));
                match (&i.last_sync_at, &i.last_sync_status) {
                    (Some(at), Some(status)) => {
                        out.push_str("Last synced ");
                        timestamp(&mut out, at);
                        w!(out, ": {}", Esc(status));
                    }
                    _ => out.push_str("Not synced yet."),
                }
                out.push_str("</p>\n<div class=\"actions\">\n");
                w!(
                    out,
                    "<form method=\"post\" action=\"/settings/integrations/{0}/sync\">\
                     <button type=\"submit\">Sync<span class=\"visually-hidden\"> {1}</span> now</button></form>\n",
                    i.id,
                    Esc(&i.name)
                );
                if media_core::integrations::kind_info(&i.kind).is_some_and(|k| k.can_import) {
                    w!(
                        out,
                        "<form method=\"post\" action=\"/settings/integrations/{0}/sync\">\
                         <input type=\"hidden\" name=\"import\" value=\"yes\">\
                         <button type=\"submit\">Sync and import new titles<span class=\"visually-hidden\"> from {1}</span></button></form>\n",
                        i.id,
                        Esc(&i.name)
                    );
                }
                w!(
                    out,
                    "<form method=\"post\" action=\"/settings/integrations/{0}/delete\">\
                     <button type=\"submit\">Remove<span class=\"visually-hidden\"> {1}</span></button></form>\n</div>\n</li>\n",
                    i.id,
                    Esc(&i.name)
                );
            }
            out.push_str("</ul>\n");
        }
        out.push_str("<form method=\"post\" action=\"/settings/integrations\" novalidate>\n<fieldset>\n<legend>Add an integration</legend>\n");
        let kinds: Vec<(&str, &str)> = media_core::integrations::KINDS
            .iter()
            .map(|k| (k.key, k.label))
            .collect();
        select(
            &mut out,
            "kind",
            "Service",
            "",
            "",
            Some("Choose a service"),
            &kinds,
            page.errors,
        );
        input(
            &mut out,
            "name",
            "Name",
            "",
            "e.g. “Living room Jellyfin”.",
            page.errors,
            "type=\"text\" maxlength=\"100\"",
        );
        let url_hints: Vec<String> = media_core::integrations::KINDS
            .iter()
            .map(|k| format!("{}: {}", k.label, k.url_hint))
            .collect();
        input(
            &mut out,
            "base_url",
            "Address",
            "",
            &url_hints.join(" "),
            page.errors,
            "type=\"url\" maxlength=\"500\" autocomplete=\"off\"",
        );
        let cred_hints: Vec<String> = media_core::integrations::KINDS
            .iter()
            .map(|k| format!("{}: {}", k.label, k.credential_hint))
            .collect();
        input(
            &mut out,
            "credential",
            "API key or login",
            "",
            &cred_hints.join(" "),
            page.errors,
            "type=\"password\" maxlength=\"500\" autocomplete=\"off\"",
        );
        input(
            &mut out,
            "steam_id",
            "SteamID64 (Steam only)",
            "",
            "A 17-digit number, shown on your Steam account details page.",
            page.errors,
            "type=\"text\" inputmode=\"numeric\" maxlength=\"20\" autocomplete=\"off\"",
        );
        select(
            &mut out,
            "opds_category",
            "What the OPDS library holds (OPDS only)",
            "book",
            "",
            None,
            &[
                ("book", "Books"),
                ("graphic_novel", "Graphic novels and comics"),
            ],
            page.errors,
        );
        out.push_str("<div class=\"actions\">\n<button type=\"submit\">Test and save</button>\n</div>\n</fieldset>\n</form>\n");
    }

    out.push_str("<h2>Cover images</h2>\n");
    match page.cover_generator {
        Some(name) => w!(
            out,
            "<p>Covers can be made from your photos with: {}. Use “Make a cover” under a photo on a title's page.</p>\n",
            Esc(name)
        ),
        None => out.push_str(
            "<p>Making covers from photos is not set up on this server. You can still upload finished cover images on each title's page. \
             See the documentation for connecting a cover generator.</p>\n",
        ),
    }

    let title = if page.errors.is_empty() {
        "Settings and data"
    } else {
        "Error: Settings and data"
    };
    layout(title, Nav::Settings, page.notice.as_ref(), &out)
}

pub fn token_created(token: &ApiToken, secret: &str) -> String {
    let mut out = String::new();
    w!(
        out,
        "<h1>Token created: {}</h1>\n\
         <div class=\"notice\" role=\"status\"><p>Copy this token now. It is shown only once.</p></div>\n\
         <div class=\"field\">\n<label for=\"token\">Token ({})</label>\n\
         <input id=\"token\" type=\"text\" readonly value=\"{}\" spellcheck=\"false\" autocomplete=\"off\">\n</div>\n\
         <p>Use it in an <code>Authorization: Bearer</code> header, or paste it into the app that asked for it.</p>\n\
         <p><a href=\"/settings#tokens-heading\">Back to settings</a></p>\n",
        Esc(&token.name),
        token.scope.label(),
        Esc(secret)
    );
    layout("Token created", Nav::Settings, None, &out)
}

pub fn import_result(report: &ImportReport) -> String {
    let mut out = String::new();
    w!(
        out,
        "<h1>Import finished</h1>\n<div class=\"notice\" role=\"status\"><p>Imported {}, {}, {} and {}.</p></div>\n",
        plural(report.works, "title", "titles"),
        plural(report.copies, "copy", "copies"),
        plural(report.photos, "photo", "photos"),
        plural(report.covers, "cover", "covers")
    );
    if report.missing_files > 0 {
        w!(
            out,
            "<p>{} listed in the archive could not be found or read, and were skipped.</p>\n",
            plural(report.missing_files, "image", "images")
        );
    }
    out.push_str("<p><a href=\"/\">Go to the inventory</a></p>\n");
    layout("Import finished", Nav::Settings, None, &out)
}

#[cfg(feature = "net")]
pub fn sync_result(name: &str, report: &media_core::integrations::SyncReport) -> String {
    let mut out = String::new();
    w!(
        out,
        "<h1>Synced with {}</h1>\n<div class=\"notice\" role=\"status\"><p>{}.</p></div>\n",
        Esc(name),
        Esc(&report.summary())
    );
    if !report.not_in_inventory.is_empty() {
        w!(
            out,
            "<h2>In {} but not in your inventory ({})</h2>\n<ul>\n",
            Esc(name),
            report.not_in_inventory.len()
        );
        for t in &report.not_in_inventory {
            let year = t.year.map(|y| format!(" ({y})")).unwrap_or_default();
            match &t.url {
                Some(u) => w!(
                    out,
                    "<li><a href=\"{}\" rel=\"noreferrer\">{}{}</a></li>\n",
                    Esc(u),
                    Esc(&t.title),
                    year
                ),
                None => w!(out, "<li>{}{}</li>\n", Esc(&t.title), year),
            }
        }
        out.push_str("</ul>\n");
    }
    if !report.not_in_service.is_empty() {
        w!(
            out,
            "<h2>Yours but not in {} ({})</h2>\n<p>For a media server, these are discs you have not added to it yet.</p>\n<ul>\n",
            Esc(name),
            report.not_in_service.len()
        );
        for (id, title) in &report.not_in_service {
            w!(out, "<li><a href=\"/works/{id}\">{}</a></li>\n", Esc(title));
        }
        out.push_str("</ul>\n");
    }
    out.push_str("<p><a href=\"/settings#integrations-heading\">Back to settings</a></p>\n");
    layout(&format!("Synced with {name}"), Nav::Settings, None, &out)
}

pub fn accessibility() -> String {
    let body = "<h1>Accessibility</h1>\n\
<p>Media Inventory is built to be usable by everyone, including people who use screen readers, \
screen magnifiers, voice control, switch devices or only a keyboard, and people who are deaf or hard of hearing.</p>\n\
<h2>What we aim for</h2>\n\
<p>We aim to meet the Web Content Accessibility Guidelines (WCAG) 2.2 at level AA, and level AAA where we can.</p>\n\
<ul>\n\
<li>Every page works without JavaScript and without a mouse.</li>\n\
<li>The app uses your browser's and system's own colours, fonts, text size, dark mode and high-contrast settings.</li>\n\
<li>Pages zoom to 400% and reflow to a narrow column without sideways scrolling, apart from wide tables, which scroll in their own region.</li>\n\
<li>Every form control has a visible label. Hints and errors are read out with the control, and an error summary links to each problem.</li>\n\
<li>Buttons and links are at least 44 by 44 pixels.</li>\n\
<li>Nothing moves, flashes, plays sound or times out.</li>\n\
<li>You can describe each photo for screen reader users. Photos without a description get a standard one.</li>\n\
<li>For films and TV you can record whether a disc has subtitles for the deaf and hard of hearing (SDH), captions or audio description, and filter by them.</li>\n\
<li>All your data is also available as a spreadsheet (CSV), through a documented <a href=\"/api\">API</a>, from a command line tool with plain text output, and through an MCP server for AI assistants.</li>\n\
</ul>\n\
<h2>How we test</h2>\n\
<p>Automated tests go through the app with JavaScript turned off and check every page with axe-core, and we test by hand with NVDA, JAWS, VoiceOver, TalkBack, \
Windows high contrast mode, and 200% and 400% zoom.</p>\n\
<h2>Known problems</h2>\n\
<ul>\n<li>Photos in HEIC format (from some iPhones) are shown only in Safari. Their descriptions are available everywhere.</li>\n</ul>\n\
<h2>Feedback</h2>\n\
<p>If something is hard to use, please open an issue in the project's repository, or tell whoever runs this server. \
Say which page, what you were trying to do, and what browser and assistive technology you use.</p>\n";
    layout("Accessibility", Nav::None, None, body)
}

/// The integration add form's category list, re-exported for handlers.
pub fn opds_category(value: &str) -> &'static str {
    if value == "graphic_novel" {
        "graphic_novel"
    } else {
        "book"
    }
}
