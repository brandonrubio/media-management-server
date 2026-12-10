//! Runtime configuration from the operating system's environment variables.
//!
//! There is no `.env` file support on purpose: in production the values come
//! from the service manager (systemd, Docker, Kubernetes). Secrets can instead
//! be given as files with a `_FILE` suffix (e.g. `MEDIA_AUTH_PASSWORD_FILE`),
//! which works with Docker secrets and systemd credentials.

use std::path::PathBuf;

use media_core::store::Location;

use crate::auth::Credentials;

/// Server settings. See the README for the matching environment variables.
#[derive(Debug)]
pub struct Config {
    /// Address to listen on, e.g. `127.0.0.1:8080`.
    pub bind: String,
    /// Directory holding the SQLite database and uploaded photos.
    pub data_dir: PathBuf,
    /// Number of worker threads (concurrent requests).
    pub workers: usize,
    /// Largest accepted request body, in bytes.
    pub max_body_bytes: usize,
    /// HTTP Basic credentials; `None` disables authentication.
    pub auth: Option<Credentials>,
    /// Where inventory data lives (`MEDIA_STORE`). Defaults to the SQLite
    /// database in `data_dir`.
    pub store: Location,
    /// API token for a remote store (`MEDIA_STORE_TOKEN` / `_FILE`).
    pub store_token: Option<String>,
    /// Other web origins allowed to call the API from a browser
    /// (`MEDIA_CORS_ORIGINS`, comma-separated).
    pub cors_origins: Vec<String>,
    /// `none`, `passthrough` or an http(s) URL (`MEDIA_COVER_GENERATOR`).
    pub cover_generator: String,
    pub cover_generator_token: Option<String>,
    /// Photo autofill: `none`, `anthropic` or an http(s) URL
    /// (`MEDIA_AUTOFILL`). See `docs/autofill.md`.
    pub autofill: String,
    /// Anthropic API key or service token (`MEDIA_AUTOFILL_TOKEN` / `_FILE`).
    pub autofill_token: Option<String>,
    /// Claude model for `anthropic` (`MEDIA_AUTOFILL_MODEL`).
    pub autofill_model: String,
    /// Look up books by ISBN on Open Library (`MEDIA_AUTOFILL_BOOK_LOOKUP`).
    pub autofill_book_lookup: bool,
    /// Find official cover art online for new titles: `online` (Open
    /// Library, and TMDB with a key) or `none` (`MEDIA_COVER_LOOKUP`).
    pub cover_lookup: bool,
    /// TMDB API key or read access token, for film and TV covers
    /// (`MEDIA_TMDB_TOKEN` / `_FILE`).
    pub tmdb_token: Option<String>,
    /// Set by the desktop app: a per-launch secret every request must carry
    /// (as a cookie), so other local programs cannot use the server.
    pub launch_secret: Option<String>,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Self::from_lookup(
            |key| std::env::var(key).ok(),
            |path| std::fs::read_to_string(path).map_err(|e| e.to_string()),
        )
    }

    fn from_lookup(
        get: impl Fn(&str) -> Option<String>,
        read_file: impl Fn(&str) -> Result<String, String>,
    ) -> Result<Self, String> {
        // Treat empty variables as unset, which is what compose files produce.
        let get = |key: &str| get(key).filter(|v| !v.trim().is_empty());
        // A secret may be given directly or as `KEY_FILE` pointing at a file
        // (trailing newlines removed), but not both.
        let secret = |key: &str| -> Result<Option<String>, String> {
            let file_key = format!("{key}_FILE");
            match (get(key), get(&file_key)) {
                (Some(_), Some(_)) => Err(format!("set {key} or {file_key}, not both")),
                (Some(value), None) => Ok(Some(value)),
                (None, Some(path)) => {
                    let value = read_file(path.trim())
                        .map_err(|e| format!("cannot read {file_key} ({path}): {e}"))?;
                    let value = value.trim_end_matches(['\r', '\n']).to_owned();
                    Ok(Some(value).filter(|v| !v.is_empty()))
                }
                (None, None) => Ok(None),
            }
        };

        let number = |key: &str, default: usize, range: std::ops::RangeInclusive<usize>| {
            get(key).map_or(Ok(default), |raw| {
                raw.trim()
                    .parse::<usize>()
                    .ok()
                    .filter(|n| range.contains(n))
                    .ok_or_else(|| {
                        format!(
                            "{key} must be a number between {} and {}",
                            range.start(),
                            range.end()
                        )
                    })
            })
        };

        let auth = match (secret("MEDIA_AUTH_USER")?, secret("MEDIA_AUTH_PASSWORD")?) {
            (Some(user), Some(password)) => Some(Credentials::new(user, password)?),
            (None, None) => None,
            _ => {
                return Err(
                    "set both MEDIA_AUTH_USER and MEDIA_AUTH_PASSWORD (or their _FILE forms), or neither"
                        .to_owned(),
                );
            }
        };

        let data_dir = get("MEDIA_DATA_DIR").map_or_else(|| PathBuf::from("data"), PathBuf::from);
        let store = match get("MEDIA_STORE") {
            Some(url) => Location::parse(&url).map_err(|e| format!("MEDIA_STORE: {e}"))?,
            None => Location::Sqlite(data_dir.join("media.sqlite3")),
        };
        let cors_origins = get("MEDIA_CORS_ORIGINS")
            .map(|v| {
                v.split(',')
                    .map(|o| o.trim().trim_end_matches('/').to_owned())
                    .filter(|o| !o.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        let cover_generator = get("MEDIA_COVER_GENERATOR").unwrap_or_else(|| "none".to_owned());
        media_core::covers::from_setting(&cover_generator, None)
            .map_err(|e| format!("MEDIA_COVER_GENERATOR: {e}"))?;
        let autofill = get("MEDIA_AUTOFILL").unwrap_or_else(|| "none".to_owned());
        let autofill_token = secret("MEDIA_AUTOFILL_TOKEN")?;
        let autofill_model = get("MEDIA_AUTOFILL_MODEL")
            .map(|m| m.trim().to_owned())
            .unwrap_or_else(|| media_core::autofill::DEFAULT_MODEL.to_owned());
        let autofill_book_lookup = match get("MEDIA_AUTOFILL_BOOK_LOOKUP").as_deref().map(str::trim)
        {
            None | Some("openlibrary" | "on" | "true" | "yes") => true,
            Some("none" | "off" | "false" | "no") => false,
            Some(other) => {
                return Err(format!(
                    "MEDIA_AUTOFILL_BOOK_LOOKUP must be openlibrary or none, not {other:?}"
                ));
            }
        };
        media_core::autofill::from_setting(
            &autofill,
            autofill_token.clone(),
            &autofill_model,
            false,
        )
        .map_err(|e| format!("MEDIA_AUTOFILL: {e}"))?;
        let cover_lookup = match get("MEDIA_COVER_LOOKUP").as_deref().map(str::trim) {
            None | Some("online" | "on" | "true" | "yes") => true,
            Some("none" | "off" | "false" | "no") => false,
            Some(other) => {
                return Err(format!(
                    "MEDIA_COVER_LOOKUP must be online or none, not {other:?}"
                ));
            }
        };

        Ok(Self {
            bind: get("MEDIA_BIND").unwrap_or_else(|| "127.0.0.1:8080".to_owned()),
            data_dir,
            workers: number("MEDIA_WORKERS", 8, 1..=256)?,
            max_body_bytes: number("MEDIA_MAX_UPLOAD_MB", 64, 1..=1024)? * 1024 * 1024,
            auth,
            store,
            store_token: secret("MEDIA_STORE_TOKEN")?,
            cors_origins,
            cover_generator,
            cover_generator_token: secret("MEDIA_COVER_GENERATOR_TOKEN")?,
            autofill,
            autofill_token,
            autofill_model,
            autofill_book_lookup,
            cover_lookup,
            tmdb_token: secret("MEDIA_TMDB_TOKEN")?,
            launch_secret: None,
        })
    }

    /// The local database for API tokens and integration settings: the
    /// inventory database itself when that is local SQLite.
    pub fn settings_path(&self) -> PathBuf {
        match &self.store {
            Location::Sqlite(path) => path.clone(),
            Location::Remote(_) => self.data_dir.join("settings.sqlite3"),
        }
    }

    /// True when the server listens only on the loopback interface.
    pub fn is_loopback_only(&self) -> bool {
        self.bind.starts_with("127.")
            || self.bind.starts_with("[::1]")
            || self.bind.starts_with("localhost:")
    }

    /// A config for a server on this computer only, with its data in
    /// `data_dir` (used by tests and the desktop app).
    pub fn local(data_dir: PathBuf) -> Self {
        Self {
            bind: "127.0.0.1:0".to_owned(),
            store: Location::Sqlite(data_dir.join("media.sqlite3")),
            data_dir,
            workers: 4,
            max_body_bytes: 64 * 1024 * 1024,
            auth: None,
            store_token: None,
            cors_origins: Vec::new(),
            cover_generator: "none".to_owned(),
            cover_generator_token: None,
            autofill: "none".to_owned(),
            autofill_token: None,
            autofill_model: media_core::autofill::DEFAULT_MODEL.to_owned(),
            autofill_book_lookup: true,
            cover_lookup: false,
            tmdb_token: None,
            launch_secret: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn config(vars: &[(&str, &str)]) -> Result<Config, String> {
        let map: HashMap<String, String> = vars
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        Config::from_lookup(
            |key| map.get(key).cloned(),
            |path| match path {
                "/run/secrets/pw" => Ok("s3cret\n".to_owned()),
                _ => Err("no such file".to_owned()),
            },
        )
    }

    #[test]
    fn reads_secrets_from_files() {
        let c = config(&[
            ("MEDIA_AUTH_USER", "me"),
            ("MEDIA_AUTH_PASSWORD_FILE", "/run/secrets/pw"),
        ])
        .unwrap();
        let creds = c.auth.unwrap();
        // "me:s3cret"
        assert!(creds.verify(Some("Basic bWU6czNjcmV0")));
        assert!(
            config(&[
                ("MEDIA_AUTH_PASSWORD", "x"),
                ("MEDIA_AUTH_PASSWORD_FILE", "/run/secrets/pw")
            ])
            .is_err()
        );
        assert!(
            config(&[
                ("MEDIA_AUTH_USER", "me"),
                ("MEDIA_AUTH_PASSWORD_FILE", "/missing")
            ])
            .is_err()
        );
    }

    #[test]
    fn reads_autofill() {
        let c = config(&[]).unwrap();
        assert_eq!(c.autofill, "none");
        assert_eq!(c.autofill_model, "claude-sonnet-5-5");
        assert!(c.autofill_book_lookup);
        // Without the `net` feature, network backends are refused.
        #[cfg(not(feature = "net"))]
        assert!(
            config(&[
                ("MEDIA_AUTOFILL", "anthropic"),
                ("MEDIA_AUTOFILL_TOKEN_FILE", "/run/secrets/pw"),
            ])
            .is_err()
        );
        #[cfg(feature = "net")]
        {
            let c = config(&[
                ("MEDIA_AUTOFILL", "anthropic"),
                ("MEDIA_AUTOFILL_TOKEN_FILE", "/run/secrets/pw"),
                ("MEDIA_AUTOFILL_MODEL", "claude-opus-5-5"),
                ("MEDIA_AUTOFILL_BOOK_LOOKUP", "none"),
            ])
            .unwrap();
            assert_eq!(c.autofill_token.as_deref(), Some("s3cret"));
            assert_eq!(c.autofill_model, "claude-opus-5-5");
            assert!(!c.autofill_book_lookup);
        }
        // The API key is required.
        assert!(config(&[("MEDIA_AUTOFILL", "anthropic")]).is_err());
        assert!(config(&[("MEDIA_AUTOFILL", "magic")]).is_err());
        assert!(config(&[("MEDIA_AUTOFILL_BOOK_LOOKUP", "google")]).is_err());
    }

    #[test]
    fn reads_cover_lookup() {
        let c = config(&[]).unwrap();
        assert!(c.cover_lookup);
        assert_eq!(c.tmdb_token, None);
        let c = config(&[
            ("MEDIA_COVER_LOOKUP", "none"),
            ("MEDIA_TMDB_TOKEN_FILE", "/run/secrets/pw"),
        ])
        .unwrap();
        assert!(!c.cover_lookup);
        assert_eq!(c.tmdb_token.as_deref(), Some("s3cret"));
        assert!(config(&[("MEDIA_COVER_LOOKUP", "google")]).is_err());
    }

    #[test]
    fn defaults() {
        let c = config(&[]).unwrap();
        assert_eq!(c.bind, "127.0.0.1:8080");
        assert_eq!(c.workers, 8);
        assert_eq!(c.max_body_bytes, 64 * 1024 * 1024);
        assert!(c.auth.is_none());
        assert!(c.is_loopback_only());
        assert_eq!(
            c.store,
            Location::Sqlite(PathBuf::from("data/media.sqlite3"))
        );
        assert_eq!(c.settings_path(), PathBuf::from("data/media.sqlite3"));
    }

    #[test]
    fn reads_store_and_cors() {
        let c = config(&[
            ("MEDIA_STORE", "https://home.example/"),
            ("MEDIA_STORE_TOKEN_FILE", "/run/secrets/pw"),
            (
                "MEDIA_CORS_ORIGINS",
                "https://a.example, https://b.example/",
            ),
        ])
        .unwrap();
        assert_eq!(c.store, Location::Remote("https://home.example".into()));
        assert_eq!(c.store_token.as_deref(), Some("s3cret"));
        assert_eq!(c.cors_origins, ["https://a.example", "https://b.example"]);
        assert_eq!(c.settings_path(), PathBuf::from("data/settings.sqlite3"));
        assert!(config(&[("MEDIA_COVER_GENERATOR", "magic")]).is_err());
        assert!(config(&[("MEDIA_STORE", "ftp://x")]).is_err());
    }

    #[test]
    fn validates_values() {
        assert!(config(&[("MEDIA_WORKERS", "0")]).is_err());
        assert!(config(&[("MEDIA_AUTH_USER", "me")]).is_err());
        assert!(
            config(&[("MEDIA_AUTH_USER", "me"), ("MEDIA_AUTH_PASSWORD", "pw")])
                .unwrap()
                .auth
                .is_some()
        );
        assert!(
            config(&[("MEDIA_AUTH_USER", ""), ("MEDIA_AUTH_PASSWORD", "")])
                .unwrap()
                .auth
                .is_none()
        );
    }
}
