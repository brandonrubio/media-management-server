//! Outbound HTTP (feature `net`): a thin wrapper over `ureq`, and a typed
//! client for the Media Inventory API used by the remote store, the CLI and
//! the MCP server.

use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::model::FieldError;
use crate::store::StoreError;

/// Largest response body read into memory (archives can be big).
const MAX_RESPONSE: u64 = 4 * 1024 * 1024 * 1024;

/// A response with its body read.
#[derive(Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub content_type: String,
    pub etag: Option<String>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn json<T: DeserializeOwned>(&self) -> Result<T, String> {
        serde_json::from_slice(&self.body).map_err(|e| format!("unexpected response: {e}"))
    }
}

/// A blocking HTTP client that returns every status as a response.
#[derive(Clone)]
pub struct HttpClient {
    agent: ureq::Agent,
}

impl HttpClient {
    pub fn new(timeout: Duration) -> Self {
        let config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(timeout))
            .user_agent(concat!("media-inventory/", env!("CARGO_PKG_VERSION")))
            .build();
        Self {
            agent: ureq::Agent::new_with_config(config),
        }
    }

    pub fn send(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> Result<HttpResponse, String> {
        macro_rules! with_headers {
            ($req:expr) => {{
                let mut req = $req;
                for (name, value) in headers {
                    req = req.header(*name, *value);
                }
                req
            }};
        }
        let result = match method {
            "GET" => with_headers!(self.agent.get(url)).call(),
            "DELETE" => with_headers!(self.agent.delete(url)).call(),
            "POST" => {
                let req = with_headers!(self.agent.post(url));
                match body {
                    Some(b) => req.send(b),
                    None => req.send_empty(),
                }
            }
            "PUT" => {
                let req = with_headers!(self.agent.put(url));
                match body {
                    Some(b) => req.send(b),
                    None => req.send_empty(),
                }
            }
            "PATCH" => {
                let req = with_headers!(self.agent.patch(url));
                match body {
                    Some(b) => req.send(b),
                    None => req.send_empty(),
                }
            }
            other => return Err(format!("unsupported method {other}")),
        };
        let mut response = result.map_err(|e| format!("cannot reach {}: {e}", redact(url)))?;
        let header = |name: &str| {
            response
                .headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        };
        let content_type = header("content-type").unwrap_or_default();
        let etag = header("etag");
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE)
            .read_to_vec()
            .map_err(|e| format!("reading response from {} failed: {e}", redact(url)))?;
        Ok(HttpResponse {
            status,
            content_type,
            etag,
            body,
        })
    }
}

/// Drops the query string, which may hold API keys.
fn redact(url: &str) -> &str {
    url.split('?').next().unwrap_or(url)
}

/// Percent-encodes a query-string value.
pub fn encode(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A client for another Media Inventory server's `/api/v1`.
#[derive(Clone)]
pub struct ApiClient {
    http: HttpClient,
    base: String,
    token: Option<String>,
}

impl ApiClient {
    /// `base` is the server's address, e.g. `https://media.example.com`.
    pub fn new(base: &str, token: Option<&str>) -> Self {
        Self {
            http: HttpClient::new(Duration::from_secs(300)),
            base: base.trim_end_matches('/').to_owned(),
            token: token.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()),
        }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    /// Sends a request to `/api/v1{path}` and maps error statuses to
    /// [`StoreError`]s.
    pub fn request(
        &self,
        method: &str,
        path: &str,
        content_type: Option<&str>,
        body: Option<&[u8]>,
        if_match: Option<i64>,
    ) -> Result<HttpResponse, StoreError> {
        let url = format!("{}/api/v1{path}", self.base);
        let auth = self.token.as_ref().map(|t| format!("Bearer {t}"));
        let if_match = if_match.map(|v| format!("\"v{v}\""));
        let mut headers = vec![("Accept", "application/json")];
        if let Some(auth) = &auth {
            headers.push(("Authorization", auth));
        }
        if let Some(ct) = content_type {
            headers.push(("Content-Type", ct));
        }
        if let Some(tag) = &if_match {
            headers.push(("If-Match", tag));
        }
        let response = self
            .http
            .send(method, &url, &headers, body)
            .map_err(StoreError::Backend)?;
        if response.is_success() {
            Ok(response)
        } else {
            Err(error_from(&response))
        }
    }

    pub fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T, StoreError> {
        let response = self.request("GET", path, None, None, None)?;
        response.json().map_err(StoreError::Backend)
    }

    /// Like [`get`](Self::get), but 404 becomes `None`.
    pub fn get_opt<T: DeserializeOwned>(&self, path: &str) -> Result<Option<T>, StoreError> {
        match self.get(path) {
            Ok(v) => Ok(Some(v)),
            Err(StoreError::NotFound) => Ok(None),
            Err(e) => Err(e),
        }
    }

    pub fn send_json<B: Serialize, T: DeserializeOwned>(
        &self,
        method: &str,
        path: &str,
        body: &B,
        if_match: Option<i64>,
    ) -> Result<T, StoreError> {
        let bytes = serde_json::to_vec(body)?;
        let response = self.request(method, path, Some("application/json"), Some(&bytes), if_match)?;
        response.json().map_err(StoreError::Backend)
    }

    pub fn delete(&self, path: &str) -> Result<(), StoreError> {
        self.request("DELETE", path, None, None, None).map(|_| ())
    }
}

/// Maps an RFC 9457 problem response to a store error.
fn error_from(response: &HttpResponse) -> StoreError {
    let problem: Value = serde_json::from_slice(&response.body).unwrap_or(Value::Null);
    let detail = problem
        .get("detail")
        .or_else(|| problem.get("title"))
        .and_then(Value::as_str)
        .map_or_else(|| format!("server answered {}", response.status), str::to_owned);
    match response.status {
        404 => StoreError::NotFound,
        409 | 412 => StoreError::Conflict {
            current_version: problem.get("current_version").and_then(Value::as_i64).unwrap_or(0),
        },
        400 | 422 => {
            let errors: Vec<FieldError> = problem
                .get("errors")
                .and_then(|e| serde_json::from_value(e.clone()).ok())
                .unwrap_or_default();
            if errors.is_empty() {
                StoreError::Invalid(vec![FieldError::new("", detail)])
            } else {
                StoreError::Invalid(errors)
            }
        }
        401 => StoreError::Backend(format!("not signed in: check the API token ({detail})")),
        403 => StoreError::Backend(format!("not allowed: {detail}")),
        501 => StoreError::Unsupported(detail),
        _ => StoreError::Backend(detail),
    }
}

impl<'de> serde::Deserialize<'de> for FieldError {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        struct Raw {
            #[serde(default)]
            field: String,
            message: String,
        }
        let raw = Raw::deserialize(d)?;
        Ok(Self::new(raw.field, raw.message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_query_values() {
        assert_eq!(encode("a b&c/é"), "a%20b%26c%2F%C3%A9");
    }

    #[test]
    fn maps_problems() {
        let r = |status, body: &str| HttpResponse {
            status,
            content_type: "application/problem+json".into(),
            etag: None,
            body: body.as_bytes().to_vec(),
        };
        assert!(matches!(error_from(&r(404, "")), StoreError::NotFound));
        assert!(matches!(
            error_from(&r(412, r#"{"current_version": 7}"#)),
            StoreError::Conflict { current_version: 7 }
        ));
        match error_from(&r(422, r#"{"errors":[{"field":"title","message":"Enter a title"}]}"#)) {
            StoreError::Invalid(e) => assert_eq!(e[0].field, "title"),
            other => panic!("{other:?}"),
        }
    }
}
