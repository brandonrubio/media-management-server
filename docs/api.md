# REST API (v1)

Everything the web app can do is in the API under `/api/v1`. A running server
also describes it:

- `/api`: an HTML reference with `curl` examples (no JavaScript).
- `/api/v1/openapi.json`: OpenAPI 3.1, generated from the route table, which a
  test keeps in step with the code.

The [CLI](cli.md), [MCP server](mcp.md), desktop app and Android app use only
this API (or the same code underneath), so anything they do, your scripts can
do too.

## Authentication

When sign-in is on, send an API token:

```
Authorization: Bearer mi_…
```

Create tokens in Settings → API tokens, or on the server:

```bash
media-server token create "My phone" --scope read_write
```

Tokens are shown once and stored only as SHA-256 hashes. Scopes are `read`
(GET only) and `read_write`. The browser's username and password (HTTP Basic)
also work. Tokens never use cookies, so they need no CSRF protection.

Browser apps on other origins must be listed in `MEDIA_CORS_ORIGINS`.

## Conventions

- JSON in and out (`Content-Type: application/json`), UTF-8, times in ISO 8601 UTC.
- Values like categories and formats are stable lowercase keys (`film_tv`,
  `uhd_blu_ray`), the same as in the export archive. `GET /categories` lists
  them all with labels, and every field each category has, so clients can
  build forms without hard-coding anything.
- **Errors** are [RFC 9457](https://www.rfc-editor.org/rfc/rfc9457) problem
  documents (`application/problem+json`). Validation errors (422) list every
  field:

  ```json
  {"title": "Invalid data", "status": 422, "detail": "title: Enter a title",
   "errors": [{"field": "title", "message": "Enter a title"},
              {"field": "copies[0].format", "message": "Choose a format"}]}
  ```

- **Versions.** Works and copies carry `version`, also sent as an `ETag` (`"v3"`).
  Send `If-Match: "v3"` with `PUT`/`PATCH`; if someone else changed it first,
  the answer is `412` with `current_version`.
- **Paging.** `GET /works?limit=50` returns `next_cursor`; pass it back as `cursor`.
- `PUT` replaces all fields, `PATCH` changes only the fields sent. A work's
  category cannot change.
- Responses are `Cache-Control: private, no-store`, except images
  (`/photos/{id}/data`, `/covers/{id}/data`), which never change and are
  cacheable for a year.
- Send `Accept-Encoding: gzip` for compressed JSON. Every `GET` has an `ETag`;
  send it back as `If-None-Match` to get `304 Not Modified` when nothing changed.

## Endpoints

| Method | Path | What it does |
| --- | --- | --- |
| GET | `/meta` | Server name, versions, capabilities |
| GET | `/categories` | Categories, formats, storefronts and field schemas |
| GET | `/works` | List and search. Query: `q`, `category`, `format`, `platform`, `storefront`, `genre`, `ownership` (`physical`/`digital`), `sort` (`relevance`, `title`, `newest`, `year`), `limit`, `cursor` |
| POST | `/works` | Create a work, optionally with `copies: [...]` |
| GET, PUT, PATCH, DELETE | `/works/{id}` | One work with its copies, photos and covers |
| POST | `/works/{id}/copies` | Add a copy (another format or edition) |
| GET, PUT, PATCH, DELETE | `/copies/{id}` | One copy |
| POST | `/copies/{id}/photos?alt=…` | Upload a photo: the raw image is the body |
| GET, PATCH, DELETE | `/photos/{id}` | Photo details; `PATCH` changes `alt_text` |
| GET | `/photos/{id}/data` | The image |
| POST | `/photos/{id}/generate-cover` | Make a cover from a photo ([covers](covers.md)); 501 when no generator is set up |
| POST | `/works/{id}/covers` | Upload a cover image (raw body) |
| POST | `/autofill` | Suggest field values from photos (`multipart/form-data`: `category`, `front`, `back`, `spine`); saves nothing; 501 when [autofill](autofill.md) is off |
| GET, PATCH, DELETE | `/covers/{id}` | Cover details; `PATCH {"status": "accepted"}` |
| GET | `/covers/{id}/data` | The image |
| GET | `/facets?category=` | Counts by format, platform, storefront and genre |
| GET | `/export` | Everything as a [portable archive](data-format.md) |
| GET | `/export.csv?category=` | One category as CSV |
| POST | `/import?mode=merge\|replace` | Import an archive (body is the tar) |
| GET | `/integrations` | Connected services |
| POST | `/integrations/{id}/sync?import=true` | Sync now ([integrations](integrations.md)) |
| GET | `/openapi.json` | This list, machine-readable |

## Examples

```bash
curl -H "Authorization: Bearer $TOKEN" "https://media.example.com/api/v1/works?q=blde+runer"
```

```bash
curl -H "Authorization: Bearer $TOKEN" -H "Content-Type: application/json" \
  -d '{"category":"film_tv","title":"Blade Runner","year":1982,"creators":["Ridley Scott"],
       "copies":[{"format":"dvd"},{"format":"uhd_blu_ray","discs":2}]}' \
  https://media.example.com/api/v1/works
```

```bash
curl -H "Authorization: Bearer $TOKEN" -H "Content-Type: image/jpeg" \
  --data-binary @box.jpg "https://media.example.com/api/v1/copies/7/photos?alt=Front%20of%20the%20steelbook"
```
