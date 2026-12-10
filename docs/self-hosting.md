# Self-hosting

Media Inventory is one program, `media-server`, that serves the web app and the
API. By default it keeps everything in one folder: a SQLite database and the
photo files. Choose any of these setups:

| Setup | Good for |
| --- | --- |
| [Docker Compose](#docker-compose) | A home server, NAS or VPS |
| [systemd](#systemd) | A Linux machine without Docker |
| [Desktop app](desktop.md) | One computer, no server at all |
| [Another server as the data source](#another-server-as-the-data-source) | Keep data at home, run the app elsewhere |

## Configuration

Configuration only comes from the operating system's environment. **No `.env`
file is read.** Secrets can also be given as files: set `NAME_FILE` to a path
instead of `NAME` (setting both is an error). This works with Docker secrets,
systemd credentials and Kubernetes secrets, and keeps passwords out of process
listings and shell history.

| Variable | Default | Purpose |
| --- | --- | --- |
| `MEDIA_BIND` | `127.0.0.1:8080` | Address and port to listen on |
| `MEDIA_DATA_DIR` | `data` | Folder for the database and photos |
| `MEDIA_STORE` | `sqlite://$MEDIA_DATA_DIR/media.sqlite3` | Where the inventory lives: `sqlite:///path/file.sqlite3`, or `https://host` for [another server](#another-server-as-the-data-source) |
| `MEDIA_STORE_TOKEN` / `_FILE` | unset | API token for a remote store |
| `MEDIA_AUTH_USER` / `_FILE` | unset | Turns on sign-in. Set with the password, or neither |
| `MEDIA_AUTH_PASSWORD` / `_FILE` | unset | The password. Prefer `_FILE` |
| `MEDIA_CORS_ORIGINS` | unset | Comma-separated web origins allowed to call the API from a browser |
| `MEDIA_COVER_GENERATOR` | `none` | `none`, `passthrough` or an `https://` URL; see [covers](covers.md) |
| `MEDIA_COVER_GENERATOR_TOKEN` / `_FILE` | unset | Token sent to the cover generator |
| `MEDIA_AUTOFILL` | `none` | Fill in the add form from photos: `none`, `anthropic`, `demo` or an `https://` URL; see [autofill](autofill.md) |
| `MEDIA_AUTOFILL_TOKEN` / `_FILE` | unset | Anthropic API key, or the token sent to your own autofill service |
| `MEDIA_AUTOFILL_MODEL` | `claude-sonnet-5-5` | Claude model for `anthropic` |
| `MEDIA_AUTOFILL_BOOK_LOOKUP` | `openlibrary` | `openlibrary` or `none`: look up books by ISBN |
| `MEDIA_COVER_LOOKUP` | `online` | `online` or `none`: propose official cover art for new titles; see [covers](covers.md) |
| `MEDIA_TMDB_TOKEN` / `_FILE` | unset | TMDB API key, for film and TV covers |
| `MEDIA_MAX_UPLOAD_MB` | `64` | Largest request body (1–1024) |
| `MEDIA_WORKERS` | `8` | Requests handled at the same time (1–256) |

Leave sign-in off only on a network you trust. With sign-in on, the browser
asks for the username and password; apps and scripts use [API tokens](api.md#authentication).

## Docker Compose

```bash
export MEDIA_AUTH_USER=me
```

```bash
mkdir -p secrets && chmod 700 secrets && openssl rand -base64 32 > secrets/media_auth_password && chmod 644 secrets/media_auth_password
```

```bash
docker compose up -d --build
```

`compose.yaml` passes `MEDIA_AUTH_USER` through from your shell and mounts the
password as a Docker secret. The server runs as its own user inside the
container, so the password file has to be readable by others (`644`); the
`700` folder is what keeps other users on the host out. The app listens on
`127.0.0.1:8080` only. For a home network, change the port mapping to
`"8080:8080"`.

### On the internet (VPS)

Put a reverse proxy with HTTPS in front. With [Caddy](https://caddyserver.com),
certificates are automatic:

```
media.example.com {
    request_body {
        max_size 64MB
    }
    reverse_proxy 127.0.0.1:8080
}
```

HTTPS is required on the internet: the password is sent with every request.
There is no rate limiting on sign-in, so use a long random password and add
rate limiting at the proxy.

## systemd

`deploy/media-server.service` runs the server as a dynamic user with a
private state directory, reads the password through systemd credentials
(`LoadCredential=`) and turns on systemd's sandboxing options. The steps are
at the top of the file.

## Backups, moving and migrating

Your data is yours to take anywhere:

```bash
media-server export -o media-backup.tar
```

```bash
media-server import media-backup.tar
```

The archive is a plain tar file with JSON and the original images; its layout
is in [data-format.md](data-format.md). Importing merges into what is there;
add `--replace` to start from empty. The web app (Settings → Export your data), the
API (`GET /api/v1/export`), the CLI (`media export`) and the Android app
(Export) produce the same archive.

To move to a new home, run on the old machine:

```bash
media-server migrate --to https://new.example.com --to-token-file new-token.txt
```

`migrate` copies everything (titles, copies, photos, covers) from the
configured store into another one, either a SQLite file or another server, and
checks the counts.

## Another server as the data source

Any Media Inventory server can be the data source for another app: the desktop
app, the CLI, the MCP server, or a second `media-server` (for example one on a
VPS that keeps nothing locally). Create a token on the server that holds the
data:

```bash
media-server token create "VPS front end" --scope read_write
```

Then point the other program at it with `MEDIA_STORE=https://home.example.com`
and `MEDIA_STORE_TOKEN_FILE=/run/secrets/media_token`. Changes use version
checks, so two apps editing the same title cannot overwrite each other's work
silently.

PostgreSQL is not built in yet; `MEDIA_STORE=postgres://…` gives a clear
error.

## Performance and caching

The server is built to stay quick on a small machine and a slow phone
connection, with nothing to configure:

- **Compression.** Pages, JSON and CSS are sent gzipped to clients that accept
  it (most shrink to about a tenth). A reverse proxy does not need to compress
  again.
- **Revalidation.** Every page and API document carries an `ETag`; a browser
  that already has the current version gets `304 Not Modified` with no body.
- **Long-lived files.** The stylesheet URL includes a hash of its contents
  (`/static/style.css?v=…`), so browsers and proxies keep it for a year and
  still fetch a new one after an upgrade. Photos and covers never change under
  the same id, so they are cached for a year too.
- **Paging.** Lists show 50 titles per page.
- **In-memory list.** Each worker keeps the last list of titles in memory and
  reloads it only when the database changes (including changes by other
  workers or processes).

API JSON is `Cache-Control: private, no-store`, so shared caches never keep
your data; pages are `private, no-cache`.

## Health check

`media-server healthcheck` exits 0 when the local server answers `/health`.
The Docker image uses it.
