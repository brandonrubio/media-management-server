//! The OpenAPI document and the plain HTML API reference, both built from
//! [`ROUTES`](super::ROUTES).

use std::fmt::Write as _;

use serde_json::{Map, Value, json};

use super::{API_VERSION, ROUTES, Route};
use crate::web::html::{Esc, Nav, layout, w};

fn path_params(path: &str) -> Vec<Value> {
    path.split('/')
        .filter(|s| s.starts_with('{'))
        .map(|s| {
            json!({
                "name": s.trim_matches(['{', '}']),
                "in": "path",
                "required": true,
                "schema": { "type": "integer", "minimum": 1 },
            })
        })
        .collect()
}

fn query_params(route: &Route) -> Vec<Value> {
    let q = |name: &str, description: &str| json!({ "name": name, "in": "query", "required": false, "description": description, "schema": { "type": "string" } });
    match (route.method, route.path) {
        ("GET", "/works") => vec![
            q("q", "Search text. Typos are tolerated."),
            q(
                "category",
                "film_tv, book, graphic_novel, video_game or other",
            ),
            q(
                "format",
                "A format key, e.g. dvd, blu_ray, uhd_blu_ray, ebook, cartridge",
            ),
            q("platform", "Video game platform, e.g. Nintendo Switch"),
            q("storefront", "Digital store key, e.g. steam, kindle"),
            q("genre", "A genre"),
            q("ownership", "physical or digital"),
            q("sort", "relevance, title, newest or year"),
            q("limit", "Page size, 1 to 500 (default 100)"),
            q("cursor", "next_cursor from the previous page"),
        ],
        ("GET", "/facets") => vec![q(
            "category",
            "Limit format, platform, storefront and genre counts to this category",
        )],
        ("GET", "/export.csv") => vec![q("category", "The category to export (required)")],
        ("POST", "/import") => vec![q("mode", "merge (default) or replace")],
        ("POST", "/copies/{id}/photos") => vec![
            q("name", "Original file name"),
            q("alt", "Description for screen readers"),
        ],
        ("POST", "/works/{id}/covers") => vec![
            q("source", "upload (default), generated or integration"),
            q("status", "accepted (default), pending or rejected"),
            q("generator", "What made a generated cover"),
            q(
                "source_photo_id",
                "The photo a generated cover was made from",
            ),
        ],
        ("POST", "/integrations/{id}/sync") => vec![q(
            "import",
            "yes: also add unmatched titles as digital copies",
        )],
        _ => Vec::new(),
    }
}

fn media_for(kind: &str) -> Value {
    match kind {
        "image" => json!({ "image/*": { "schema": { "type": "string", "format": "binary" } } }),
        "tar" => {
            json!({ "application/x-tar": { "schema": { "type": "string", "format": "binary" } } })
        }
        "csv" => json!({ "text/csv": { "schema": { "type": "string" } } }),
        "scan" => json!({ "multipart/form-data": { "schema": {
            "type": "object",
            "required": ["category"],
            "properties": {
                "category": { "type": "string", "description": "film_tv, book, graphic_novel, video_game or other" },
                "front": { "type": "string", "format": "binary" },
                "back": { "type": "string", "format": "binary" },
                "spine": { "type": "string", "format": "binary" },
            },
        } } }),
        "object" => json!({ "application/json": { "schema": { "type": "object" } } }),
        name => {
            json!({ "application/json": { "schema": { "$ref": format!("#/components/schemas/{name}") } } })
        }
    }
}

fn operation(route: &Route) -> Value {
    let mut params = path_params(route.path);
    params.extend(query_params(route));
    let mut responses = Map::new();
    let ok = match (route.method, route.returns) {
        (_, "") => "204",
        ("POST", "Work" | "Copy" | "Photo" | "Cover") => "201",
        _ => "200",
    };
    let mut success = json!({ "description": "Success" });
    if !route.returns.is_empty() {
        success["content"] = media_for(route.returns);
    }
    if matches!(route.returns, "Work" | "Copy") && route.method != "DELETE" {
        success["headers"] = json!({ "ETag": { "description": "The version, for If-Match", "schema": { "type": "string" } } });
    }
    responses.insert(ok.into(), success);
    let problem = |d: &str| json!({ "description": d, "content": { "application/problem+json": { "schema": { "$ref": "#/components/schemas/Problem" } } } });
    responses.insert("401".into(), problem("Missing or invalid token"));
    if route.path.contains('{') {
        responses.insert("404".into(), problem("Not found"));
    }
    if route.writes {
        responses.insert("403".into(), problem("The token is read-only"));
    }
    if matches!(route.body, "json" | "image" | "scan") {
        responses.insert(
            "422".into(),
            problem("Invalid data; `errors` lists each field"),
        );
    }
    if matches!(route.method, "PUT" | "PATCH") && matches!(route.returns, "Work" | "Copy") {
        params.push(json!({ "name": "If-Match", "in": "header", "required": false, "description": "ETag from a previous read; the change is refused with 412 if it is stale", "schema": { "type": "string" } }));
        responses.insert(
            "412".into(),
            problem("Changed since you read it; `current_version` is given"),
        );
    }
    let mut op = json!({
        "summary": route.summary,
        "tags": [route.tag],
        "operationId": operation_id(route),
        "parameters": params,
        "responses": responses,
    });
    if !route.body.is_empty() {
        let content = match route.body {
            "json" => match route.returns {
                "Work" if route.method == "POST" => media_for("NewWork"),
                "Work" => media_for("WorkFields"),
                "Copy" => media_for("CopyFields"),
                _ => media_for("object"),
            },
            other => media_for(other),
        };
        op["requestBody"] = json!({ "required": true, "content": content });
    }
    if !route.writes && route.method == "GET" {
        op["security"] = json!([{ "token": [] }, { "basic": [] }]);
    }
    op
}

fn operation_id(route: &Route) -> String {
    let mut id = route.method.to_ascii_lowercase();
    for part in route.path.split('/').filter(|s| !s.is_empty()) {
        let part = part.trim_matches(['{', '}']).replace(['.', '-'], "_");
        id.push('_');
        id.push_str(&part);
    }
    id
}

/// The API as an OpenAPI 3.1 document.
pub fn openapi() -> Value {
    let mut paths = Map::new();
    for route in ROUTES {
        let entry = paths
            .entry(route.path.to_owned())
            .or_insert_with(|| Value::Object(Map::new()));
        entry[route.method.to_ascii_lowercase()] = operation(route);
    }
    let any = json!({});
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Media Inventory API",
            "version": format!("{API_VERSION}.0"),
            "description": "Your inventory of films, TV, books, graphic novels and video games. \
                Field names and allowed values for each category come from GET /categories.",
            "license": { "name": "See the project repository" },
        },
        "servers": [{ "url": "/api/v1" }],
        "security": [{ "token": [] }, { "basic": [] }],
        "paths": paths,
        "components": {
            "securitySchemes": {
                "token": { "type": "http", "scheme": "bearer", "description": "An API token from Settings, or `media-server token create`" },
                "basic": { "type": "http", "scheme": "basic", "description": "The server's username and password, if set" },
            },
            "schemas": {
                "Problem": {
                    "type": "object",
                    "description": "RFC 9457 problem details",
                    "properties": {
                        "type": { "type": "string" },
                        "title": { "type": "string" },
                        "status": { "type": "integer" },
                        "detail": { "type": "string" },
                        "errors": { "type": "array", "items": { "$ref": "#/components/schemas/FieldError" } },
                        "current_version": { "type": "integer" },
                    },
                    "required": ["title", "status"],
                },
                "FieldError": {
                    "type": "object",
                    "properties": { "field": { "type": "string" }, "message": { "type": "string" } },
                    "required": ["field", "message"],
                },
                "Meta": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string" },
                        "version": { "type": "string" },
                        "api_version": { "type": "integer" },
                        "store": { "type": "string" },
                        "capabilities": { "type": "object", "additionalProperties": { "type": "boolean" } },
                    },
                    "required": ["name", "version", "api_version"],
                },
                "Categories": { "type": "object", "description": "Per-category formats, storefronts and field schemas", "properties": { "items": { "type": "array", "items": { "type": "object" } } } },
                "WorkFields": {
                    "type": "object",
                    "description": "Field values keyed by field key. title is required; other keys depend on the category (see GET /categories).",
                    "properties": {
                        "title": { "type": "string" },
                        "year": { "type": ["integer", "null"] },
                        "creators": { "type": "array", "items": { "type": "string" } },
                        "genres": { "type": "array", "items": { "type": "string" } },
                        "notes": { "type": ["string", "null"] },
                        "external_ids": { "type": "object", "additionalProperties": { "type": "string" } },
                    },
                    "additionalProperties": any,
                },
                "NewWork": {
                    "allOf": [
                        { "$ref": "#/components/schemas/WorkFields" },
                        {
                            "type": "object",
                            "properties": {
                                "category": { "type": "string", "enum": ["film_tv", "book", "graphic_novel", "video_game", "other"] },
                                "copies": { "type": "array", "items": { "$ref": "#/components/schemas/CopyFields" } },
                            },
                            "required": ["category", "title"],
                        },
                    ],
                },
                "CopyFields": {
                    "type": "object",
                    "description": "Field values keyed by field key. format is required; other keys depend on the category.",
                    "properties": {
                        "format": { "type": "string" },
                        "platform": { "type": ["string", "null"] },
                        "storefront": { "type": ["string", "null"] },
                        "edition": { "type": ["string", "null"] },
                        "identifier": { "type": ["string", "null"] },
                        "condition": { "type": ["string", "null"] },
                        "location": { "type": ["string", "null"] },
                        "notes": { "type": ["string", "null"] },
                    },
                    "required": ["format"],
                    "additionalProperties": any,
                },
                "Photo": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "integer" },
                        "copy_id": { "type": "integer" },
                        "content_type": { "type": "string" },
                        "original_name": { "type": ["string", "null"] },
                        "alt_text": { "type": ["string", "null"] },
                        "byte_size": { "type": "integer" },
                        "created_at": { "type": "string", "format": "date-time" },
                    },
                },
                "Cover": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "integer" },
                        "work_id": { "type": "integer" },
                        "content_type": { "type": "string" },
                        "source": { "type": "string", "enum": ["upload", "generated", "integration"] },
                        "source_photo_id": { "type": ["integer", "null"] },
                        "status": { "type": "string", "enum": ["pending", "accepted", "rejected"] },
                        "created_at": { "type": "string", "format": "date-time" },
                    },
                },
                "Copy": {
                    "allOf": [
                        { "$ref": "#/components/schemas/CopyFields" },
                        {
                            "type": "object",
                            "properties": {
                                "id": { "type": "integer" },
                                "work_id": { "type": "integer" },
                                "details": { "type": "object" },
                                "photos": { "type": "array", "items": { "$ref": "#/components/schemas/Photo" } },
                                "version": { "type": "integer" },
                                "created_at": { "type": "string", "format": "date-time" },
                                "updated_at": { "type": "string", "format": "date-time" },
                            },
                        },
                    ],
                },
                "Work": {
                    "allOf": [
                        { "$ref": "#/components/schemas/WorkFields" },
                        {
                            "type": "object",
                            "properties": {
                                "id": { "type": "integer" },
                                "category": { "type": "string" },
                                "details": { "type": "object" },
                                "copies": { "type": "array", "items": { "$ref": "#/components/schemas/Copy" } },
                                "covers": { "type": "array", "items": { "$ref": "#/components/schemas/Cover" } },
                                "version": { "type": "integer" },
                                "created_at": { "type": "string", "format": "date-time" },
                                "updated_at": { "type": "string", "format": "date-time" },
                            },
                        },
                    ],
                },
                "WorkPage": {
                    "type": "object",
                    "properties": {
                        "items": { "type": "array", "items": { "$ref": "#/components/schemas/Work" } },
                        "total": { "type": "integer" },
                        "next_cursor": { "type": ["string", "null"] },
                    },
                },
                "Facets": { "type": "object" },
                "ImportReport": {
                    "type": "object",
                    "properties": {
                        "works": { "type": "integer" },
                        "copies": { "type": "integer" },
                        "photos": { "type": "integer" },
                        "covers": { "type": "integer" },
                        "missing_files": { "type": "integer" },
                    },
                },
                "Integrations": { "type": "object", "properties": { "items": { "type": "array", "items": { "type": "object" } } } },
                "SyncReport": { "type": "object" },
                "Suggestion": {
                    "type": "object",
                    "description": "Proposed values; nothing is saved",
                    "properties": {
                        "work": { "type": "object", "description": "Work fields, by key" },
                        "copy": { "type": "object", "description": "Copy fields, by key" },
                        "sources": { "type": "object", "additionalProperties": { "enum": ["photos", "open_library"] }, "description": "Where each value came from, by form field name (copy fields have a copy_ prefix)" },
                        "notes": { "type": "array", "items": { "type": "string" } },
                    },
                },
            },
        },
    })
}

/// `/api`: a plain HTML reference with copyable examples.
pub fn docs_page() -> String {
    let mut out = String::new();
    out.push_str(
        "<h1>API for your data</h1>\n\
<p>Everything in your inventory is available through a JSON API at <code>/api/v1</code>, \
so you can back it up, move it, or use it from your own scripts and apps. \
The machine-readable description is at <a href=\"/api/v1/openapi.json\">/api/v1/openapi.json</a> (OpenAPI 3.1).</p>\n\
<h2 id=\"start-heading\">Getting started</h2>\n\
<ol>\n\
<li>Create a token in <a href=\"/settings#tokens-heading\">Settings, API tokens</a>. Choose <em>Read only</em> unless you need to make changes.</li>\n\
<li>Send it in the <code>Authorization</code> header with every request.</li>\n\
</ol>\n\
<pre><code>curl -H \"Authorization: Bearer $MEDIA_TOKEN\" https://your-server/api/v1/works?q=blade+runner</code></pre>\n\
<p>Command-line and AI assistant users can also use the <code>media</code> command and the <code>media-mcp</code> server, which wrap this API.</p>\n\
<h2 id=\"rules-heading\">How it works</h2>\n\
<ul>\n\
<li>A <strong>work</strong> is a title (a film, TV show, book, graphic novel or game). A <strong>copy</strong> is one edition you own in one format, for example the DVD and the 4K Blu-ray of the same film.</li>\n\
<li>Which fields exist, and their allowed values, depend on the category. <a href=\"/api/v1/categories\">GET /categories</a> lists them, so apps can build forms from it.</li>\n\
<li>Lists come in pages. Pass <code>next_cursor</code> back as <code>cursor</code> until it is <code>null</code>.</li>\n\
<li>Reads return an <code>ETag</code>. Send it back as <code>If-Match</code> when you change something. If someone else changed it first you get <code>412</code> and nothing is overwritten.</li>\n\
<li>Errors use <code>application/problem+json</code> (RFC 9457). Invalid data returns <code>422</code> with an <code>errors</code> list naming each field.</li>\n\
<li>Times are UTC, in ISO 8601. Names and values are stable and match the export archive.</li>\n\
<li>Read-only tokens get <code>403</code> for changes. Browsers on other sites can only call the API from origins listed in <code>MEDIA_CORS_ORIGINS</code>.</li>\n\
</ul>\n\
<h2 id=\"example-heading\">Example: add a film on DVD and 4K Blu-ray</h2>\n\
<pre><code>curl -X POST -H \"Authorization: Bearer $MEDIA_TOKEN\" -H \"Content-Type: application/json\" \\\n\
  -d '{\"category\": \"film_tv\", \"title\": \"Blade Runner\", \"year\": 1982,\n\
       \"copies\": [{\"format\": \"dvd\"}, {\"format\": \"uhd_blu_ray\", \"discs\": 2}]}' \\\n\
  https://your-server/api/v1/works</code></pre>\n\
<h2 id=\"endpoints-heading\">Endpoints</h2>\n",
    );
    let mut tags: Vec<&str> = Vec::new();
    for route in ROUTES {
        if !tags.contains(&route.tag) {
            tags.push(route.tag);
        }
    }
    for tag in tags {
        let id = tag.to_ascii_lowercase();
        w!(out, "<h3 id=\"{id}-heading\">{}</h3>\n", Esc(tag));
        w!(
            out,
            "<div class=\"table-scroll\" role=\"region\" aria-labelledby=\"{id}-heading\" tabindex=\"0\">\n\
             <table>\n<thead><tr><th scope=\"col\">Method</th><th scope=\"col\">Path</th><th scope=\"col\">What it does</th><th scope=\"col\">Token</th></tr></thead>\n<tbody>\n"
        );
        for route in ROUTES.iter().filter(|r| r.tag == tag) {
            w!(
                out,
                "<tr><td><code>{}</code></td><td><code>/api/v1{}</code></td><td>{}</td><td>{}</td></tr>\n",
                route.method,
                Esc(route.path),
                Esc(route.summary),
                if route.writes {
                    "Read and write"
                } else {
                    "Read only"
                }
            );
        }
        out.push_str("</tbody>\n</table>\n</div>\n");
    }
    layout("API for your data", Nav::None, None, &out)
}
