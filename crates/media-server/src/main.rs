//! Media Inventory: a self-hosted catalogue of books, graphic novels, films
//! and video games, with typo-tolerant search and photo uploads.

mod auth;
mod config;
mod db;
mod handlers;
mod http;
mod model;
mod photos;
mod search;
mod views;

use std::error::Error;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use config::Config;
use handlers::App;

fn main() -> ExitCode {
    let result = match std::env::args().nth(1).as_deref() {
        None | Some("serve") => serve(),
        Some("healthcheck") => healthcheck(),
        Some("--help" | "-h" | "help") => {
            println!(
                "usage: media-server [serve | healthcheck]\nConfiguration is read from MEDIA_* environment variables; see README.md."
            );
            Ok(())
        }
        Some(other) => Err(format!("unknown command {other:?}; try --help").into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn serve() -> Result<(), Box<dyn Error>> {
    let config = Arc::new(Config::from_env()?);
    fs::create_dir_all(config.photos_dir())
        .map_err(|e| format!("cannot create {}: {e}", config.photos_dir().display()))?;

    let db_path = config.database_path();
    let mut conn =
        db::open(&db_path).map_err(|e| format!("cannot open {}: {e}", db_path.display()))?;
    db::migrate(&mut conn)?;

    // One database connection per worker thread.
    let mut states = vec![App::new(conn, Arc::clone(&config))];
    for _ in 1..config.workers {
        states.push(App::new(db::open(&db_path)?, Arc::clone(&config)));
    }

    let listener = TcpListener::bind(&config.bind)
        .map_err(|e| format!("cannot listen on {}: {e}", config.bind))?;
    eprintln!(
        "Media Inventory listening on http://{} (data in {})",
        listener.local_addr()?,
        config.data_dir.display()
    );
    if config.auth.is_none() && !config.is_loopback_only() {
        eprintln!(
            "warning: no MEDIA_AUTH_USER/MEDIA_AUTH_PASSWORD set; anyone who can reach this address can use the app"
        );
    }

    let max_body = config.max_body_bytes;
    http::server::serve(listener, states, max_body, handlers::handle);
    Ok(())
}

/// Exits successfully if the local server answers `/health`; used by Docker.
fn healthcheck() -> Result<(), Box<dyn Error>> {
    let config = Config::from_env()?;
    let port = config.bind.rsplit(':').next().unwrap_or("8080");
    let addr = format!("127.0.0.1:{port}")
        .to_socket_addrs()?
        .next()
        .ok_or("no address")?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.write_all(b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
    let mut response = String::new();
    stream.read_to_string(&mut response)?;
    if response.starts_with("HTTP/1.1 200 ") {
        Ok(())
    } else {
        Err("server did not report healthy".into())
    }
}
