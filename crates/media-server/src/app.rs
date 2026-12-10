//! Per-worker state, authentication, and the top-level request pipeline.

use std::sync::Arc;

use media_core::autofill::Autofill;
use media_core::cover_lookup::CoverLookup;
use media_core::covers::CoverGenerator;
use media_core::store::sqlite::SqliteStore;
use media_core::store::{Scope, Settings, Store, StoreError};
use media_core::token;

use crate::config::Config;
use crate::http::{HttpError, Method, Request, Response};
use crate::web::html;

/// Name of the cookie the desktop app's launch secret is kept in.
pub const LAUNCH_COOKIE: &str = "media_launch";

/// State owned by one worker thread.
pub struct App {
    pub store: Box<dyn Store>,
    /// Local database for API tokens and integrations.
    pub settings: SqliteStore,
    pub config: Arc<Config>,
    pub covers: Option<Arc<dyn CoverGenerator>>,
    /// Photo autofill for the add form; `None` hides it.
    pub autofill: Option<Arc<Autofill>>,
    /// Finds official cover art online; `None` when turned off.
    pub cover_lookup: Option<Arc<dyn CoverLookup>>,
}

impl App {
    /// Opens the configured store and the local settings database.
    pub fn open(config: Arc<Config>) -> Result<Self, String> {
        let store = media_core::store::open(&config.store, config.store_token.as_deref())
            .map_err(|e| format!("cannot open the data source: {e}"))?;
        let settings = SqliteStore::open(&config.settings_path())
            .map_err(|e| format!("cannot open the settings database: {e}"))?;
        let covers = media_core::covers::from_setting(
            &config.cover_generator,
            config.cover_generator_token.clone(),
        )?;
        let autofill = media_core::autofill::from_setting(
            &config.autofill,
            config.autofill_token.clone(),
            &config.autofill_model,
            config.autofill_book_lookup,
        )?;
        let cover_lookup = cover_lookup(&config);
        Ok(Self {
            store,
            settings,
            config,
            covers,
            autofill,
            cover_lookup,
        })
    }

    /// Builds state from parts (tests and the desktop app).
    pub fn new(
        store: Box<dyn Store>,
        settings: SqliteStore,
        config: Arc<Config>,
        covers: Option<Arc<dyn CoverGenerator>>,
        autofill: Option<Arc<Autofill>>,
    ) -> Self {
        Self {
            store,
            settings,
            config,
            covers,
            autofill,
            cover_lookup: None,
        }
    }
}

/// The online cover lookup the config asks for. Build it once and give it
/// to every worker, so they share its memory and request pace.
pub fn cover_lookup(config: &Config) -> Option<Arc<dyn CoverLookup>> {
    config
        .cover_lookup
        .then(|| media_core::cover_lookup::online(config.tmdb_token.clone()))
        .flatten()
}

/// What the caller may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
}

enum Denied {
    /// Bad or missing Basic credentials.
    Basic,
    /// An unknown or revoked bearer token.
    Token,
    /// Desktop mode, without the launch cookie.
    Launch,
}

fn authenticate(app: &mut App, req: &Request) -> Result<Access, Denied> {
    let authorization = req.header("authorization").unwrap_or("").trim();
    if let Some((scheme, value)) = authorization.split_once(' ')
        && scheme.eq_ignore_ascii_case("bearer")
    {
        return match app.settings.use_token(&token::hash_token(value)) {
            Ok(Some(t)) => Ok(match t.scope {
                Scope::Read => Access::Read,
                Scope::ReadWrite => Access::Write,
            }),
            Ok(None) => Err(Denied::Token),
            Err(err) => {
                eprintln!("token lookup failed: {err}");
                Err(Denied::Token)
            }
        };
    }
    if let Some(secret) = &app.config.launch_secret {
        let ok = req
            .cookie(LAUNCH_COOKIE)
            .is_some_and(|c| token::constant_time_eq(c.as_bytes(), secret.as_bytes()));
        if !ok {
            return Err(Denied::Launch);
        }
    }
    if let Some(credentials) = &app.config.auth
        && !credentials.verify(req.header("authorization"))
    {
        return Err(Denied::Basic);
    }
    Ok(Access::Write)
}

pub fn is_api(req: &Request) -> bool {
    req.path == "/api/v1" || req.path.starts_with("/api/v1/")
}

/// Entry point for every request.
pub fn handle(app: &mut App, req: &Request) -> Response {
    crate::http::cache::finish(req, respond(app, req))
}

fn respond(app: &mut App, req: &Request) -> Response {
    if req.path == "/health" {
        return Response::text(200, "ok");
    }
    let api = is_api(req);
    let origin = req.header("origin");
    let cors_origin = origin.filter(|o| {
        app.config
            .cors_origins
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(o))
    });

    // CORS preflight for allowed origins (browsers send no credentials here).
    if api && req.method == Method::Options {
        let response = Response::new(204);
        return match cors_origin {
            Some(o) => with_cors(response, o).with_header("Access-Control-Max-Age", "600"),
            None => response,
        };
    }

    // Desktop app: the first page load carries the launch secret once.
    if let (Some(secret), Some(given)) = (&app.config.launch_secret, req.query_param("launch"))
        && token::constant_time_eq(given.as_bytes(), secret.as_bytes())
    {
        return Response::see_other("/").with_header(
            "Set-Cookie",
            format!("{LAUNCH_COOKIE}={secret}; HttpOnly; SameSite=Strict; Path=/"),
        );
    }

    let access = match authenticate(app, req) {
        Ok(access) => access,
        Err(denied) => return denied_response(api, &denied),
    };

    // Reject cross-site requests (CSRF). Browsers always send Origin on
    // POST; requests without one (curl, apps) carry their own credentials.
    let unsafe_method = !matches!(req.method, Method::Get | Method::Head | Method::Options);
    if unsafe_method && !is_same_origin(req) && cors_origin.is_none() {
        return if api {
            Response::problem(
                403,
                "Cross-site request blocked",
                "This origin is not allowed to change data. Add it to MEDIA_CORS_ORIGINS.",
                serde_json::Value::Null,
            )
        } else {
            Response::html(
                403,
                html::error_page(
                    "Request blocked",
                    "Forms can only be submitted from this site.",
                ),
            )
        };
    }

    if unsafe_method && access == Access::Read {
        return if api {
            Response::problem(
                403,
                "Read-only token",
                "This API token can only read. Create a read and write token to make changes.",
                serde_json::Value::Null,
            )
        } else {
            Response::html(
                403,
                html::error_page("Read only", "You can only look, not change anything."),
            )
        };
    }

    let response = if api {
        crate::api::route(app, req, access)
    } else {
        crate::web::route(app, req)
    };
    match (api, cors_origin) {
        (true, Some(o)) => with_cors(response, o),
        _ => response,
    }
}

fn with_cors(response: Response, origin: &str) -> Response {
    response
        .with_header("Access-Control-Allow-Origin", origin.to_owned())
        .with_header("Vary", "Origin")
        .with_header(
            "Access-Control-Allow-Headers",
            "Authorization, Content-Type, If-Match",
        )
        .with_header(
            "Access-Control-Allow-Methods",
            "GET, POST, PUT, PATCH, DELETE, OPTIONS",
        )
        .with_header("Access-Control-Expose-Headers", "ETag, Location")
}

fn denied_response(api: bool, denied: &Denied) -> Response {
    let (title, detail) = match denied {
        Denied::Token => ("Invalid token", "The API token is unknown or was revoked."),
        Denied::Basic => (
            "Sign-in required",
            "Enter the username and password set for this server.",
        ),
        Denied::Launch => (
            "Open the app",
            "This server belongs to the Media Inventory desktop app. Open it from there.",
        ),
    };
    let response = if api {
        Response::problem(401, title, detail, serde_json::Value::Null)
    } else {
        Response::html(401, html::error_page(title, detail))
    };
    match denied {
        Denied::Basic => response.with_header(
            "WWW-Authenticate",
            "Basic realm=\"Media Inventory\", charset=\"UTF-8\"",
        ),
        Denied::Token if api => response.with_header("WWW-Authenticate", "Bearer"),
        _ => response,
    }
}

fn is_same_origin(req: &Request) -> bool {
    let Some(host) = req.header("host") else {
        return false;
    };
    let Some(source) = req.header("origin").or_else(|| req.header("referer")) else {
        return true;
    };
    source
        .split_once("://")
        .and_then(|(_, rest)| rest.split(['/', '?', '#']).next())
        .is_some_and(|authority| authority.eq_ignore_ascii_case(host))
}

/// Failures while handling a request.
#[derive(Debug)]
pub enum AppError {
    NotFound,
    Http(HttpError),
    Store(StoreError),
}

impl From<HttpError> for AppError {
    fn from(err: HttpError) -> Self {
        Self::Http(err)
    }
}

impl From<StoreError> for AppError {
    fn from(err: StoreError) -> Self {
        match err {
            StoreError::NotFound => Self::NotFound,
            other => Self::Store(other),
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        Self::Store(StoreError::from(err))
    }
}

pub type AppResult<T> = Result<T, AppError>;

/// Parses a positive id from a URL segment.
pub fn parse_id(raw: &str) -> AppResult<i64> {
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or(AppError::NotFound)
}
