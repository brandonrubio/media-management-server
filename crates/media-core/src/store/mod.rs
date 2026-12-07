//! Pluggable storage.
//!
//! Everything that reads or writes inventory data goes through [`Store`], so
//! the same server, CLI, MCP server and desktop app can work on:
//!
//! - a local SQLite file ([`sqlite::SqliteStore`], the default),
//! - another Media Inventory instance over its API ([`remote::RemoteStore`],
//!   with the `net` feature), e.g. a server at home used as the data source
//!   for a hosted front end.
//!
//! [`open`] picks the backend from a URL such as `sqlite:///data/media.sqlite3`
//! or `https://media.example.com`.

#[cfg(feature = "net")]
pub mod remote;
pub mod sqlite;

use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::model::{
    Copy, CopyInput, Cover, CoverSource, CoverStatus, FieldError, Photo, Work, WorkInput,
};
use crate::photos::ImageKind;

/// Why a storage operation failed.
#[derive(Debug)]
pub enum StoreError {
    NotFound,
    /// The record changed since it was read (`If-Match` / version mismatch).
    Conflict {
        current_version: i64,
    },
    /// The input was rejected.
    Invalid(Vec<FieldError>),
    /// This backend cannot do that (e.g. API tokens on a remote store).
    Unsupported(String),
    /// Anything else: I/O, database or network errors.
    Backend(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("not found"),
            Self::Conflict { current_version } => write!(
                f,
                "the record was changed by someone else (now version {current_version}); reload and try again"
            ),
            Self::Invalid(errors) => {
                let messages: Vec<&str> = errors.iter().map(|e| e.message.as_str()).collect();
                write!(f, "invalid input: {}", messages.join("; "))
            }
            Self::Unsupported(what) => write!(f, "not supported by this data source: {what}"),
            Self::Backend(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(err: rusqlite::Error) -> Self {
        Self::Backend(format!("database error: {err}"))
    }
}

impl From<std::io::Error> for StoreError {
    fn from(err: std::io::Error) -> Self {
        Self::Backend(format!("file error: {err}"))
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(err: serde_json::Error) -> Self {
        Self::Backend(format!("JSON error: {err}"))
    }
}

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

/// An image to store.
#[derive(Clone, Copy, Debug)]
pub struct NewImage<'a> {
    pub data: &'a [u8],
    pub kind: ImageKind,
    pub original_name: Option<&'a str>,
    pub alt_text: Option<&'a str>,
    /// Kept when restoring an export; `None` means now.
    pub created_at: Option<&'a str>,
}

impl<'a> NewImage<'a> {
    pub fn new(data: &'a [u8], kind: ImageKind) -> Self {
        Self {
            data,
            kind,
            original_name: None,
            alt_text: None,
            created_at: None,
        }
    }
}

/// Cover metadata.
#[derive(Clone, Debug)]
pub struct NewCover {
    pub source: CoverSource,
    pub source_photo_id: Option<i64>,
    pub generator: Option<String>,
    pub status: CoverStatus,
}

/// New ids given to a work and its copies when restoring an export.
#[derive(Clone, Debug, Default)]
pub struct Restored {
    pub work_id: i64,
    /// `(id in the export, new id)` for each copy.
    pub copies: Vec<(i64, i64)>,
}

/// Inventory data storage. Implementations must keep `version` numbers
/// increasing on every change and remove image files with their records.
pub trait Store: Send {
    /// Human-readable description, e.g. "SQLite database /data/media.sqlite3".
    fn describe(&self) -> String;

    /// Every work with its copies, photos and covers.
    fn list_works(&mut self) -> Result<Vec<Work>>;
    fn get_work(&mut self, id: i64) -> Result<Option<Work>>;
    /// Creates a work and, optionally, its first copies.
    fn create_work(&mut self, work: &WorkInput, copies: &[CopyInput]) -> Result<Work>;
    /// Replaces a work's fields. With `if_version`, fails with
    /// [`StoreError::Conflict`] if it changed since.
    fn update_work(&mut self, id: i64, work: &WorkInput, if_version: Option<i64>) -> Result<Work>;
    fn delete_work(&mut self, id: i64) -> Result<()>;

    fn get_copy(&mut self, id: i64) -> Result<Option<Copy>>;
    fn add_copy(&mut self, work_id: i64, copy: &CopyInput) -> Result<Copy>;
    fn update_copy(&mut self, id: i64, copy: &CopyInput, if_version: Option<i64>) -> Result<Copy>;
    fn delete_copy(&mut self, id: i64) -> Result<()>;

    fn add_photo(&mut self, copy_id: i64, image: &NewImage<'_>) -> Result<Photo>;
    fn get_photo(&mut self, id: i64) -> Result<Option<Photo>>;
    fn photo_data(&mut self, id: i64) -> Result<Option<(Photo, Vec<u8>)>>;
    fn set_photo_alt(&mut self, id: i64, alt_text: Option<&str>) -> Result<Photo>;
    fn delete_photo(&mut self, id: i64) -> Result<Photo>;

    fn add_cover(&mut self, work_id: i64, image: &NewImage<'_>, cover: &NewCover) -> Result<Cover>;
    fn cover_data(&mut self, id: i64) -> Result<Option<(Cover, Vec<u8>)>>;
    /// Accepting a cover moves any previously accepted cover to rejected.
    fn set_cover_status(&mut self, id: i64, status: CoverStatus) -> Result<Cover>;
    fn delete_cover(&mut self, id: i64) -> Result<Cover>;

    /// Inserts a work exactly as exported (timestamps included), without its
    /// photos and covers, which are added afterwards.
    fn restore_work(&mut self, work: &Work) -> Result<Restored>;
    /// Deletes every work, copy, photo and cover.
    fn clear(&mut self) -> Result<()>;

    /// Imports a whole archive. The default restores work by work; a
    /// remote store sends the archive to the server in one request.
    fn import_archive(
        &mut self,
        archive: &mut dyn std::io::Read,
        replace: bool,
    ) -> Result<crate::archive::ImportReport> {
        crate::archive::import_into(self, archive, replace)
    }
}

/// What an API token may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Read,
    ReadWrite,
}

impl Scope {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::ReadWrite => "read_write",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match crate::model::normalize_key(key).as_str() {
            "read" => Some(Self::Read),
            "read_write" | "write" => Some(Self::ReadWrite),
            _ => None,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Read => "Read only",
            Self::ReadWrite => "Read and write",
        }
    }
}

/// An API token's metadata. The secret itself is only shown once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ApiToken {
    pub id: i64,
    pub name: String,
    pub scope: Scope,
    pub created_at: String,
    pub last_used_at: Option<String>,
}

/// A configured integration with another service.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IntegrationConfig {
    pub id: i64,
    /// `jellyfin`, `emby`, `opds`, `steam`.
    pub kind: String,
    pub name: String,
    pub base_url: String,
    /// API key or password. Never returned by the API.
    #[serde(skip_serializing, default)]
    pub credential: String,
    /// Kind-specific settings, e.g. `{"steam_id": "…"}`.
    #[serde(default)]
    pub settings: Map<String, Value>,
    #[serde(default)]
    pub last_sync_at: Option<String>,
    #[serde(default)]
    pub last_sync_status: Option<String>,
}

/// Server-local settings: API tokens and integrations. Kept in a local
/// database even when inventory data lives elsewhere.
pub trait Settings: Send {
    fn create_token(&mut self, name: &str, scope: Scope, token_hash: &str) -> Result<ApiToken>;
    /// Looks a token up by hash and records that it was used.
    fn use_token(&mut self, token_hash: &str) -> Result<Option<ApiToken>>;
    fn list_tokens(&mut self) -> Result<Vec<ApiToken>>;
    fn revoke_token(&mut self, id: i64) -> Result<()>;

    fn list_integrations(&mut self) -> Result<Vec<IntegrationConfig>>;
    fn get_integration(&mut self, id: i64) -> Result<Option<IntegrationConfig>>;
    /// Inserts when `id` is 0, otherwise updates. Returns the id.
    fn save_integration(&mut self, config: &IntegrationConfig) -> Result<i64>;
    fn delete_integration(&mut self, id: i64) -> Result<()>;
    fn record_sync(&mut self, id: i64, status: &str) -> Result<()>;
}

/// Where inventory data lives, parsed from a URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Location {
    /// `sqlite:///path/to/media.sqlite3` or a plain file path. Photos are
    /// kept next to the database.
    Sqlite(PathBuf),
    /// `https://host[/prefix]`: another instance's API.
    Remote(String),
}

impl Location {
    pub fn parse(url: &str) -> Result<Self, String> {
        let url = url.trim();
        if let Some(path) = url.strip_prefix("sqlite://") {
            if path.is_empty() {
                return Err(
                    "sqlite:// needs a file path, e.g. sqlite:///data/media.sqlite3".into(),
                );
            }
            return Ok(Self::Sqlite(PathBuf::from(path)));
        }
        if url.starts_with("https://") || url.starts_with("http://") {
            let base = url.trim_end_matches('/');
            let base = base.strip_suffix("/api/v1").unwrap_or(base);
            return Ok(Self::Remote(base.to_owned()));
        }
        if url.starts_with("postgres://") || url.starts_with("postgresql://") {
            return Err("PostgreSQL support is planned but not built in yet; use sqlite:// or a remote server".into());
        }
        if url.contains("://") {
            return Err(format!(
                "unsupported data source {url:?}; use sqlite://… or https://…"
            ));
        }
        Ok(Self::Sqlite(PathBuf::from(url)))
    }

    /// The directory for photos and covers of a SQLite store.
    pub fn files_dir(db_path: &Path) -> PathBuf {
        db_path
            .parent()
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
    }
}

impl fmt::Display for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(path) => write!(f, "sqlite://{}", path.display()),
            Self::Remote(url) => f.write_str(url),
        }
    }
}

/// Opens a store. `token` is used for remote stores.
pub fn open(location: &Location, token: Option<&str>) -> Result<Box<dyn Store>> {
    match location {
        Location::Sqlite(path) => Ok(Box::new(sqlite::SqliteStore::open(path)?)),
        #[cfg(feature = "net")]
        Location::Remote(base) => Ok(Box::new(remote::RemoteStore::connect(base, token)?)),
        #[cfg(not(feature = "net"))]
        Location::Remote(_) => {
            let _ = token;
            Err(StoreError::Unsupported(
                "remote data sources (built without the `net` feature)".into(),
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_locations() {
        assert_eq!(
            Location::parse("sqlite:///data/m.sqlite3").unwrap(),
            Location::Sqlite("/data/m.sqlite3".into())
        );
        assert_eq!(
            Location::parse("data/m.sqlite3").unwrap(),
            Location::Sqlite("data/m.sqlite3".into())
        );
        assert_eq!(
            Location::parse("https://home.example/api/v1/").unwrap(),
            Location::Remote("https://home.example".into())
        );
        assert!(Location::parse("ftp://x").is_err());
    }
}
