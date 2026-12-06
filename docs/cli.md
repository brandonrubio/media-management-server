# The `media` command line tool

`media` reads and changes your inventory from a terminal or a script. It
works on a local database directly, or on any Media Inventory server
through its API. It uses the same validation and search as the web app.

Output is plain text: one fact per line, no tables, colour or animation, so
it reads well with screen readers and in pipes. Add `--json` to any command
for machine-readable output matching the [API](api.md).

## Choosing the data

The first of these that is set is used:

1. `--store sqlite:///path/to/media.sqlite3`: a local database (created if missing)
2. `--server https://media.example.com`: a server
3. The `MEDIA_STORE` or `MEDIA_SERVER` environment variable
4. The server saved by `media login`

For a server, the API token comes from `--token-file FILE`, the
`MEDIA_TOKEN` or `MEDIA_TOKEN_FILE` environment variable, or the saved
login. Create tokens in the server's **Settings, API tokens**, or with
`media-server token create NAME --scope read_write`.

```bash
media login https://media.example.com --token-file ~/media-token.txt
```

The login is saved in your configuration folder (`~/.config/media-inventory/login.json`
on Linux, `~/Library/Application Support/media-inventory` on macOS, `%APPDATA%\media-inventory`
on Windows), readable only by you. `media logout` removes it.

## Examples

```bash
media search blade runer
```

```bash
media list --category film_tv --captions --audio-description
```

```bash
media add film_tv "Blade Runner" --year 1982 --creator "Ridley Scott" --format uhd_blu_ray --field sdh_subtitles=yes
```

```bash
media copy add 1 --format dvd --field condition=good
```

```bash
media add video_game Hades --format digital_game --storefront steam --genre Roguelike
```

```bash
media photo add 3 front.jpg --alt "Steelbook front with a red cityscape"
```

```bash
media export -o backup.tar
```

```bash
media export --csv --category book -o books.csv
```

`media categories` lists every category's fields and allowed values;
`--field KEY=VALUE` accepts any of them. Lists take commas
(`--field cast="Harrison Ford, Sean Young"`), and flags take `yes` or `no`.

Run `media help` for every command, and `media help COMMAND` for one.

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Done |
| 1 | Error (connection, file, server) |
| 2 | Usage: unknown command or option, or a deletion without `--yes` when not interactive |
| 3 | Not found |
| 4 | Invalid data: each problem is printed on its own line as `field: message` |
