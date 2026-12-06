//! The Model Context Protocol server: tools and resources over JSON-RPC.
//!
//! Tools return a short text summary plus `structuredContent` (the same JSON
//! the REST API returns). Problems the agent can fix, such as invalid
//! fields, come back as tool results with `isError: true` and one message
//! per field; protocol problems are JSON-RPC errors.

use std::path::Path;

use media_cli::source::Source;
use media_cli::{SourceOptions, ops, text};
use media_core::model::{Category, CoverStatus, Draft, Format};
use media_core::query::{Ownership, Sort, WorkQuery};
use media_core::store::StoreError;
use serde_json::{Map, Value, json};

/// Protocol revisions this server speaks, newest first.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "Media Inventory tracks the films, TV, books, graphic novels and video games a person owns. \
A work is a title; a copy is one edition they own in one format (for example the DVD and the 4K Blu-ray of a film, \
or a game on Switch and on Steam). Call get_categories to learn each category's fields and allowed values before \
creating or changing anything. Search with search_media; it tolerates typos. Ask the user before deleting.";

/// One tool's definition.
struct Tool {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    input: Value,
    read_only: bool,
    destructive: bool,
    idempotent: bool,
}

fn id_schema(description: &str) -> Value {
    json!({ "type": "integer", "minimum": 1, "description": description })
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false })
}

fn fields_schema(description: &str) -> Value {
    json!({ "type": "object", "description": description, "additionalProperties": true })
}

fn tools() -> Vec<Tool> {
    let categories = json!(["film_tv", "book", "graphic_novel", "video_game", "other"]);
    vec![
        Tool {
            name: "search_media",
            title: "Search the inventory",
            description: "Search or list titles. All arguments are optional; with no query it lists titles alphabetically. Typos in the query are tolerated.",
            input: object(
                json!({
                    "query": { "type": "string", "description": "Words to search for in titles, creators, series and genres" },
                    "category": { "type": "string", "enum": categories },
                    "format": { "type": "string", "description": "A format key, e.g. dvd, blu_ray, uhd_blu_ray, hardcover, ebook, cartridge, digital_game" },
                    "platform": { "type": "string", "description": "Video game platform, e.g. Nintendo Switch" },
                    "storefront": { "type": "string", "description": "Digital store key, e.g. steam, kindle" },
                    "genre": { "type": "string" },
                    "ownership": { "type": "string", "enum": ["physical", "digital"] },
                    "captions": { "type": "boolean", "description": "Only titles with a copy that has SDH subtitles or captions" },
                    "audio_description": { "type": "boolean", "description": "Only titles with an audio-described copy" },
                    "sort": { "type": "string", "enum": ["relevance", "title", "newest", "year"] },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 25 }
                }),
                &[],
            ),
            read_only: true,
            destructive: false,
            idempotent: true,
        },
        Tool {
            name: "get_work",
            title: "Get a title",
            description: "Everything about one title: its fields, copies, photos and covers.",
            input: object(json!({ "id": id_schema("The work ID") }), &["id"]),
            read_only: true,
            destructive: false,
            idempotent: true,
        },
        Tool {
            name: "get_facets",
            title: "Count the inventory",
            description: "How many titles there are by category, format, platform, store and genre.",
            input: object(
                json!({ "category": { "type": "string", "enum": categories } }),
                &[],
            ),
            read_only: true,
            destructive: false,
            idempotent: true,
        },
        Tool {
            name: "get_categories",
            title: "Get the field schema",
            description: "The categories, their formats and stores, and every work and copy field with its type and allowed values. Read this before creating or editing.",
            input: object(json!({}), &[]),
            read_only: true,
            destructive: false,
            idempotent: true,
        },
        Tool {
            name: "create_work",
            title: "Add a title",
            description: "Add a title with optional copies. Fields are keyed by field key from get_categories; title is required, and each copy needs a format.",
            input: object(
                json!({
                    "category": { "type": "string", "enum": categories },
                    "fields": fields_schema("Work fields, e.g. {\"title\": \"Dune\", \"year\": 1965, \"creators\": [\"Frank Herbert\"]}"),
                    "copies": { "type": "array", "items": fields_schema("Copy fields, e.g. {\"format\": \"paperback\"}") }
                }),
                &["category", "fields"],
            ),
            read_only: false,
            destructive: false,
            idempotent: false,
        },
        Tool {
            name: "update_work",
            title: "Change a title",
            description: "Change some fields of a title; fields not given are kept. Pass version from get_work to avoid overwriting someone else's change.",
            input: object(
                json!({ "id": id_schema("The work ID"), "fields": fields_schema("Fields to change"), "version": { "type": "integer" } }),
                &["id", "fields"],
            ),
            read_only: false,
            destructive: false,
            idempotent: true,
        },
        Tool {
            name: "add_copy",
            title: "Add a copy",
            description: "Add another copy or format of an existing title, e.g. the Blu-ray of a film already owned on DVD.",
            input: object(
                json!({ "work_id": id_schema("The work ID"), "fields": fields_schema("Copy fields; format is required") }),
                &["work_id", "fields"],
            ),
            read_only: false,
            destructive: false,
            idempotent: false,
        },
        Tool {
            name: "update_copy",
            title: "Change a copy",
            description: "Change some fields of a copy; fields not given are kept.",
            input: object(
                json!({ "id": id_schema("The copy ID"), "fields": fields_schema("Fields to change"), "version": { "type": "integer" } }),
                &["id", "fields"],
            ),
            read_only: false,
            destructive: false,
            idempotent: true,
        },
        Tool {
            name: "add_photo",
            title: "Add a photo",
            description: "Attach an image file from this computer to a copy. Give a short description for people who cannot see it.",
            input: object(
                json!({
                    "copy_id": id_schema("The copy ID"),
                    "path": { "type": "string", "description": "Path to a JPEG, PNG, GIF, WebP, AVIF or HEIC file" },
                    "alt_text": { "type": "string", "maxLength": 500 }
                }),
                &["copy_id", "path"],
            ),
            read_only: false,
            destructive: false,
            idempotent: false,
        },
        Tool {
            name: "generate_cover",
            title: "Make a cover from a photo",
            description: "Make a clean cover image from a photo of the cover. The result waits for review; it is shown only after set_cover_status accepts it. Needs a cover generator to be configured.",
            input: object(
                json!({ "photo_id": id_schema("The photo ID") }),
                &["photo_id"],
            ),
            read_only: false,
            destructive: false,
            idempotent: false,
        },
        Tool {
            name: "set_cover_status",
            title: "Accept or reject a cover",
            description: "Accept a cover so it is shown for its title, or reject it.",
            input: object(
                json!({ "cover_id": id_schema("The cover ID"), "status": { "type": "string", "enum": ["accepted", "rejected", "pending"] } }),
                &["cover_id", "status"],
            ),
            read_only: false,
            destructive: false,
            idempotent: true,
        },
        Tool {
            name: "sync_integration",
            title: "Sync a connected service",
            description: "Link titles with a connected service (Jellyfin, Emby, an OPDS library or Steam). With import, titles only in the service are added as digital copies.",
            input: object(
                json!({ "id": id_schema("The integration ID"), "import": { "type": "boolean", "default": false } }),
                &["id"],
            ),
            read_only: false,
            destructive: false,
            idempotent: false,
        },
        Tool {
            name: "export_archive",
            title: "Export everything",
            description: "Write the whole inventory, with photos and covers, to a portable archive file (tar) on this computer.",
            input: object(
                json!({ "path": { "type": "string", "description": "Where to write the .tar file" } }),
                &["path"],
            ),
            read_only: false,
            destructive: false,
            idempotent: true,
        },
        Tool {
            name: "delete_work",
            title: "Delete a title",
            description: "Permanently delete a title with all its copies, photos and covers. Confirm with the user first.",
            input: object(json!({ "id": id_schema("The work ID") }), &["id"]),
            read_only: false,
            destructive: true,
            idempotent: true,
        },
        Tool {
            name: "delete_copy",
            title: "Delete a copy",
            description: "Permanently delete one copy and its photos. The title and other copies stay. Confirm with the user first.",
            input: object(json!({ "id": id_schema("The copy ID") }), &["id"]),
            read_only: false,
            destructive: true,
            idempotent: true,
        },
    ]
}

/// Why a tool call failed.
enum CallError {
    /// Bad arguments: a JSON-RPC error.
    Params(String),
    /// Something the agent can act on: an `isError` result.
    Tool(String),
}

impl From<StoreError> for CallError {
    fn from(err: StoreError) -> Self {
        Self::Tool(text::error(&err))
    }
}

type CallResult = Result<(String, Value), CallError>;

pub struct Server {
    options: SourceOptions,
    read_only: bool,
    source: Option<Source>,
}

impl Server {
    pub fn new(options: SourceOptions, read_only: bool) -> Self {
        Self {
            options,
            read_only,
            source: None,
        }
    }

    /// For tests: a server over an already open source.
    pub fn with_source(source: Source, read_only: bool) -> Self {
        Self {
            options: SourceOptions::default(),
            read_only,
            source: Some(source),
        }
    }

    /// Handles one message; returns the reply, if any.
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let reply = match serde_json::from_str::<Value>(line) {
            Ok(Value::Array(batch)) => {
                let replies: Vec<Value> = batch.iter().filter_map(|m| self.handle(m)).collect();
                (!replies.is_empty()).then_some(Value::Array(replies))
            }
            Ok(message) => self.handle(&message),
            Err(e) => Some(error_reply(
                Value::Null,
                -32700,
                &format!("parse error: {e}"),
            )),
        };
        reply.map(|r| r.to_string())
    }

    pub fn handle(&mut self, message: &Value) -> Option<Value> {
        let id = message.get("id").cloned();
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            // A response from the client, or junk: nothing to answer.
            return id
                .filter(|_| message.get("result").is_none() && message.get("error").is_none())
                .map(|id| error_reply(id, -32600, "invalid request"));
        };
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        // Notifications get no reply.
        let id = id?;
        let result = match method {
            "initialize" => Ok(self.initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": self.tool_list() })),
            "tools/call" => self.call(&params),
            "resources/list" => self.resource_list(),
            "resources/templates/list" => Ok(json!({
                "resourceTemplates": [{
                    "uriTemplate": "media://works/{id}",
                    "name": "work",
                    "title": "A title in the inventory",
                    "mimeType": "application/json"
                }]
            })),
            "resources/read" => self.read_resource(&params),
            "prompts/list" => Ok(json!({ "prompts": [] })),
            other => Err((-32601, format!("method not found: {other}"))),
        };
        Some(match result {
            Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
            Err((code, message)) => error_reply(id, code, &message),
        })
    }

    fn initialize(&self, params: &Value) -> Value {
        let requested = params
            .get("protocolVersion")
            .and_then(Value::as_str)
            .unwrap_or("");
        let version = PROTOCOL_VERSIONS
            .iter()
            .find(|v| **v == requested)
            .unwrap_or(&PROTOCOL_VERSIONS[0]);
        let mut instructions = INSTRUCTIONS.to_owned();
        if self.read_only {
            instructions.push_str(
                " This server is read-only: it can search and read, not change anything.",
            );
        }
        json!({
            "protocolVersion": version,
            "capabilities": { "tools": { "listChanged": false }, "resources": { "listChanged": false } },
            "serverInfo": { "name": "media-mcp", "title": "Media Inventory", "version": media_core::VERSION },
            "instructions": instructions,
        })
    }

    fn tool_list(&self) -> Vec<Value> {
        tools()
            .into_iter()
            .filter(|t| t.read_only || !self.read_only)
            .map(|t| {
                json!({
                    "name": t.name,
                    "title": t.title,
                    "description": t.description,
                    "inputSchema": t.input,
                    "outputSchema": { "type": "object" },
                    "annotations": {
                        "title": t.title,
                        "readOnlyHint": t.read_only,
                        "destructiveHint": t.destructive,
                        "idempotentHint": t.idempotent,
                        "openWorldHint": t.name == "sync_integration",
                    },
                })
            })
            .collect()
    }

    fn source(&mut self) -> Result<&mut Source, CallError> {
        if self.source.is_none() {
            self.source = Some(Source::open(&self.options).map_err(CallError::Tool)?);
        }
        Ok(self.source.as_mut().expect("opened above"))
    }

    fn call(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let name = params
            .get("name")
            .and_then(Value::as_str)
            .ok_or((-32602, "tools/call needs a name".to_owned()))?;
        let empty = Map::new();
        let args = match params.get("arguments") {
            None | Some(Value::Null) => &empty,
            Some(Value::Object(map)) => map,
            Some(_) => return Err((-32602, "arguments must be an object".into())),
        };
        let Some(tool) = tools().into_iter().find(|t| t.name == name) else {
            return Err((-32602, format!("unknown tool: {name}")));
        };
        if self.read_only && !tool.read_only {
            return Err((
                -32602,
                format!("{name} is not available: this server is read-only"),
            ));
        }
        match self.run_tool(name, args) {
            Ok((summary, structured)) => {
                let structured = match structured {
                    Value::Object(_) => structured,
                    other => json!({ "items": other }),
                };
                Ok(json!({
                    "content": [{ "type": "text", "text": summary }],
                    "structuredContent": structured,
                    "isError": false,
                }))
            }
            Err(CallError::Tool(message)) => Ok(json!({
                "content": [{ "type": "text", "text": message }],
                "isError": true,
            })),
            Err(CallError::Params(message)) => Err((-32602, message)),
        }
    }

    fn run_tool(&mut self, name: &str, args: &Map<String, Value>) -> CallResult {
        match name {
            "get_categories" => Ok((
                "Categories and their fields are in the structured result.".into(),
                media_core::model::categories_json(),
            )),
            "search_media" => {
                let query = work_query(args)?;
                let limit = opt_int(args, "limit")?.map_or(25, |l| l.clamp(1, 500)) as usize;
                let (total, works) = ops::search(self.source()?, &query, limit)?;
                let mut summary: Vec<String> = works.iter().map(text::work_line).collect();
                summary.push(if works.is_empty() {
                    "No titles found.".into()
                } else {
                    format!(
                        "Showing {} of {}.",
                        works.len(),
                        text::count(total, "title", "titles")
                    )
                });
                Ok((
                    summary.join("\n"),
                    json!({ "total": total, "items": works }),
                ))
            }
            "get_work" => {
                let work = ops::show(self.source()?, int(args, "id")?)?;
                Ok((text::work_details(&work), to_value(&work)))
            }
            "get_facets" => {
                let category = opt_category(args)?;
                let facets = ops::facets(self.source()?, category)?;
                Ok((
                    format!("{} in total.", text::count(facets.total, "title", "titles")),
                    to_value(&facets),
                ))
            }
            "create_work" => {
                let category = opt_category(args)?
                    .ok_or_else(|| CallError::Params("category is required".into()))?;
                let fields = draft(args, "fields")?.unwrap_or_default();
                let copies = match args.get("copies") {
                    None | Some(Value::Null) => Vec::new(),
                    Some(Value::Array(list)) => list
                        .iter()
                        .map(|c| {
                            c.as_object().cloned().ok_or_else(|| {
                                CallError::Params("each copy must be an object".into())
                            })
                        })
                        .collect::<Result<_, _>>()?,
                    Some(_) => return Err(CallError::Params("copies must be a list".into())),
                };
                let work = ops::create_work(self.source()?, category, &fields, &copies)?;
                Ok((
                    format!("Added.\n{}", text::work_line(&work)),
                    to_value(&work),
                ))
            }
            "update_work" => {
                let fields = draft(args, "fields")?.unwrap_or_default();
                let work = ops::update_work(
                    self.source()?,
                    int(args, "id")?,
                    &fields,
                    opt_int(args, "version")?,
                )?;
                Ok((
                    format!("Saved.\n{}", text::work_line(&work)),
                    to_value(&work),
                ))
            }
            "add_copy" => {
                let fields = draft(args, "fields")?.unwrap_or_default();
                let copy = ops::add_copy(self.source()?, int(args, "work_id")?, &fields)?;
                Ok((format!("Added copy {}.", copy.id), to_value(&copy)))
            }
            "update_copy" => {
                let fields = draft(args, "fields")?.unwrap_or_default();
                let copy = ops::update_copy(
                    self.source()?,
                    int(args, "id")?,
                    &fields,
                    opt_int(args, "version")?,
                )?;
                Ok((format!("Saved copy {}.", copy.id), to_value(&copy)))
            }
            "add_photo" => {
                let path = string(args, "path")?;
                let alt = opt_string(args, "alt_text")?;
                let photo = ops::add_photo(
                    self.source()?,
                    int(args, "copy_id")?,
                    Path::new(&path),
                    alt.as_deref(),
                )?;
                Ok((format!("Added photo {}.", photo.id), to_value(&photo)))
            }
            "generate_cover" => {
                let cover = ops::generate_cover(self.source()?, int(args, "photo_id")?)?;
                Ok((
                    format!(
                        "Made cover {}. It waits for review: show it to the user, then call set_cover_status.",
                        cover.id
                    ),
                    to_value(&cover),
                ))
            }
            "set_cover_status" => {
                let status = CoverStatus::from_key(&string(args, "status")?).ok_or_else(|| {
                    CallError::Params("status is accepted, rejected or pending".into())
                })?;
                let cover = ops::set_cover_status(self.source()?, int(args, "cover_id")?, status)?;
                Ok((
                    format!("Cover {} is now {}.", cover.id, cover.status.key()),
                    to_value(&cover),
                ))
            }
            "sync_integration" => {
                let import = args.get("import").and_then(Value::as_bool).unwrap_or(false);
                let report = ops::sync_integration(self.source()?, int(args, "id")?, import)?;
                Ok((
                    "Synced. Details are in the structured result.".into(),
                    report,
                ))
            }
            "export_archive" => {
                let path = string(args, "path")?;
                let manifest = ops::export_archive(self.source()?, Path::new(&path))?;
                Ok((format!("Wrote {path}."), to_value(&manifest)))
            }
            "delete_work" => {
                let work = ops::delete_work(self.source()?, int(args, "id")?)?;
                Ok((
                    format!("Deleted “{}”.", work.display_title()),
                    json!({ "deleted": work.id }),
                ))
            }
            "delete_copy" => {
                let copy = ops::delete_copy(self.source()?, int(args, "id")?)?;
                Ok((
                    format!("Deleted copy {}.", copy.id),
                    json!({ "deleted": copy.id }),
                ))
            }
            other => Err(CallError::Params(format!("unknown tool: {other}"))),
        }
    }

    fn resource_list(&mut self) -> Result<Value, (i64, String)> {
        let mut resources = vec![json!({
            "uri": "media://categories",
            "name": "categories",
            "title": "Categories and fields",
            "mimeType": "application/json"
        })];
        // The most recently added titles; templates cover the rest.
        if let Ok(source) = self.source() {
            let query = WorkQuery {
                sort: Some(Sort::Newest),
                ..WorkQuery::default()
            };
            if let Ok((_, works)) = ops::search(source, &query, 100) {
                resources.extend(works.iter().map(|w| {
                    json!({
                        "uri": format!("media://works/{}", w.id),
                        "name": w.display_title(),
                        "description": text::work_line(w),
                        "mimeType": "application/json"
                    })
                }));
            }
        }
        Ok(json!({ "resources": resources }))
    }

    fn read_resource(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let uri = params
            .get("uri")
            .and_then(Value::as_str)
            .ok_or((-32602, "resources/read needs a uri".to_owned()))?;
        let body = if uri == "media://categories" {
            media_core::model::categories_json()
        } else if let Some(id) = uri
            .strip_prefix("media://works/")
            .and_then(|i| i.parse::<i64>().ok())
        {
            let source = self
                .source()
                .map_err(|_| (-32603, "the data source is not available".to_owned()))?;
            match ops::show(source, id) {
                Ok(work) => to_value(&work),
                Err(StoreError::NotFound) => {
                    return Err((-32002, format!("resource not found: {uri}")));
                }
                Err(e) => return Err((-32603, text::error(&e))),
            }
        } else {
            return Err((-32002, format!("resource not found: {uri}")));
        };
        Ok(json!({
            "contents": [{ "uri": uri, "mimeType": "application/json", "text": serde_json::to_string_pretty(&body).unwrap_or_default() }]
        }))
    }
}

fn error_reply(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn to_value<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn int(args: &Map<String, Value>, key: &str) -> Result<i64, CallError> {
    opt_int(args, key)?.ok_or_else(|| CallError::Params(format!("{key} is required")))
}

fn opt_int(args: &Map<String, Value>, key: &str) -> Result<Option<i64>, CallError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| CallError::Params(format!("{key} must be a whole number"))),
        Some(Value::String(s)) => s
            .trim()
            .parse()
            .map(Some)
            .map_err(|_| CallError::Params(format!("{key} must be a whole number"))),
        Some(_) => Err(CallError::Params(format!("{key} must be a whole number"))),
    }
}

fn opt_string(args: &Map<String, Value>, key: &str) -> Result<Option<String>, CallError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone()).filter(|s| !s.trim().is_empty())),
        Some(_) => Err(CallError::Params(format!("{key} must be text"))),
    }
}

fn string(args: &Map<String, Value>, key: &str) -> Result<String, CallError> {
    opt_string(args, key)?.ok_or_else(|| CallError::Params(format!("{key} is required")))
}

fn draft(args: &Map<String, Value>, key: &str) -> Result<Option<Draft>, CallError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(map)) => Ok(Some(map.clone())),
        Some(_) => Err(CallError::Params(format!(
            "{key} must be an object of field values"
        ))),
    }
}

fn opt_category(args: &Map<String, Value>) -> Result<Option<Category>, CallError> {
    opt_string(args, "category")?
        .map(|c| {
            Category::from_key(&c)
                .ok_or_else(|| CallError::Params(format!("unknown category {c:?}")))
        })
        .transpose()
}

fn work_query(args: &Map<String, Value>) -> Result<WorkQuery, CallError> {
    let flag = |key: &str| args.get(key).and_then(Value::as_bool).unwrap_or(false);
    Ok(WorkQuery {
        text: opt_string(args, "query")?.unwrap_or_default(),
        category: opt_category(args)?,
        format: opt_string(args, "format")?
            .map(|f| {
                Format::from_key(&f).ok_or_else(|| {
                    CallError::Params(format!("unknown format {f:?}; see get_categories"))
                })
            })
            .transpose()?,
        platform: opt_string(args, "platform")?,
        storefront: opt_string(args, "storefront")?,
        genre: opt_string(args, "genre")?,
        ownership: opt_string(args, "ownership")?
            .map(|o| {
                Ownership::from_key(&o)
                    .ok_or_else(|| CallError::Params("ownership is physical or digital".into()))
            })
            .transpose()?,
        captions: flag("captions"),
        audio_description: flag("audio_description"),
        sort: opt_string(args, "sort")?
            .map(|s| {
                Sort::from_key(&s).ok_or_else(|| {
                    CallError::Params("sort is relevance, title, newest or year".into())
                })
            })
            .transpose()?,
    })
}
