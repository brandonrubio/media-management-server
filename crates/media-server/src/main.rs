//! `media-server`: runs the server and its administration commands.
//!
//! Configuration comes from OS environment variables (`MEDIA_*`), with
//! secrets also accepted as files (`MEDIA_*_FILE`). See docs/self-hosting.md.

use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::process::ExitCode;
use std::time::Duration;

use media_core::archive;
use media_core::store::sqlite::SqliteStore;
use media_core::store::{self, Location, Scope, Settings, Store};
use media_core::token;
use media_server::Config;

const USAGE: &str = "\
usage: media-server [command]

Commands:
  serve                         Run the server (the default)
  healthcheck                   Exit 0 if the local server answers /health
  export [-o FILE]              Write everything as a portable archive (tar)
                                to FILE, or to standard output
  import FILE [--replace]       Import an archive; merges unless --replace
  migrate --to LOCATION [--replace] [--to-token-file FILE]
                                Copy all data from the configured store
                                (MEDIA_STORE) into another store
  token create NAME [--scope read|read_write]
                                Create an API token and print it once
  token list                    List API tokens
  token revoke ID               Revoke an API token
  sync [ID] [--import]          Sync with connected services (all, or one)
  help                          Show this help

Stores are written as sqlite:///path/media.sqlite3 or https://host (another
Media Inventory server, used through its API with a token).

Configuration is read from MEDIA_* environment variables; secrets may be
given as files with MEDIA_*_FILE. See docs/self-hosting.md.";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None | Some("serve") => serve(),
        Some("healthcheck") => healthcheck(),
        Some("export") => export(&args[1..]),
        Some("import") => import(&args[1..]),
        Some("migrate") => migrate(&args[1..]),
        Some("token") => token_command(&args[1..]),
        Some("sync") => sync(&args[1..]),
        Some("--help" | "-h" | "help") => {
            println!("{USAGE}");
            Ok(())
        }
        Some("--version" | "-V") => {
            println!("media-server {}", media_core::VERSION);
            Ok(())
        }
        Some(other) => Err(Failure::Usage(format!("unknown command {other:?}"))),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure::Usage(message)) => {
            eprintln!("error: {message}\n\n{USAGE}");
            ExitCode::from(2)
        }
        Err(Failure::Other(message)) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

enum Failure {
    Usage(String),
    Other(String),
}

impl<E: std::fmt::Display> From<E> for Failure {
    fn from(err: E) -> Self {
        Self::Other(err.to_string())
    }
}

type CmdResult = Result<(), Failure>;

fn usage(message: impl Into<String>) -> Failure {
    Failure::Usage(message.into())
}

/// Splits `args` into positional values and `--flag [value]` options.
struct Args<'a> {
    positional: Vec<&'a str>,
    options: Vec<(&'a str, Option<&'a str>)>,
}

impl<'a> Args<'a> {
    fn parse(args: &'a [String], with_value: &[&str], flags: &[&str]) -> Result<Self, Failure> {
        let mut positional = Vec::new();
        let mut options = Vec::new();
        let mut iter = args.iter();
        while let Some(arg) = iter.next() {
            if with_value.contains(&arg.as_str()) {
                let value = iter
                    .next()
                    .ok_or_else(|| usage(format!("{arg} needs a value")))?;
                options.push((arg.as_str(), Some(value.as_str())));
            } else if flags.contains(&arg.as_str()) {
                options.push((arg.as_str(), None));
            } else if arg.starts_with('-') && arg != "-" {
                return Err(usage(format!("unknown option {arg}")));
            } else {
                positional.push(arg.as_str());
            }
        }
        Ok(Self {
            positional,
            options,
        })
    }

    fn value(&self, name: &str) -> Option<&'a str> {
        self.options
            .iter()
            .find(|(n, _)| *n == name)
            .and_then(|(_, v)| *v)
    }

    fn flag(&self, name: &str) -> bool {
        self.options.iter().any(|(n, _)| *n == name)
    }
}

fn config() -> Result<Config, Failure> {
    Ok(Config::from_env()?)
}

fn open_store(config: &Config) -> Result<Box<dyn Store>, Failure> {
    if let Location::Sqlite(path) = &config.store
        && let Some(dir) = path.parent()
    {
        std::fs::create_dir_all(dir)?;
    }
    store::open(&config.store, config.store_token.as_deref())
        .map_err(|e| Failure::Other(format!("cannot open the data source: {e}")))
}

fn open_settings(config: &Config) -> Result<SqliteStore, Failure> {
    std::fs::create_dir_all(&config.data_dir)?;
    SqliteStore::open(&config.settings_path())
        .map_err(|e| Failure::Other(format!("cannot open the settings database: {e}")))
}

fn serve() -> CmdResult {
    let config = config()?;
    let warn_open = config.auth.is_none() && !config.is_loopback_only();
    let store = config.store.clone();
    let server = media_server::run(config)?;
    eprintln!(
        "Media Inventory listening on {} (data source: {store})",
        server.url()
    );
    if warn_open {
        eprintln!(
            "warning: no MEDIA_AUTH_USER and MEDIA_AUTH_PASSWORD set; anyone who can reach this address can use the app"
        );
    }
    server.wait();
    Ok(())
}

/// Exits successfully if the local server answers `/health`; used by Docker.
fn healthcheck() -> CmdResult {
    let config = config()?;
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
        Err(Failure::Other("server did not report healthy".into()))
    }
}

fn export(args: &[String]) -> CmdResult {
    let args = Args::parse(args, &["-o", "--out"], &[])?;
    if !args.positional.is_empty() {
        return Err(usage("export takes no arguments; use -o FILE"));
    }
    let config = config()?;
    let mut store = open_store(&config)?;
    let out = args
        .value("-o")
        .or_else(|| args.value("--out"))
        .filter(|o| *o != "-");
    let manifest = match out {
        Some(path) => {
            let mut file = BufWriter::new(File::create(path)?);
            let manifest = archive::export(store.as_mut(), &mut file)?;
            file.flush()?;
            manifest
        }
        None => {
            let stdout = io::stdout();
            let mut lock = stdout.lock();
            let manifest = archive::export(store.as_mut(), &mut lock)?;
            lock.flush()?;
            manifest
        }
    };
    eprintln!(
        "Exported {} works, {} copies, {} photos and {} covers.",
        manifest.works, manifest.copies, manifest.photos, manifest.covers
    );
    Ok(())
}

fn print_report(report: &archive::ImportReport) {
    eprintln!(
        "Imported {} works, {} copies, {} photos and {} covers.",
        report.works, report.copies, report.photos, report.covers
    );
    if report.missing_files > 0 {
        eprintln!(
            "warning: {} image files were missing from the archive",
            report.missing_files
        );
    }
}

fn import(args: &[String]) -> CmdResult {
    let args = Args::parse(args, &[], &["--replace", "--merge"])?;
    let [path] = args.positional.as_slice() else {
        return Err(usage(
            "import needs one archive file (or - for standard input)",
        ));
    };
    let config = config()?;
    let mut store = open_store(&config)?;
    let replace = args.flag("--replace");
    let report = if *path == "-" {
        store.import_archive(&mut io::stdin().lock(), replace)?
    } else {
        store.import_archive(&mut io::BufReader::new(File::open(path)?), replace)?
    };
    print_report(&report);
    Ok(())
}

fn migrate(args: &[String]) -> CmdResult {
    let args = Args::parse(args, &["--to", "--to-token-file"], &["--replace"])?;
    if !args.positional.is_empty() {
        return Err(usage("migrate takes --to LOCATION"));
    }
    let target = args
        .value("--to")
        .ok_or_else(|| usage("migrate needs --to LOCATION"))?;
    let target = Location::parse(target).map_err(usage)?;
    let token = match args.value("--to-token-file") {
        Some(path) => Some(std::fs::read_to_string(path)?.trim().to_owned()),
        None => None,
    };
    let config = config()?;
    let mut from = open_store(&config)?;
    if let Location::Sqlite(path) = &target
        && let Some(dir) = path.parent()
    {
        std::fs::create_dir_all(dir)?;
    }
    let mut to = store::open(&target, token.as_deref())?;
    eprintln!("Copying from {} to {} ...", from.describe(), to.describe());
    let report = archive::migrate(from.as_mut(), to.as_mut(), args.flag("--replace"))?;
    print_report(&report);
    Ok(())
}

fn token_command(args: &[String]) -> CmdResult {
    let parsed = Args::parse(args, &["--scope"], &[])?;
    let config = config()?;
    let mut settings = open_settings(&config)?;
    match parsed.positional.as_slice() {
        ["create", name] => {
            let scope = match parsed.value("--scope") {
                None => Scope::Read,
                Some(raw) => {
                    Scope::from_key(raw).ok_or_else(|| usage("--scope is read or read_write"))?
                }
            };
            let secret = token::new_token();
            let created = settings.create_token(name, scope, &token::hash_token(&secret))?;
            eprintln!(
                "Created token {} ({}, {}). It is shown only once:",
                created.id,
                created.name,
                scope.label()
            );
            println!("{secret}");
            Ok(())
        }
        ["list"] => {
            let tokens = settings.list_tokens()?;
            if tokens.is_empty() {
                println!("No API tokens.");
            }
            for t in tokens {
                println!(
                    "{}\t{}\t{}\tcreated {}\tlast used {}",
                    t.id,
                    t.name,
                    t.scope.key(),
                    t.created_at,
                    t.last_used_at.as_deref().unwrap_or("never")
                );
            }
            Ok(())
        }
        ["revoke", id] => {
            let id: i64 = id
                .parse()
                .map_err(|_| usage("token revoke needs a numeric ID"))?;
            settings.revoke_token(id)?;
            eprintln!("Revoked token {id}.");
            Ok(())
        }
        _ => Err(usage(
            "use token create NAME, token list or token revoke ID",
        )),
    }
}

#[cfg(feature = "net")]
fn sync(args: &[String]) -> CmdResult {
    let args = Args::parse(args, &[], &["--import"])?;
    let config = config()?;
    let mut settings = open_settings(&config)?;
    let mut store = open_store(&config)?;
    let all = settings.list_integrations()?;
    let chosen: Vec<_> = match args.positional.as_slice() {
        [] => all,
        [id] => {
            let id: i64 = id
                .parse()
                .map_err(|_| usage("sync takes a numeric integration ID"))?;
            vec![
                all.into_iter()
                    .find(|c| c.id == id)
                    .ok_or("no integration with that ID")?,
            ]
        }
        _ => return Err(usage("sync takes at most one integration ID")),
    };
    if chosen.is_empty() {
        eprintln!("No connected services. Add one in Settings.");
    }
    let mut failed = false;
    for config in chosen {
        match media_core::integrations::sync(store.as_mut(), &config, args.flag("--import")) {
            Ok(report) => {
                let summary = report.summary();
                settings.record_sync(config.id, &summary)?;
                println!("{}: {summary}", config.name);
            }
            Err(err) => {
                settings.record_sync(config.id, &format!("failed: {err}"))?;
                eprintln!("{}: sync failed: {err}", config.name);
                failed = true;
            }
        }
    }
    if failed {
        Err(Failure::Other("some syncs failed".into()))
    } else {
        Ok(())
    }
}

#[cfg(not(feature = "net"))]
fn sync(_args: &[String]) -> CmdResult {
    Err(Failure::Other("this build has no network features".into()))
}
