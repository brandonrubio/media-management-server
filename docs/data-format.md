# Data format

Exports are meant to be read without this app, today or in twenty years. An
export is an **uncompressed tar file**, which any `tar` tool opens:

```
manifest.json        what this is, and counts to check against
works.jsonl          one title per line (JSON), with its copies, photo and cover details
photos/<id>.<ext>    the original photos, named by photo id
covers/<id>.<ext>    cover images, named by cover id
```

## manifest.json

```json
{
  "format": "media-inventory-archive",
  "version": 1,
  "app_version": "0.2.0",
  "exported_at": "2026-12-06T23:51:17Z",
  "works": 412, "copies": 530, "photos": 97, "covers": 40
}
```

`version` changes only when old readers could misread the file. Newer apps
read older versions; an older app refuses a newer archive with a clear message
instead of losing data.

## works.jsonl

Each line is one work, exactly as the API returns it:

```json
{"id": 1, "category": "film_tv", "title": "Blade Runner", "year": 1982,
 "creators": ["Ridley Scott"], "genres": ["Science fiction"],
 "details": {"kind": "film", "runtime_minutes": 117},
 "external_ids": {"imdb": "tt0083658"},
 "copies": [
   {"id": 1, "work_id": 1, "format": "uhd_blu_ray", "edition": "Steelbook",
    "details": {"sdh_subtitles": true, "hdr": true},
    "photos": [{"id": 3, "copy_id": 1, "content_type": "image/jpeg", "alt_text": "Front of the steelbook"}],
    "version": 1, "created_at": "…", "updated_at": "…"}
 ],
 "covers": [{"id": 2, "work_id": 1, "status": "accepted", "source": "generated", …}],
 "version": 2, "created_at": "…", "updated_at": "…"}
```

- **Work** = the title itself (a film, a TV season, a book, a game).
  **Copy** = one thing you own in one format, physical or digital. A film on DVD
  and 4K UHD is one work with two copies.
- Categories: `film_tv`, `book`, `graphic_novel`, `video_game`, `other`.
- Fields that belong only to some categories (cast, ISBN, platform details,
  accessibility features of a disc…) are in `details`. The full list with
  types and allowed values is `GET /api/v1/categories`, or `media categories`.
- Values are stable lowercase keys (`blu_ray`, `steam`). New keys may be added;
  existing ones are not renamed within a format version.

## Importing

Imports give everything new ids, so an archive can be merged into an existing
inventory (the default) or restore an empty one (`--replace`). Images listed
in `works.jsonl` but missing from the archive are counted and reported, not
treated as fatal.

## CSV

`media export --csv --category book` (or Settings → Export your data, or
`GET /api/v1/export.csv?category=book`) writes one row per copy with that
category's columns, for spreadsheets. CSV is a convenience; the archive is the
complete, re-importable format.
