//! `media-mcp`: a Model Context Protocol server over standard input and
//! output (JSON-RPC 2.0, one message per line). Logs go to standard error.

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use media_cli::SourceOptions;
use media_mcp::Server;

const USAGE: &str = "\
usage: media-mcp [--read-only] [--store LOCATION | --server URL] [--token-file FILE]

Runs a Model Context Protocol server on standard input and output, so AI
assistants can search and update your Media Inventory.

  --read-only        Offer only tools that read (recommended to start with)
  --store LOCATION   A local database, e.g. sqlite:///home/me/media.sqlite3
  --server URL       A Media Inventory server, e.g. https://media.example.com
  --token-file FILE  The server's API token (or set MEDIA_TOKEN)

Without --store or --server it uses MEDIA_STORE, MEDIA_SERVER, or the server
saved by `media login`. See docs/mcp.md.";

fn main() -> ExitCode {
    let mut options = SourceOptions::default();
    let mut read_only = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        let result = match arg.as_str() {
            "--read-only" => {
                read_only = true;
                Ok(())
            }
            "--store" => value("--store").map(|v| options.store = Some(v)),
            "--server" => value("--server").map(|v| options.server = Some(v)),
            "--token-file" => {
                value("--token-file").map(|v| options.token_file = Some(PathBuf::from(v)))
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--version" | "-V" => {
                println!("media-mcp {}", media_core::VERSION);
                return ExitCode::SUCCESS;
            }
            other => Err(format!("unknown option {other:?}")),
        };
        if let Err(message) = result {
            eprintln!("media-mcp: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    }

    let mut server = Server::new(options, read_only);
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = server.handle_line(&line)
            && writeln!(stdout, "{reply}")
                .and_then(|()| stdout.flush())
                .is_err()
        {
            break;
        }
    }
    ExitCode::SUCCESS
}
