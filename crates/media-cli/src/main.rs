//! `media`: use a Media Inventory from the command line, on a local
//! database or on a server.

use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use media_cli::source::{self, Login, Source, SourceOptions};
use media_cli::{exit, ops, text};
use media_core::model::{Category, CoverStatus, Draft, Format};
use media_core::query::{Ownership, Sort, WorkQuery};
use media_core::store::StoreError;
use serde::Serialize;
use serde_json::Value;

const USAGE: &str = "\
usage: media [options] command [arguments]

Finding things
  media search TEXT [filters]        Search titles (typos are fine)
  media list [filters]               List titles
  media show ID                      Everything about one title
  media facets [--category C]        Counts by format, platform, store, genre
  media categories [CATEGORY]        Categories, formats and their fields

  Filters: --category film_tv|book|graphic_novel|video_game|other
           --format F  --platform P  --storefront S  --genre G
           --ownership physical|digital  --captions  --audio-description
           --sort relevance|title|newest|year  --limit N

Changing things
  media add CATEGORY TITLE [--format F] [--year Y] [--creator NAME]...
            [--genre G]... [--platform P] [--storefront S] [--field KEY=VALUE]...
                                     Add a title, with a first copy if --format
  media edit work ID --field KEY=VALUE...   Change a title's fields
  media edit copy ID --field KEY=VALUE...   Change a copy's fields
  media copy add WORK-ID --format F [--field KEY=VALUE]...
                                     Add another copy or format of a title
  media rm work ID [--yes]           Delete a title with its copies
  media rm copy ID [--yes]           Delete one copy
  media photo add COPY-ID FILE... [--alt TEXT]
  media photo describe PHOTO-ID TEXT Set a photo's description
  media cover generate PHOTO-ID      Make a cover from a photo (for review)
  media cover accept ID | media cover reject ID

Your data
  media export [-o FILE]             Everything as a portable archive (tar)
  media export --csv --category C [-o FILE]
  media import FILE [--replace]      Import an archive (merges by default)
  media integrations list | media integrations sync [ID] [--import]

Connecting
  media login URL [--token-file FILE]  Save a server and API token
  media logout                       Forget the saved server
  media status                       Data source, version and counts

Options
  --store LOCATION     Use a local database, e.g. sqlite:///home/me/media.sqlite3
  --server URL         Use a server, e.g. https://media.example.com
  --token-file FILE    Read the API token from FILE (or set MEDIA_TOKEN)
  --json               Machine-readable output
  --version N          With edit: the version you read; refused if it changed since

Exit codes: 0 done, 1 error, 2 usage, 3 not found, 4 invalid data.
Run `media help COMMAND` for one command. See docs/cli.md.";

const VALUE_OPTIONS: &[&str] = &[
    "--store",
    "--server",
    "--token-file",
    "--category",
    "--format",
    "--platform",
    "--storefront",
    "--genre",
    "--ownership",
    "--sort",
    "--limit",
    "--year",
    "--creator",
    "--field",
    "--alt",
    "--version",
    "-o",
    "--out",
];
const FLAGS: &[&str] = &[
    "--json",
    "--yes",
    "-y",
    "--replace",
    "--merge",
    "--csv",
    "--captions",
    "--audio-description",
    "--import",
    "--help",
    "-h",
];

struct Args {
    positional: Vec<String>,
    options: Vec<(String, Option<String>)>,
}

impl Args {
    fn parse(raw: Vec<String>) -> Result<Self, Failure> {
        let mut positional = Vec::new();
        let mut options = Vec::new();
        let mut iter = raw.into_iter();
        let mut only_positional = false;
        while let Some(arg) = iter.next() {
            if only_positional {
                positional.push(arg);
            } else if arg == "--" {
                only_positional = true;
            } else if let Some((name, value)) = arg
                .split_once('=')
                .filter(|(n, _)| n.starts_with("--") && VALUE_OPTIONS.contains(n))
            {
                options.push((name.to_owned(), Some(value.to_owned())));
            } else if VALUE_OPTIONS.contains(&arg.as_str()) {
                let value = iter
                    .next()
                    .ok_or_else(|| usage(format!("{arg} needs a value")))?;
                options.push((arg, Some(value)));
            } else if FLAGS.contains(&arg.as_str()) {
                options.push((arg, None));
            } else if arg.starts_with('-') && arg.len() > 1 {
                return Err(usage(format!("unknown option {arg}")));
            } else {
                positional.push(arg);
            }
        }
        Ok(Self {
            positional,
            options,
        })
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.options
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.as_deref())
    }

    fn values(&self, name: &str) -> Vec<&str> {
        self.options
            .iter()
            .filter(|(n, _)| n == name)
            .filter_map(|(_, v)| v.as_deref())
            .collect()
    }

    fn flag(&self, name: &str) -> bool {
        self.options.iter().any(|(n, _)| n == name)
    }

    fn pos(&self, i: usize) -> Option<&str> {
        self.positional.get(i).map(String::as_str)
    }
}

enum Failure {
    Usage(String),
    Store(StoreError),
    Other(String),
}

impl From<StoreError> for Failure {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

impl From<io::Error> for Failure {
    fn from(e: io::Error) -> Self {
        Self::Other(e.to_string())
    }
}

fn usage(message: impl Into<String>) -> Failure {
    Failure::Usage(message.into())
}

type CmdResult = Result<(), Failure>;

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    if matches!(raw.first().map(String::as_str), Some("--version" | "-V")) {
        println!("media {}", media_core::VERSION);
        return ExitCode::SUCCESS;
    }
    let result = Args::parse(raw).and_then(|args| run(&args));
    let code = match result {
        Ok(()) => exit::OK,
        Err(Failure::Usage(message)) => {
            eprintln!("media: {message}\nRun `media help` for usage.");
            exit::USAGE
        }
        Err(Failure::Store(err)) => {
            let code = match err {
                StoreError::NotFound => exit::NOT_FOUND,
                StoreError::Invalid(_) => exit::INVALID,
                _ => exit::ERROR,
            };
            eprintln!("media: {}", text::error(&err).replace('\n', "\nmedia: "));
            code
        }
        Err(Failure::Other(message)) => {
            eprintln!("media: {message}");
            exit::ERROR
        }
    };
    ExitCode::from(code)
}

fn run(args: &Args) -> CmdResult {
    let command = args.pos(0).unwrap_or("help");
    if args.flag("--help") || args.flag("-h") {
        return help(Some(command));
    }
    match command {
        "help" => help(args.pos(1)),
        "login" => login(args),
        "logout" => {
            let removed = source::remove_login().map_err(Failure::Other)?;
            println!(
                "{}",
                if removed {
                    "Logged out."
                } else {
                    "No saved login."
                }
            );
            Ok(())
        }
        "categories" => categories(args),
        _ => {
            let mut src = open(args)?;
            run_with_source(command, args, &mut src)
        }
    }
}

fn open(args: &Args) -> Result<Source, Failure> {
    let options = SourceOptions {
        store: args.value("--store").map(str::to_owned),
        server: args.value("--server").map(str::to_owned),
        token_file: args.value("--token-file").map(PathBuf::from),
    };
    Source::open(&options).map_err(|e| {
        if e == source::NO_SOURCE {
            usage(e)
        } else {
            Failure::Other(e)
        }
    })
}

fn run_with_source(command: &str, args: &Args, src: &mut Source) -> CmdResult {
    let sub = args.pos(1);
    match (command, sub) {
        ("status", _) => status(args, src),
        ("search", _) => search(args, src, true),
        ("list", _) => search(args, src, false),
        ("show", _) => {
            let work = ops::show(src, id_at(args, 1, "show ID")?)?;
            output(args, &work, || text::work_details(&work))
        }
        ("facets", _) => {
            let category = category_option(args)?;
            let facets = ops::facets(src, category)?;
            output(args, &facets, || {
                let mut out = format!("Titles: {}\n", facets.total);
                for (label, list) in [
                    (
                        "Formats",
                        facets
                            .formats
                            .iter()
                            .map(|c| (c.label.clone(), c.count))
                            .collect::<Vec<_>>(),
                    ),
                    (
                        "Platforms",
                        facets
                            .platforms
                            .iter()
                            .map(|c| (c.label.clone(), c.count))
                            .collect(),
                    ),
                    (
                        "Stores",
                        facets
                            .storefronts
                            .iter()
                            .map(|c| (c.label.clone(), c.count))
                            .collect(),
                    ),
                    (
                        "Genres",
                        facets
                            .genres
                            .iter()
                            .map(|c| (c.label.clone(), c.count))
                            .collect(),
                    ),
                ] {
                    let used: Vec<String> = list
                        .into_iter()
                        .filter(|(_, n)| *n > 0)
                        .map(|(l, n)| format!("{l} {n}"))
                        .collect();
                    if !used.is_empty() {
                        out.push_str(&format!("{label}: {}\n", used.join(", ")));
                    }
                }
                out
            })
        }
        ("add", _) => add(args, src),
        ("edit", Some("work")) => {
            let id = id_at(args, 2, "edit work ID")?;
            let changes = fields(args, true)?;
            let work = ops::update_work(src, id, &changes, version(args)?)?;
            output(args, &work, || {
                format!("Saved.\n{}", text::work_line(&work))
            })
        }
        ("edit", Some("copy")) => {
            let id = id_at(args, 2, "edit copy ID")?;
            let changes = fields(args, false)?;
            let copy = ops::update_copy(src, id, &changes, version(args)?)?;
            output(args, &copy, || format!("Saved copy {}.", copy.id))
        }
        ("copy", Some("add")) => {
            let work_id = id_at(args, 2, "copy add WORK-ID")?;
            let draft = fields(args, false)?;
            let copy = ops::add_copy(src, work_id, &draft)?;
            output(args, &copy, || {
                format!("Added copy {} to title {work_id}.", copy.id)
            })
        }
        ("rm", Some(kind @ ("work" | "copy"))) => {
            let id = id_at(args, 2, "rm work|copy ID")?;
            confirm(args, &format!("Delete {kind} {id}"))?;
            if kind == "work" {
                let work = ops::delete_work(src, id)?;
                output(args, &work, || {
                    format!("Deleted “{}”.", work.display_title())
                })
            } else {
                let copy = ops::delete_copy(src, id)?;
                output(args, &copy, || format!("Deleted copy {}.", copy.id))
            }
        }
        ("photo", Some("add")) => {
            let copy_id = id_at(args, 2, "photo add COPY-ID FILE...")?;
            let files = &args.positional[3..];
            if files.is_empty() {
                return Err(usage("photo add needs at least one image file"));
            }
            let mut photos = Vec::new();
            for file in files {
                photos.push(ops::add_photo(
                    src,
                    copy_id,
                    Path::new(file),
                    args.value("--alt"),
                )?);
            }
            output(args, &photos, || {
                photos
                    .iter()
                    .map(|p| format!("Added photo {}.", p.id))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        }
        ("photo", Some("describe")) => {
            let id = id_at(args, 2, "photo describe PHOTO-ID TEXT")?;
            let text = args.positional[3..].join(" ");
            let photo = ops::set_photo_alt(src, id, Some(text.trim()).filter(|t| !t.is_empty()))?;
            output(args, &photo, || {
                format!("Saved the description of photo {}.", photo.id)
            })
        }
        ("cover", Some("generate")) => {
            let cover = ops::generate_cover(src, id_at(args, 2, "cover generate PHOTO-ID")?)?;
            output(args, &cover, || {
                format!(
                    "Made cover {}. Review it, then run `media cover accept {}` or `media cover reject {}`.",
                    cover.id, cover.id, cover.id
                )
            })
        }
        ("cover", Some(action @ ("accept" | "reject"))) => {
            let status = if action == "accept" {
                CoverStatus::Accepted
            } else {
                CoverStatus::Rejected
            };
            let cover =
                ops::set_cover_status(src, id_at(args, 2, "cover accept|reject ID")?, status)?;
            output(args, &cover, || {
                format!("Cover {} {}.", cover.id, cover.status.key())
            })
        }
        ("export", _) => export(args, src),
        ("import", _) => {
            let file = args
                .pos(1)
                .ok_or_else(|| usage("import needs an archive file"))?;
            let report = ops::import_archive(src, Path::new(file), args.flag("--replace"))?;
            output(args, &report, || {
                format!(
                    "Imported {}, {}, {} and {}.",
                    text::count(report.works, "title", "titles"),
                    text::count(report.copies, "copy", "copies"),
                    text::count(report.photos, "photo", "photos"),
                    text::count(report.covers, "cover", "covers")
                )
            })
        }
        ("integrations", Some("list") | None) => {
            let list = ops::list_integrations(src)?;
            output(args, &list, || {
                let items = list["items"].as_array().cloned().unwrap_or_default();
                if items.is_empty() {
                    return "No connected services.".into();
                }
                items
                    .iter()
                    .map(|i| {
                        format!(
                            "{}  {} ({}). Last sync: {}",
                            i["id"],
                            i["name"].as_str().unwrap_or(""),
                            i["kind"].as_str().unwrap_or(""),
                            i["last_sync_status"].as_str().unwrap_or("never")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        }
        ("integrations", Some("sync")) => {
            let id = id_at(args, 2, "integrations sync ID")?;
            let report = ops::sync_integration(src, id, args.flag("--import"))?;
            output(args, &report, || {
                format!(
                    "Found {}, linked {} new, {} already linked, imported {}.",
                    report["found"],
                    report["newly_linked"],
                    report["already_linked"],
                    report["imported"]
                )
            })
        }
        _ => Err(usage(format!(
            "unknown command {:?}",
            [Some(command), sub]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ")
        ))),
    }
}

fn help(command: Option<&str>) -> CmdResult {
    match command {
        None | Some("help") => println!("{USAGE}"),
        Some(cmd) => {
            let prefix = format!("  media {cmd}");
            let lines: Vec<&str> = USAGE
                .lines()
                .skip_while(|l| !l.starts_with(&prefix))
                .take_while(|l| {
                    l.starts_with(&prefix)
                        || l.starts_with("            ")
                        || l.starts_with("                    ")
                })
                .collect();
            if lines.is_empty() {
                return Err(usage(format!("no help for {cmd:?}")));
            }
            println!("{}", lines.join("\n"));
        }
    }
    Ok(())
}

/// Prints JSON with --json, otherwise the plain text.
fn output<T: Serialize>(args: &Args, value: &T, plain: impl FnOnce() -> String) -> CmdResult {
    if args.flag("--json") {
        let json =
            serde_json::to_string_pretty(value).map_err(|e| Failure::Other(e.to_string()))?;
        println!("{json}");
    } else {
        let text = plain();
        println!("{}", text.trim_end());
    }
    Ok(())
}

fn id_at(args: &Args, index: usize, form: &str) -> Result<i64, Failure> {
    let raw = args
        .pos(index)
        .ok_or_else(|| usage(format!("use: media {form}")))?;
    raw.parse()
        .ok()
        .filter(|n: &i64| *n > 0)
        .ok_or_else(|| usage(format!("{raw:?} is not an ID number")))
}

fn version(args: &Args) -> Result<Option<i64>, Failure> {
    args.value("--version")
        .map(|v| v.parse().map_err(|_| usage("--version takes a number")))
        .transpose()
}

fn category_option(args: &Args) -> Result<Option<Category>, Failure> {
    args.value("--category")
        .map(ops::parse_category)
        .transpose()
        .map_err(Failure::Store)
}

/// `--field key=value` pairs, plus shortcuts for common work fields.
fn fields(args: &Args, work: bool) -> Result<Draft, Failure> {
    let mut draft = Draft::new();
    for pair in args.values("--field") {
        let (key, value) = pair
            .split_once('=')
            .ok_or_else(|| usage(format!("--field needs KEY=VALUE, not {pair:?}")))?;
        draft.insert(key.trim().to_owned(), Value::from(value));
    }
    if work {
        if let Some(year) = args.value("--year") {
            draft.insert("year".into(), Value::from(year));
        }
        let creators = args.values("--creator");
        if !creators.is_empty() {
            draft.insert("creators".into(), Value::from(creators));
        }
        let genres = args.values("--genre");
        if !genres.is_empty() {
            draft.insert("genres".into(), Value::from(genres));
        }
    } else {
        for (option, key) in [
            ("--format", "format"),
            ("--platform", "platform"),
            ("--storefront", "storefront"),
        ] {
            if let Some(v) = args.value(option) {
                draft.insert(key.into(), Value::from(v));
            }
        }
    }
    Ok(draft)
}

fn confirm(args: &Args, question: &str) -> CmdResult {
    if args.flag("--yes") || args.flag("-y") {
        return Ok(());
    }
    if !io::stdin().is_terminal() {
        return Err(usage(format!("{question}? Add --yes to confirm")));
    }
    eprint!("{question}? This cannot be undone. Type yes to confirm: ");
    io::stderr().flush()?;
    let mut answer = String::new();
    io::stdin().lock().read_line(&mut answer)?;
    if answer.trim().eq_ignore_ascii_case("yes") {
        Ok(())
    } else {
        Err(Failure::Other("cancelled".into()))
    }
}

fn query(args: &Args, text: String) -> Result<WorkQuery, Failure> {
    Ok(WorkQuery {
        text,
        category: category_option(args)?,
        format: args
            .value("--format")
            .map(|f| {
                Format::from_key(f)
                    .ok_or_else(|| usage(format!("unknown format {f:?}; see `media categories`")))
            })
            .transpose()?,
        platform: args.value("--platform").map(str::to_owned),
        storefront: args.value("--storefront").map(str::to_owned),
        genre: args.value("--genre").map(str::to_owned),
        ownership: args
            .value("--ownership")
            .map(|o| {
                Ownership::from_key(o).ok_or_else(|| usage("--ownership is physical or digital"))
            })
            .transpose()?,
        captions: args.flag("--captions"),
        audio_description: args.flag("--audio-description"),
        sort: args
            .value("--sort")
            .map(|s| {
                Sort::from_key(s).ok_or_else(|| usage("--sort is relevance, title, newest or year"))
            })
            .transpose()?,
    })
}

fn search(args: &Args, src: &mut Source, needs_text: bool) -> CmdResult {
    let words = args.positional[1..].join(" ");
    if needs_text && words.trim().is_empty() {
        return Err(usage(
            "search needs some text; use `media list` to see everything",
        ));
    }
    let q = query(args, words)?;
    let limit = match args.value("--limit") {
        Some(l) => l.parse().map_err(|_| usage("--limit takes a number"))?,
        None => 0,
    };
    let (total, works) = ops::search(src, &q, limit)?;
    #[derive(Serialize)]
    struct Page<'a> {
        total: usize,
        items: &'a [media_core::model::Work],
    }
    output(
        args,
        &Page {
            total,
            items: &works,
        },
        || {
            if works.is_empty() {
                return "No titles found.".into();
            }
            let mut out: Vec<String> = works.iter().map(text::work_line).collect();
            out.push(if works.len() < total {
                format!("Showing {} of {total} titles.", works.len())
            } else {
                format!("{}.", text::count(total, "title", "titles"))
            });
            out.join("\n")
        },
    )
}

fn add(args: &Args, src: &mut Source) -> CmdResult {
    let category = ops::parse_category(
        args.pos(1)
            .ok_or_else(|| usage("use: media add CATEGORY TITLE"))?,
    )?;
    let title = args.positional[2..].join(" ");
    if title.trim().is_empty() {
        return Err(usage("add needs a title"));
    }
    let mut work = fields(args, true)?;
    work.insert("title".into(), Value::from(title));
    // Copy fields given with --field go to the copy; the rest to the work.
    let copy_keys: Vec<&str> = category.copy_fields().iter().map(|f| f.key).collect();
    let mut copy = Draft::new();
    for (key, value) in work.clone() {
        if copy_keys.contains(&key.as_str()) && !matches!(key.as_str(), "notes") {
            copy.insert(key.clone(), value);
            work.remove(&key);
        }
    }
    copy.extend(fields(args, false)?);
    let copies = if copy.is_empty() {
        Vec::new()
    } else {
        vec![copy]
    };
    let created = ops::create_work(src, category, &work, &copies)?;
    output(args, &created, || {
        format!("Added.\n{}", text::work_line(&created))
    })
}

fn export(args: &Args, src: &mut Source) -> CmdResult {
    let out = args
        .value("-o")
        .or_else(|| args.value("--out"))
        .filter(|o| *o != "-");
    if args.flag("--csv") {
        let category =
            category_option(args)?.ok_or_else(|| usage("export --csv needs --category"))?;
        match out {
            Some(path) => {
                let mut file = io::BufWriter::new(std::fs::File::create(path)?);
                ops::export_csv(src, category, &mut file)?;
                file.flush()?;
                eprintln!("Wrote {path}.");
            }
            None => ops::export_csv(src, category, &mut io::stdout().lock())?,
        }
        return Ok(());
    }
    let Some(path) = out else {
        if io::stdout().is_terminal() {
            return Err(usage(
                "export writes a binary archive; use -o FILE or redirect the output",
            ));
        }
        let mut stdout = io::stdout().lock();
        media_core::archive::export(src.store(), &mut stdout)?;
        stdout.flush()?;
        return Ok(());
    };
    let manifest = ops::export_archive(src, Path::new(path))?;
    output(args, &manifest, || {
        format!(
            "Wrote {path}: {}, {}, {} and {}.",
            text::count(manifest.works, "title", "titles"),
            text::count(manifest.copies, "copy", "copies"),
            text::count(manifest.photos, "photo", "photos"),
            text::count(manifest.covers, "cover", "covers")
        )
    })
}

fn status(args: &Args, src: &mut Source) -> CmdResult {
    let facets = ops::facets(src, None)?;
    let value = serde_json::json!({
        "source": src.describe(),
        "version": media_core::VERSION,
        "titles": facets.total,
        "categories": facets.categories,
    });
    output(args, &value, || {
        let mut out = format!(
            "Data source: {}\nThis tool: version {}\nTitles: {}\n",
            src.describe(),
            media_core::VERSION,
            facets.total
        );
        for c in &facets.categories {
            out.push_str(&format!("{}: {}\n", c.label, c.count));
        }
        out
    })
}

fn categories(args: &Args) -> CmdResult {
    let all = media_core::model::categories_json();
    let wanted = match args.pos(1) {
        Some(raw) => Some(ops::parse_category(raw)?),
        None => None,
    };
    let items: Vec<Value> = all["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|c| wanted.is_none_or(|w| c["key"] == w.key()))
        .collect();
    output(args, &items, || {
        let mut out = String::new();
        for c in &items {
            out.push_str(&format!(
                "{} ({})\n",
                c["label"].as_str().unwrap_or(""),
                c["key"].as_str().unwrap_or("")
            ));
            for (heading, key) in [
                ("Title fields", "work_fields"),
                ("Copy fields", "copy_fields"),
            ] {
                out.push_str(&format!("  {heading}:\n"));
                for f in c[key].as_array().into_iter().flatten() {
                    let mut line = format!(
                        "    {}: {}",
                        f["key"].as_str().unwrap_or(""),
                        f["kind"]["type"].as_str().unwrap_or("")
                    );
                    if let Some(options) = f["kind"]["options"].as_array() {
                        let keys: Vec<&str> =
                            options.iter().filter_map(|o| o["value"].as_str()).collect();
                        line.push_str(&format!(", one of {}", keys.join(", ")));
                    }
                    if f["required"] == true {
                        line.push_str(", required");
                    }
                    out.push_str(&line);
                    out.push('\n');
                }
            }
        }
        out
    })
}

fn login(args: &Args) -> CmdResult {
    let url = args.pos(1).ok_or_else(|| usage("use: media login URL"))?;
    let token = match args.value("--token-file") {
        Some(path) => std::fs::read_to_string(path)?.trim().to_owned(),
        None => match std::env::var("MEDIA_TOKEN").ok().filter(|t| !t.is_empty()) {
            Some(t) => t,
            None => {
                if io::stdin().is_terminal() {
                    eprintln!(
                        "Create an API token in the server's Settings, then paste it here and press Enter."
                    );
                    eprintln!(
                        "The token is shown as you paste it. Use --token-file to avoid that."
                    );
                }
                let mut line = String::new();
                io::stdin().lock().read_line(&mut line)?;
                line.trim().to_owned()
            }
        },
    };
    if token.is_empty() {
        return Err(usage("no token given"));
    }
    let location = media_core::store::Location::parse(url).map_err(usage)?;
    let media_core::store::Location::Remote(server) = &location else {
        return Err(usage(
            "login is for servers (https://…); use --store for a local database",
        ));
    };
    let src = Source::open_location(&location, Some(&token)).map_err(Failure::Other)?;
    let path = source::save_login(&Login {
        server: server.clone(),
        token,
    })
    .map_err(Failure::Other)?;
    println!(
        "Logged in to {}. Saved in {}.",
        src.describe(),
        path.display()
    );
    Ok(())
}
