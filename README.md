# Media Inventory

Keep track of the films, TV, books, graphic novels and video games you own:
on disc, on paper, on a cartridge or in a digital store. Self-hosted, your data
in an open format, and usable by everyone.

- **Titles and copies.** *Blade Runner* is one title; your DVD, Blu-ray and
  4K UHD are copies of it. *Hades* is one game; your Switch cartridge and Steam
  copy are copies of it.
- **Fields that fit each kind of media.** Film & TV: directors, cast, running
  time, age rating, number of discs, what each package holds (whole series,
  seasons or part of a season), barcode. Books and graphic novels:
  authors, genres, series, ISBN. Games: platform (console, handheld or PC),
  storefront (Steam, GOG, PSN, eShop…), complete in box.
- **Search that forgives typos.** `zelad`, `blde runer` and `tolkein` all find
  what you meant.
- **Fill in from photos.** Photograph the front, back and spine, and the add
  form is filled in by AI (Claude, or your own model), with books looked up
  by ISBN. You check everything before saving. See [autofill](docs/autofill.md).
- **Photos and covers.** Official cover art is found for new titles (Open
  Library for books, TMDB for film and TV) for you to accept. Take photos with
  your phone; turn one into a clean cover with a pluggable
  [cover generator](docs/covers.md) (scaffold, no model shipped).
- **Integrations.** Jellyfin, Emby, OPDS e-book and comic servers (Calibre,
  Kavita, Komga) and Steam. See [integrations](docs/integrations.md).
- **Accessible.** WCAG 2.2 AA as the bar: plain HTML with no JavaScript,
  browser-default styling, keyboard and screen reader tested. See
  [accessibility](docs/accessibility.md).

## Ways to use it

| App | What it is |
| --- | --- |
| Web app | `media-server`: pages and API in one small Rust binary |
| [Desktop app](docs/desktop.md) | A native window (Windows, macOS, Linux), no server needed |
| [Android app](docs/android.md) | Kotlin and Jetpack Compose, connects to your server |
| [iOS app](docs/ios.md) | Swift and SwiftUI for iPhone and iPad, connects to your server |
| [CLI](docs/cli.md) | `media`: plain text or `--json`, for people and scripts |
| [MCP server](docs/mcp.md) | `media-mcp`: lets AI assistants search and edit, read-only if you like |
| [REST API](docs/api.md) | Documented, OpenAPI 3.1, problem+json errors, tokens |

## Your data

- Stored in SQLite by default: one file plus a photo folder.
- **Any server can be another app's data source**: keep the data at home, and
  use it from the desktop app, CLI, a VPS or a future hosted service.
- Export everything as a [plain tar of JSON and images](docs/data-format.md),
  import it anywhere, or `media-server migrate` straight to another store.

## Quick start

With Rust installed:

```bash
cargo run -p media-server
```

Then open <http://localhost:8080>. For Docker, systemd, a VPS, sign-in, tokens
and every setting, see [self-hosting](docs/self-hosting.md). Configuration comes
only from OS environment variables and `*_FILE` secret files; no `.env` file
is read.

## Development

A dev container is included: open the folder in VS Code and choose *Reopen in
Container*, or run any command through `scripts/dev.sh`:

```bash
scripts/dev.sh cargo test
```

```
crates/
  media-core/     model, validation, search, stores (SQLite, remote), archive,
                  covers, integrations
  media-server/   HTTP server, web pages (no JS), REST API, admin commands
  media-cli/      the `media` command
  media-mcp/      the MCP server
  media-desktop/  the desktop app (wry + tao)
android/          the Android app
ios/              the iOS app (XcodeGen spec, SwiftUI)
tests/a11y/       Playwright + axe accessibility tests
docs/             guides
```

Checks run in CI (`.github/workflows/ci.yml`):

```bash
cargo fmt --all --check && cargo clippy --all-targets -- -D warnings && cargo test
```

```bash
cd tests/a11y && npm ci && npm test
```

```bash
cd android && ./gradlew testDebugUnitTest lintDebug assembleDebug
```

```bash
cd ios && xcodegen generate && xcodebuild test -scheme MediaInventory -destination 'platform=iOS Simulator,name=iPhone 16'
```

The desktop crate is left out of the default build because Linux needs
WebKitGTK: `cargo build -p media-desktop`.

## Security notes

- Uploads are checked by content; only real images are stored, under random names.
- Cross-site form posts are refused, and pages send a strict Content Security
  Policy with no scripts allowed.
- API tokens are stored hashed, scoped read or read-write, and can be revoked.
- There is no rate limiting on sign-in: use a long random password, and add
  rate limiting at your reverse proxy on the internet.
