//! Where the inventory is: a local database, or a server through its API.
//!
//! Resolution order: `--store`, `--server`, the `MEDIA_STORE` and
//! `MEDIA_SERVER` environment variables, then the server saved by
//! `media login`. Tokens come from `--token-file`, `MEDIA_TOKEN`,
//! `MEDIA_TOKEN_FILE`, or the saved login.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use media_core::covers::CoverGenerator;
use media_core::store::remote::RemoteStore;
use media_core::store::sqlite::SqliteStore;
use media_core::store::{Location, Settings, Store};
use serde::{Deserialize, Serialize};

/// Command line or tool options naming a data source.
#[derive(Clone, Debug, Default)]
pub struct SourceOptions {
    pub store: Option<String>,
    pub server: Option<String>,
    pub token_file: Option<PathBuf>,
}

/// An open data source.
pub enum Source {
    Local(SqliteStore),
    Remote(RemoteStore),
}

#[derive(Serialize, Deserialize)]
pub struct Login {
    pub server: String,
    pub token: String,
}

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|v| !v.trim().is_empty())
}

/// The per-user configuration directory for this app.
pub fn config_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        env("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| PathBuf::from(h).join("Library/Application Support"))
    } else {
        env("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| env("HOME").map(|h| PathBuf::from(h).join(".config")))
    };
    base.map(|b| b.join("media-inventory"))
}

fn login_path() -> Option<PathBuf> {
    config_dir().map(|d| d.join("login.json"))
}

pub fn saved_login() -> Option<Login> {
    let text = fs::read_to_string(login_path()?).ok()?;
    serde_json::from_str(&text).ok()
}

/// Saves a login readable only by this user.
pub fn save_login(login: &Login) -> Result<PathBuf, String> {
    let path = login_path().ok_or("cannot find a configuration directory (set HOME)")?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&path)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    let json = serde_json::to_string_pretty(login).map_err(|e| e.to_string())?;
    file.write_all(json.as_bytes()).map_err(|e| e.to_string())?;
    Ok(path)
}

pub fn remove_login() -> Result<bool, String> {
    let Some(path) = login_path() else {
        return Ok(false);
    };
    match fs::remove_file(&path) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("cannot remove {}: {e}", path.display())),
    }
}

fn read_token_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path)
        .map(|t| t.trim().to_owned())
        .map_err(|e| format!("cannot read token file {}: {e}", path.display()))
}

/// Error text when no data source is configured.
pub const NO_SOURCE: &str = "no data source: pass --store sqlite:///path/media.sqlite3 or --server https://host, \
set MEDIA_STORE or MEDIA_SERVER, or run `media login https://host`";

impl Source {
    pub fn open(options: &SourceOptions) -> Result<Self, String> {
        let explicit_token = match &options.token_file {
            Some(path) => Some(read_token_file(path)?),
            None => match (env("MEDIA_TOKEN"), env("MEDIA_TOKEN_FILE")) {
                (Some(t), _) => Some(t),
                (None, Some(path)) => Some(read_token_file(Path::new(&path))?),
                (None, None) => None,
            },
        };
        let location = options
            .store
            .clone()
            .or_else(|| options.server.clone())
            .or_else(|| env("MEDIA_STORE"))
            .or_else(|| env("MEDIA_SERVER"));
        let (location, token) = match location {
            Some(l) => {
                let parsed = Location::parse(&l)?;
                let token = explicit_token.or_else(|| match &parsed {
                    Location::Remote(url) => saved_login()
                        .filter(|s| same_server(&s.server, url))
                        .map(|s| s.token),
                    Location::Sqlite(_) => None,
                });
                (parsed, token)
            }
            None => {
                let login = saved_login().ok_or(NO_SOURCE)?;
                (
                    Location::parse(&login.server)?,
                    explicit_token.or(Some(login.token)),
                )
            }
        };
        Self::open_location(&location, token.as_deref())
    }

    pub fn open_location(location: &Location, token: Option<&str>) -> Result<Self, String> {
        match location {
            Location::Sqlite(path) => {
                if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                    fs::create_dir_all(dir)
                        .map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
                }
                SqliteStore::open(path)
                    .map(Self::Local)
                    .map_err(|e| format!("cannot open {}: {e}", path.display()))
            }
            Location::Remote(url) => RemoteStore::connect(url, token)
                .map(Self::Remote)
                .map_err(|e| format!("cannot connect to {url}: {e}")),
        }
    }

    pub fn store(&mut self) -> &mut dyn Store {
        match self {
            Self::Local(s) => s,
            Self::Remote(s) => s,
        }
    }

    /// Local settings (tokens, integrations); servers manage their own.
    pub fn settings(&mut self) -> Option<&mut dyn Settings> {
        match self {
            Self::Local(s) => Some(s),
            Self::Remote(_) => None,
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Self::Local(s) => s.describe(),
            Self::Remote(s) => s.describe(),
        }
    }

    /// The cover generator for a local database, from `MEDIA_COVER_GENERATOR`.
    pub fn local_cover_generator() -> Result<Option<std::sync::Arc<dyn CoverGenerator>>, String> {
        let setting = env("MEDIA_COVER_GENERATOR").unwrap_or_default();
        media_core::covers::from_setting(&setting, env("MEDIA_COVER_GENERATOR_TOKEN"))
    }
}

fn same_server(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.trim_end_matches('/')
            .trim_end_matches("/api/v1")
            .to_ascii_lowercase()
    };
    norm(a) == norm(b)
}
