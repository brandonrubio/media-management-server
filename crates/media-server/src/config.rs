//! Runtime configuration from the operating system's environment variables.
//!
//! There is no `.env` file support on purpose: in production the values come
//! from the service manager (systemd, Docker, Kubernetes). Secrets can instead
//! be given as files with a `_FILE` suffix (e.g. `MEDIA_AUTH_PASSWORD_FILE`),
//! which works with Docker secrets and systemd credentials.

use std::path::PathBuf;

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

        Ok(Self {
            bind: get("MEDIA_BIND").unwrap_or_else(|| "127.0.0.1:8080".to_owned()),
            data_dir: get("MEDIA_DATA_DIR").map_or_else(|| PathBuf::from("data"), PathBuf::from),
            workers: number("MEDIA_WORKERS", 8, 1..=256)?,
            max_body_bytes: number("MEDIA_MAX_UPLOAD_MB", 64, 1..=1024)? * 1024 * 1024,
            auth,
        })
    }

    pub fn database_path(&self) -> PathBuf {
        self.data_dir.join("media.sqlite3")
    }

    pub fn photos_dir(&self) -> PathBuf {
        self.data_dir.join("photos")
    }

    /// True when the server listens only on the loopback interface.
    pub fn is_loopback_only(&self) -> bool {
        self.bind.starts_with("127.")
            || self.bind.starts_with("[::1]")
            || self.bind.starts_with("localhost:")
    }

    /// Builds a config for tests.
    #[cfg(test)]
    pub fn for_tests(data_dir: PathBuf, auth: Option<Credentials>) -> Self {
        Self {
            bind: "127.0.0.1:0".to_owned(),
            data_dir,
            workers: 1,
            max_body_bytes: 1024 * 1024,
            auth,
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
        assert!(config(&[
            ("MEDIA_AUTH_PASSWORD", "x"),
            ("MEDIA_AUTH_PASSWORD_FILE", "/run/secrets/pw")
        ])
        .is_err());
        assert!(config(&[
            ("MEDIA_AUTH_USER", "me"),
            ("MEDIA_AUTH_PASSWORD_FILE", "/missing")
        ])
        .is_err());
    }

    #[test]
    fn defaults() {
        let c = config(&[]).unwrap();
        assert_eq!(c.bind, "127.0.0.1:8080");
        assert_eq!(c.workers, 8);
        assert_eq!(c.max_body_bytes, 64 * 1024 * 1024);
        assert!(c.auth.is_none());
        assert!(c.is_loopback_only());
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
