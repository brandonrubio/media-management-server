//! A test harness: a server state over a fresh temporary data directory,
//! called directly without sockets.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use media_server::Config;
use media_server::app::{self, App};
use media_server::http::{Method, Request, Response};
use serde_json::Value;

/// A minimal PNG (only the signature matters for upload checks).
pub const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDRtest-image";

pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "media-server-test-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct TestServer {
    pub app: App,
    pub dir: TempDir,
}

const HOST: &str = "inventory.test";
const ORIGIN: &str = "http://inventory.test";

impl TestServer {
    pub fn new() -> Self {
        Self::with(|_| {})
    }

    pub fn with(change: impl FnOnce(&mut Config)) -> Self {
        let dir = TempDir::new();
        let mut config = Config::local(dir.0.clone());
        change(&mut config);
        let app = App::open(Arc::new(config)).unwrap();
        Self { app, dir }
    }

    pub fn request(
        &mut self,
        method: Method,
        target: &str,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> Response {
        let mut all = vec![("Host", HOST)];
        all.extend_from_slice(headers);
        let req = Request::new(method, target, &all, body);
        app::handle(&mut self.app, &req)
    }

    pub fn get(&mut self, target: &str) -> Response {
        self.request(Method::Get, target, &[], Vec::new())
    }

    /// Submits a URL-encoded form from this site.
    pub fn post(&mut self, target: &str, fields: &[(&str, &str)]) -> Response {
        let body = fields
            .iter()
            .map(|(k, v)| format!("{}={}", media_core::encode(k), media_core::encode(v)))
            .collect::<Vec<_>>()
            .join("&");
        self.request(
            Method::Post,
            target,
            &[
                ("Content-Type", "application/x-www-form-urlencoded"),
                ("Origin", ORIGIN),
            ],
            body.into_bytes(),
        )
    }

    /// Submits a multipart form with text fields and files `(field, name, data)`.
    pub fn post_multipart(
        &mut self,
        target: &str,
        fields: &[(&str, &str)],
        files: &[(&str, &str, &[u8])],
    ) -> Response {
        let boundary = "----test-boundary-7d1";
        let mut body = Vec::new();
        for (name, value) in fields {
            body.extend_from_slice(
                format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes(),
            );
        }
        for (name, filename, data) in files {
            body.extend_from_slice(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"; filename=\"{filename}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
                )
                .as_bytes(),
            );
            body.extend_from_slice(data);
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
        let content_type = format!("multipart/form-data; boundary={boundary}");
        self.request(
            Method::Post,
            target,
            &[("Content-Type", &content_type), ("Origin", ORIGIN)],
            body,
        )
    }

    /// Calls the API with an optional bearer token and JSON body.
    pub fn api(
        &mut self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> Response {
        self.api_with(method, path, token, body, &[])
    }

    pub fn api_with(
        &mut self,
        method: Method,
        path: &str,
        token: Option<&str>,
        body: Option<Value>,
        extra: &[(&str, &str)],
    ) -> Response {
        let auth = token.map(|t| format!("Bearer {t}"));
        let mut headers: Vec<(&str, &str)> = Vec::new();
        if let Some(a) = &auth {
            headers.push(("Authorization", a));
        }
        let bytes = match body {
            Some(v) => {
                headers.push(("Content-Type", "application/json"));
                serde_json::to_vec(&v).unwrap()
            }
            None => Vec::new(),
        };
        headers.extend_from_slice(extra);
        self.request(method, &format!("/api/v1{path}"), &headers, bytes)
    }

    /// Adds a film with one DVD copy through the web form and returns its id.
    pub fn add_film(&mut self, title: &str) -> i64 {
        let response = self.post(
            "/works",
            &[
                ("category", "film_tv"),
                ("title", title),
                ("year", "1982"),
                ("copy_format", "dvd"),
            ],
        );
        assert_eq!(response.status, 303, "{}", text(&response));
        location_id(&response)
    }
}

pub fn text(response: &Response) -> String {
    String::from_utf8_lossy(response.body()).into_owned()
}

pub fn json(response: &Response) -> Value {
    serde_json::from_slice(response.body())
        .unwrap_or_else(|e| panic!("not JSON ({e}): {}", text(response)))
}

/// The numeric id in a `Location: /works/12?…` header.
pub fn location_id(response: &Response) -> i64 {
    let location = response.header("Location").expect("Location header");
    location
        .split(['/', '?', '#'])
        .filter_map(|s| s.parse().ok())
        .next()
        .unwrap_or_else(|| panic!("no id in {location}"))
}
