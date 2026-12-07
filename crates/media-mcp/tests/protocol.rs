//! Drives the MCP server with scripted JSON-RPC messages.

use std::path::PathBuf;

use media_cli::source::Source;
use media_core::store::sqlite::SqliteStore;
use media_mcp::Server;
use serde_json::{Value, json};

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn server(read_only: bool) -> (Server, Temp) {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "media-mcp-test-{}-{}",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let store = SqliteStore::open(&dir.join("media.sqlite3")).unwrap();
    (
        Server::with_source(Source::Local(store), read_only),
        Temp(dir),
    )
}

fn rpc(server: &mut Server, id: i64, method: &str, params: Value) -> Value {
    let line =
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string();
    let reply: Value = serde_json::from_str(&server.handle_line(&line).expect("a reply")).unwrap();
    assert_eq!(reply["id"], id);
    reply
}

fn call(server: &mut Server, name: &str, arguments: Value) -> Value {
    rpc(
        server,
        9,
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
    )["result"]
        .clone()
}

#[test]
fn handshake_negotiates_versions() {
    let (mut s, _t) = server(false);
    let r = rpc(
        &mut s,
        1,
        "initialize",
        json!({ "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } }),
    );
    assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(r["result"]["serverInfo"]["name"], "media-mcp");
    let r = rpc(
        &mut s,
        2,
        "initialize",
        json!({ "protocolVersion": "1999-01-01" }),
    );
    assert_eq!(
        r["result"]["protocolVersion"],
        media_mcp::PROTOCOL_VERSIONS[0]
    );
    // Notifications get no reply.
    assert!(
        s.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .is_none()
    );
    assert_eq!(rpc(&mut s, 3, "ping", json!({}))["result"], json!({}));
    assert_eq!(rpc(&mut s, 4, "nope", json!({}))["error"]["code"], -32601);
    let bad: Value = serde_json::from_str(&s.handle_line("{not json").unwrap()).unwrap();
    assert_eq!(bad["error"]["code"], -32700);
}

#[test]
fn tools_have_schemas_and_annotations() {
    let (mut s, _t) = server(false);
    let tools = rpc(&mut s, 1, "tools/list", json!({}))["result"]["tools"]
        .as_array()
        .unwrap()
        .clone();
    assert!(tools.len() >= 15);
    for tool in &tools {
        assert_eq!(tool["inputSchema"]["type"], "object", "{}", tool["name"]);
        assert!(tool["annotations"]["readOnlyHint"].is_boolean());
        assert!(!tool["description"].as_str().unwrap().is_empty());
    }
    let delete = tools.iter().find(|t| t["name"] == "delete_work").unwrap();
    assert_eq!(delete["annotations"]["destructiveHint"], true);
}

#[test]
fn read_only_hides_and_refuses_writes() {
    let (mut s, _t) = server(true);
    let tools = rpc(&mut s, 1, "tools/list", json!({}))["result"]["tools"]
        .as_array()
        .unwrap()
        .clone();
    assert!(
        tools
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true)
    );
    assert!(tools.iter().any(|t| t["name"] == "search_media"));
    let r = rpc(
        &mut s,
        2,
        "tools/call",
        json!({ "name": "create_work", "arguments": { "category": "book", "fields": { "title": "x" } } }),
    );
    assert_eq!(r["error"]["code"], -32602);
}

#[test]
fn create_search_update_and_delete() {
    let (mut s, _t) = server(false);
    let r = call(
        &mut s,
        "create_work",
        json!({
            "category": "film_tv",
            "fields": { "title": "Blade Runner", "year": 1982 },
            "copies": [{ "format": "dvd" }, { "format": "uhd_blu_ray", "audio_description": true }]
        }),
    );
    assert_eq!(r["isError"], false, "{r}");
    let id = r["structuredContent"]["id"].as_i64().unwrap();
    let version = r["structuredContent"]["version"].as_i64().unwrap();

    let r = call(
        &mut s,
        "search_media",
        json!({ "query": "blade runnr", "audio_description": true }),
    );
    assert_eq!(r["structuredContent"]["total"], 1);
    assert!(
        r["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Blade Runner (1982)")
    );

    let r = call(
        &mut s,
        "update_work",
        json!({ "id": id, "fields": { "year": 1992 }, "version": version }),
    );
    assert_eq!(r["structuredContent"]["year"], 1992);
    // A stale version is a tool error the agent can act on.
    let r = call(
        &mut s,
        "update_work",
        json!({ "id": id, "fields": { "year": 2007 }, "version": version }),
    );
    assert_eq!(r["isError"], true);
    assert!(
        r["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("changed by someone else")
    );

    let r = rpc(
        &mut s,
        5,
        "resources/read",
        json!({ "uri": format!("media://works/{id}") }),
    );
    let body: Value =
        serde_json::from_str(r["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(body["title"], "Blade Runner");
    let list = rpc(&mut s, 6, "resources/list", json!({}));
    assert!(
        list["result"]["resources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["uri"] == format!("media://works/{id}"))
    );

    let r = call(&mut s, "delete_work", json!({ "id": id }));
    assert_eq!(r["isError"], false);
    let r = call(&mut s, "get_work", json!({ "id": id }));
    assert_eq!(r["isError"], true);
}

#[test]
fn invalid_fields_come_back_as_tool_errors() {
    let (mut s, _t) = server(false);
    let r = call(
        &mut s,
        "create_work",
        json!({ "category": "book", "fields": { "title": "Dune", "year": "soon" }, "copies": [{ "format": "dvd" }] }),
    );
    assert_eq!(r["isError"], true);
    let message = r["content"][0]["text"].as_str().unwrap();
    assert!(message.contains("year:"), "{message}");
    assert!(message.contains("copies[0].format:"), "{message}");
    // Missing required arguments are protocol errors.
    let r = rpc(
        &mut s,
        2,
        "tools/call",
        json!({ "name": "get_work", "arguments": {} }),
    );
    assert_eq!(r["error"]["code"], -32602);
    let cats = call(&mut s, "get_categories", json!({}));
    assert_eq!(cats["structuredContent"]["items"][3]["key"], "video_game");
}
