//! Runs the `media` binary against a temporary local database.

use std::path::PathBuf;
use std::process::{Command, Output};

struct Cli {
    dir: PathBuf,
}

impl Cli {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("media-cli-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self { dir }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_media"))
            .args(args)
            .env(
                "MEDIA_STORE",
                format!("sqlite://{}", self.dir.join("media.sqlite3").display()),
            )
            .env_remove("MEDIA_SERVER")
            .env_remove("MEDIA_TOKEN")
            .env("HOME", &self.dir)
            .env("XDG_CONFIG_HOME", self.dir.join("config"))
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }
}

impl Drop for Cli {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn add_search_show_and_json() {
    let cli = Cli::new("basic");
    let out = cli.ok(&[
        "add",
        "video_game",
        "Hades",
        "--format",
        "digital_game",
        "--storefront",
        "steam",
        "--genre",
        "Roguelike",
    ]);
    assert!(
        out.contains("1  Hades. Video game: Digital (Steam)"),
        "{out}"
    );
    cli.ok(&[
        "copy",
        "add",
        "1",
        "--format",
        "cartridge",
        "--platform",
        "Nintendo Switch",
    ]);

    let out = cli.ok(&["search", "hdes"]);
    assert!(out.contains("Hades"));
    let out = cli.ok(&["list", "--platform", "Nintendo Switch", "--json"]);
    let page: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(page["total"], 1);
    assert_eq!(page["items"][0]["copies"].as_array().unwrap().len(), 2);

    let out = cli.ok(&["show", "1"]);
    assert!(out.contains("Genres: Roguelike"), "{out}");
    assert!(out.contains("Platform: Nintendo Switch"), "{out}");

    cli.ok(&["edit", "work", "1", "--year", "2020"]);
    assert!(cli.ok(&["show", "1"]).contains("Year: 2020"));
}

#[test]
fn exit_codes() {
    let cli = Cli::new("codes");
    assert_eq!(cli.run(&["frobnicate"]).status.code(), Some(2));
    assert_eq!(cli.run(&["show", "5"]).status.code(), Some(3));
    let out = cli.run(&["add", "book", "Dune", "--format", "dvd", "--year", "soon"]);
    assert_eq!(out.status.code(), Some(4));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("year:") && err.contains("copies[0].format:"),
        "{err}"
    );
    cli.ok(&["add", "book", "Dune", "--format", "paperback"]);
    // Deleting needs --yes when not interactive.
    assert_eq!(cli.run(&["rm", "work", "1"]).status.code(), Some(2));
    cli.ok(&["rm", "work", "1", "--yes"]);
    assert_eq!(cli.run(&["show", "1"]).status.code(), Some(3));
}

#[test]
fn export_and_import() {
    let cli = Cli::new("export");
    cli.ok(&[
        "add",
        "book",
        "Dune",
        "--format",
        "paperback",
        "--creator",
        "Frank Herbert",
    ]);
    let archive = cli.dir.join("backup.tar");
    cli.ok(&["export", "-o", archive.to_str().unwrap()]);
    let csv = cli.ok(&["export", "--csv", "--category", "book"]);
    assert!(csv.contains("Frank Herbert"));

    let other = Cli::new("import");
    let out = other.ok(&["import", archive.to_str().unwrap()]);
    assert!(out.contains("Imported 1 title, 1 copy"), "{out}");
    assert!(other.ok(&["search", "dune"]).contains("Dune"));
}

#[test]
fn help_and_categories() {
    let cli = Cli::new("help");
    assert!(cli.ok(&["help"]).contains("Exit codes"));
    assert!(cli.ok(&["help", "photo"]).contains("photo add"));
    let out = cli.ok(&["categories", "film_tv"]);
    assert!(out.contains("sdh_subtitles: flag"), "{out}");
    assert!(out.contains("uhd_blu_ray"));
}
