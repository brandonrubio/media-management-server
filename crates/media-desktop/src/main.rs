//! Media Inventory desktop app.
//!
//! Starts the server inside this process, listening only on 127.0.0.1 on a
//! random port, and shows its pages in a native window using the operating
//! system's own web view (WebView2 on Windows, WKWebView on macOS,
//! WebKitGTK on Linux). Screen readers therefore get exactly the same
//! accessible pages as in a browser.
//!
//! There is no JavaScript bridge: the window only loads the server's pages.
//! A random secret, passed once in the first address and then kept in an
//! HttpOnly cookie, stops other programs on the computer from using the
//! local server.

#![windows_subsystem = "windows"]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use media_core::store::Location;
use media_server::Config;
use serde::Deserialize;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::{NewWindowResponse, WebViewBuilder};

const APP_NAME: &str = "Media Inventory";

/// Optional settings in `desktop.json` in the app's configuration folder.
///
/// ```json
/// { "store": "https://media.example.com", "token_file": "/home/me/.media-token" }
/// ```
///
/// Without it, data is kept on this computer.
#[derive(Default, Deserialize)]
struct DesktopSettings {
    /// A data source: `sqlite:///path` or a Media Inventory server URL.
    store: Option<String>,
    /// A file holding the server's API token.
    token_file: Option<PathBuf>,
    /// `none`, `passthrough` or a cover generator URL.
    cover_generator: Option<String>,
}

enum UserEvent {
    Title(String),
}

fn env(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Per-user folder for the app's data, following each system's convention.
fn data_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        env("APPDATA").map(|d| d.join(APP_NAME))
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support").join(APP_NAME))
    } else {
        env("XDG_DATA_HOME")
            .or_else(|| env("HOME").map(|h| h.join(".local/share")))
            .map(|d| d.join("media-inventory"))
    }
}

fn downloads_dir() -> PathBuf {
    env("XDG_DOWNLOAD_DIR")
        .or_else(|| env("USERPROFILE").map(|h| h.join("Downloads")))
        .or_else(|| env("HOME").map(|h| h.join("Downloads")))
        .unwrap_or_else(std::env::temp_dir)
}

fn load_settings() -> Result<DesktopSettings, String> {
    let Some(dir) = media_cli_config_dir() else {
        return Ok(DesktopSettings::default());
    };
    let path = dir.join("desktop.json");
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(DesktopSettings::default()),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

/// The same configuration folder the `media` CLI uses.
fn media_cli_config_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))
    };
    base.map(|b| b.join("media-inventory"))
}

fn config() -> Result<Config, String> {
    let data = data_dir().ok_or("cannot find a folder for the app's data (HOME is not set)")?;
    let settings = load_settings()?;
    let mut config = Config::local(data);
    if let Some(store) = &settings.store {
        config.store = Location::parse(store)?;
    }
    if let Some(file) = &settings.token_file {
        let token =
            fs::read_to_string(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        config.store_token = Some(token.trim().to_owned());
    }
    if let Some(generator) = settings.cover_generator {
        config.cover_generator = generator;
    }
    config.launch_secret = Some(media_core::token::random_hex(32));
    Ok(config)
}

/// Opens a link to another site in the user's normal browser.
fn open_externally(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return;
    }
    let result = if cfg!(windows) {
        std::process::Command::new("explorer").arg(url).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    if let Err(e) = result {
        eprintln!("cannot open {url}: {e}");
    }
}

/// A file name in the downloads folder that does not overwrite anything.
fn unique_download_path(dir: &Path, suggested: &str) -> PathBuf {
    let name = Path::new(suggested)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .unwrap_or("media-inventory-download");
    let mut path = dir.join(name);
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) => (s.to_owned(), format!(".{e}")),
        None => (name.to_owned(), String::new()),
    };
    let mut n = 1;
    while path.exists() {
        path = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    path
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("media-desktop: {message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let config = config()?;
    let secret = config.launch_secret.clone().unwrap_or_default();
    let server = media_server::run(config)?;
    let origin = server.url();
    let start = format!("{origin}/?launch={secret}");

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title(APP_NAME)
        .with_inner_size(LogicalSize::new(1100.0, 800.0))
        .with_min_inner_size(LogicalSize::new(320.0, 400.0))
        .build(&event_loop)
        .map_err(|e| format!("cannot open a window: {e}"))?;

    let allowed = format!("{origin}/");
    let new_window_origin = allowed.clone();
    let downloads = downloads_dir();
    let builder = WebViewBuilder::new()
        .with_url(start)
        .with_devtools(cfg!(debug_assertions))
        .with_clipboard(true)
        // Stay on the local server; other sites open in the browser.
        .with_navigation_handler(move |url| {
            if url.starts_with(&allowed) || url == allowed.trim_end_matches('/') {
                true
            } else {
                open_externally(&url);
                false
            }
        })
        .with_new_window_req_handler(move |url, _features| {
            if !url.starts_with(&new_window_origin) {
                open_externally(&url);
            }
            NewWindowResponse::Deny
        })
        // Exports are saved to the downloads folder.
        .with_download_started_handler(move |url, path| {
            let suggested = path
                .file_name()
                .and_then(|n| n.to_str())
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    url.rsplit('/')
                        .next()
                        .unwrap_or("")
                        .split('?')
                        .next()
                        .unwrap_or("")
                        .to_owned()
                });
            *path = unique_download_path(&downloads, &suggested);
            eprintln!("saving download to {}", path.display());
            true
        })
        // The window title follows the page title, which screen readers announce.
        .with_document_title_changed_handler(move |title| {
            let _ = proxy.send_event(UserEvent::Title(title));
        });

    #[cfg(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let vbox = window
            .default_vbox()
            .ok_or("the window has no content area")?;
        builder.build_gtk(vbox)
    };
    #[cfg(not(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd"
    )))]
    let webview = builder.build(&window);
    let webview = webview.map_err(|e| format!("cannot start the web view: {e}"))?;

    let mut server = Some(server);
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        // Keep the web view alive as long as the loop runs.
        let _ = &webview;
        match event {
            Event::UserEvent(UserEvent::Title(title)) => {
                let title = title.trim();
                window.set_title(if title.is_empty() { APP_NAME } else { title });
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if let Some(server) = server.take() {
                    server.stop();
                }
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloads_never_overwrite() {
        let dir = std::env::temp_dir().join(format!("media-desktop-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let first = unique_download_path(&dir, "backup.tar");
        assert_eq!(first, dir.join("backup.tar"));
        fs::write(&first, b"x").unwrap();
        assert_eq!(
            unique_download_path(&dir, "backup.tar"),
            dir.join("backup (1).tar")
        );
        assert_eq!(
            unique_download_path(&dir, "../../etc/passwd"),
            dir.join("passwd")
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_web_links_open_externally() {
        // Non-web schemes are ignored rather than handed to the system.
        open_externally("file:///etc/passwd");
        open_externally("javascript:alert(1)");
    }
}
