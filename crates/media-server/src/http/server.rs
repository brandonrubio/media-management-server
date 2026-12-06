//! A fixed-size worker pool that accepts connections and dispatches requests.

use std::io::{self, BufReader, Read};
use std::net::{TcpListener, TcpStream};
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use super::{Method, ReadError, Request, Response};

/// How long a single socket read or write may block. Generous, because phones
/// on slow connections upload multi-megabyte photos.
const SOCKET_TIMEOUT: Duration = Duration::from_secs(60);

/// Accepts connections until `stop` is set, handing each to one of the
/// workers. Whoever sets `stop` must then connect once to wake the loop.
///
/// Every worker owns one `state` value (e.g. a database connection), so the
/// number of states is the number of concurrent requests served.
pub fn serve<S, H>(
    listener: TcpListener,
    states: Vec<S>,
    max_body: usize,
    handler: H,
    stop: &AtomicBool,
) where
    S: Send + 'static,
    H: Fn(&mut S, &Request) -> Response + Send + Sync + 'static,
{
    assert!(!states.is_empty(), "at least one worker is required");
    let handler = Arc::new(handler);
    // A bounded queue applies back-pressure instead of buffering unbounded sockets.
    let (sender, receiver) = mpsc::sync_channel::<TcpStream>(states.len() * 4);
    let receiver = Arc::new(Mutex::new(receiver));

    for (index, mut state) in states.into_iter().enumerate() {
        let receiver = Arc::clone(&receiver);
        let handler = Arc::clone(&handler);
        thread::Builder::new()
            .name(format!("worker-{index}"))
            .spawn(move || {
                loop {
                    let next = receiver
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .recv();
                    let Ok(stream) = next else { return };
                    handle_connection(stream, &mut state, &*handler, max_body);
                }
            })
            .expect("failed to spawn worker thread");
    }

    for stream in listener.incoming() {
        if stop.load(Ordering::Acquire) {
            return;
        }
        match stream {
            Ok(stream) => {
                if sender.send(stream).is_err() {
                    return;
                }
            }
            Err(err) => eprintln!("accept failed: {err}"),
        }
    }
}

fn handle_connection<S, H>(stream: TcpStream, state: &mut S, handler: &H, max_body: usize)
where
    H: Fn(&mut S, &Request) -> Response,
{
    let started = Instant::now();
    // Best effort: a socket without timeouts still works.
    let _ = stream.set_read_timeout(Some(SOCKET_TIMEOUT));
    let _ = stream.set_write_timeout(Some(SOCKET_TIMEOUT));
    let Ok(read_half) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(read_half);
    let mut writer = stream;

    let (response, include_body, summary) = match super::read_request(&mut reader, max_body) {
        Ok(request) => {
            let response = panic::catch_unwind(AssertUnwindSafe(|| handler(state, &request)))
                .unwrap_or_else(|_| {
                    eprintln!("handler panicked on {} {}", request.method, request.path);
                    error_page(500, "Something went wrong on the server.")
                });
            let summary = format!("{} {}", request.method, request.path);
            (response, request.method != Method::Head, summary)
        }
        Err(ReadError::Closed) => return,
        Err(ReadError::Io(err)) => {
            // Idle browser pre-connections time out routinely; only log real errors.
            if !matches!(
                err.kind(),
                io::ErrorKind::WouldBlock
                    | io::ErrorKind::TimedOut
                    | io::ErrorKind::ConnectionReset
            ) {
                eprintln!("read failed: {err}");
            }
            return;
        }
        Err(ReadError::Invalid(err)) => (error_page(err.status, err.message), true, "-".into()),
        Err(ReadError::BodyTooLarge { declared }) => {
            // Read (and discard) a moderately oversized body so the browser
            // sees our response instead of a connection reset.
            if declared <= (max_body as u64).saturating_mul(4) {
                let _ = io::copy(&mut (&mut reader).take(declared), &mut io::sink());
            }
            let message = format!(
                "The upload is too large. The limit is {} MB per submission.",
                max_body / (1024 * 1024)
            );
            (error_page(413, &message), true, "-".into())
        }
    };

    if let Err(err) = response.write_to(&mut writer, include_body) {
        eprintln!("{summary}: failed to write response: {err}");
    }
    eprintln!(
        "{summary} -> {} ({} ms)",
        response.status,
        started.elapsed().as_millis()
    );
}

/// A minimal, accessible error page for failures before routing.
fn error_page(status: u16, message: &str) -> Response {
    let title = match status {
        413 => "Upload too large",
        500 => "Server error",
        _ => "Bad request",
    };
    Response::html(
        status,
        format!(
            "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
             <title>{title}</title>\n</head>\n<body>\n<main>\n<h1>{title}</h1>\n\
             <p>{message}</p>\n<p><a href=\"/\">Back to inventory</a></p>\n</main>\n</body>\n</html>\n"
        ),
    )
}
