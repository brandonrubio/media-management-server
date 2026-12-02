# Media Inventory

A self-hosted inventory of the physical media you own: books, graphic novels,
DVDs, Blu-rays, 4K Blu-rays and video games.

- **Filter** by media type and by platform or console (e.g. PS4, Nintendo Switch).
- **Search that forgives typos.** `zelad`, `pokmon`, `spiderman`, `blde runer`
  and `tolkein` all find what you meant. The closest matches come first.
- **Photos.** Use your phone's camera straight from the form, or upload files.
- **Accessible, default UI.** Semantic HTML with browser-default styling (it
  follows your system's light/dark mode and text size), no JavaScript, labelled
  controls, error summaries linked to fields, a skip link, and visible focus.

Written in Rust using only the standard library, plus one dependency:
[`rusqlite`](https://crates.io/crates/rusqlite) (with SQLite bundled).

## Development (dev container)

You only need Docker. Rust and Cargo run inside the container.

**VS Code / any Dev Containers tool:** open the folder and choose
*Reopen in Container*. Then:

```bash
cargo run      # http://localhost:8080
cargo test
cargo clippy --all-targets
```

**Without VS Code:** `scripts/dev.sh` runs any command in the same image:

```bash
scripts/dev.sh cargo run
```

```bash
scripts/dev.sh cargo test
```

The development database and photos go in `./data` (ignored by git).

## Configuration

Everything is configured with environment variables:

| Variable | Default | Purpose |
| --- | --- | --- |
| `MEDIA_BIND` | `127.0.0.1:8080` | Address and port to listen on |
| `MEDIA_DATA_DIR` | `data` | Folder for `media.sqlite3` and `photos/` |
| `MEDIA_AUTH_USER` / `MEDIA_AUTH_PASSWORD` | unset | Turns on a username/password prompt (HTTP Basic). Set both or neither |
| `MEDIA_MAX_UPLOAD_MB` | `64` | Largest form submission (all photos together) |
| `MEDIA_WORKERS` | `8` | Requests handled at the same time |

## Deployment

### VPS (internet-facing)

1. Copy `.env.example` to `.env` and set a long, random password.
2. `docker compose up -d --build`. The app now listens on `127.0.0.1:8080` only.
3. Put a reverse proxy with HTTPS in front of it. With [Caddy](https://caddyserver.com),
   this `Caddyfile` is all you need (certificates are automatic):

   ```
   media.example.com {
       request_body {
           max_size 64MB
       }
       reverse_proxy 127.0.0.1:8080
   }
   ```

HTTPS is required on a VPS: the password is sent with every request.

### Home server (LAN)

Same as above, but change the port in `compose.yaml` to `"8080:8080"` and open
`http://<server-ip>:8080` from any device. On a network you trust you can leave
the password unset.

### Backups

Everything lives in the `media-data` volume (`/data` in the container): the
SQLite database and the `photos/` folder. Back up both. To take a consistent
database copy while the app is running:

```bash
docker run --rm -v media-management-server_media-data:/data -v "$PWD":/backup debian:bookworm-slim \
  sh -c 'apt-get update -qq && apt-get install -yqq sqlite3 >/dev/null && sqlite3 /data/media.sqlite3 ".backup /backup/media.sqlite3" && cp -r /data/photos /backup/'
```

Moving from the VPS to your own hardware is the same: copy the database file
and `photos/` folder into the new server's data folder.

## Why SQLite instead of Postgres

SQLite is the better fit for this project:

- **One user, a few thousand items.** SQLite handles far more than that, and
  WAL mode lets pages load while a save is happening.
- **Nothing extra to run.** The database is a single file inside the app's data
  folder. No second container, no passwords, no connection settings.
- **Easy backups and moves.** Copy one file (plus the photos) to back up, or to
  move from a VPS to a home server.
- **It is used for websites.** SQLite's weakness is many concurrent *writers*,
  e.g. hundreds of users saving at once. A personal inventory never does that.

Postgres would make sense if many people edit at the same time, or if several
app servers share one database. All SQL is in `src/db.rs`, so switching later
would only touch that file.

## How the search works

`src/search.rs` compares every word you type with every word of each item
(title, creator, platform, ISBN, type, notes, location). It uses exact matches,
prefixes (`zel` → Zelda), edit distance including swapped letters (`zelad`),
letter-triplet overlap for badly misspelled words, and joined words
(`spiderman` → Spider-Man). Accents are ignored (`pokemon` → Pokémon). Each item
gets a score, and anything above a threshold is listed, best match first. It
runs in memory, which is instant for a personal collection.

## Project layout

```
src/
  main.rs        startup, `healthcheck` subcommand
  config.rs      environment variables
  http/          minimal HTTP/1.1 server (std::net), forms, multipart uploads
  handlers.rs    routes and page logic
  views.rs       HTML pages
  db.rs          SQLite schema, migrations and queries
  model.rs       media types, items, form validation
  search.rs      typo-tolerant ranking
  photos.rs      image type detection and file storage
  auth.rs        optional HTTP Basic auth
static/style.css layout and accessibility only (no colours or fonts)
```

## Security notes

- Uploads are checked by their content. Only real JPEG, PNG, GIF, WebP, AVIF or
  HEIC images are stored, under random file names.
- Cross-site form posts are rejected (Origin check), and pages send a strict
  Content Security Policy.
- There is no rate limiting on password attempts. Use a long random password,
  and add rate limiting at the reverse proxy if the server is public.
- HEIC photos from iPhones are stored, but only Safari can display them.
  iOS usually converts camera photos to JPEG when uploading through a browser.
