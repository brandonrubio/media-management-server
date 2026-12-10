//! Media Inventory server: the web interface, the REST API and the admin
//! commands, as a library so the desktop app can embed it.

pub mod api;
pub mod app;
pub mod auth;
pub mod config;
pub mod http;
pub mod web;

use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

pub use app::App;
pub use config::Config;

/// A running server.
pub struct ServerHandle {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ServerHandle {
    /// The address the server listens on (useful with port 0).
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The base URL, e.g. `http://127.0.0.1:41234`.
    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// Stops accepting connections and waits for the accept loop to end.
    pub fn stop(mut self) {
        self.shutdown();
    }

    /// Blocks until the server stops (it normally never does).
    pub fn wait(mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }

    fn shutdown(&mut self) {
        self.stop.store(true, Ordering::Release);
        // Wake the blocking accept.
        let _ = TcpStream::connect(self.addr);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        if self.thread.is_some() {
            self.shutdown();
        }
    }
}

/// Opens the data source and starts serving on `config.bind` in a
/// background thread.
pub fn run(config: Config) -> Result<ServerHandle, String> {
    let config = Arc::new(config);
    std::fs::create_dir_all(&config.data_dir)
        .map_err(|e| format!("cannot create {}: {e}", config.data_dir.display()))?;
    // One store connection per worker thread.
    let mut states = Vec::with_capacity(config.workers);
    // Shared, so the lookup memory and Open Library's pace cover them all.
    let cover_lookup = app::cover_lookup(&config);
    for _ in 0..config.workers.max(1) {
        let mut state = App::open(Arc::clone(&config))?;
        state.cover_lookup.clone_from(&cover_lookup);
        states.push(state);
    }
    let listener = TcpListener::bind(&config.bind)
        .map_err(|e| format!("cannot listen on {}: {e}", config.bind))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let max_body = config.max_body_bytes;
    let thread = std::thread::Builder::new()
        .name("accept".into())
        .spawn(move || http::server::serve(listener, states, max_body, app::handle, &flag))
        .map_err(|e| e.to_string())?;
    Ok(ServerHandle {
        addr,
        stop,
        thread: Some(thread),
    })
}
