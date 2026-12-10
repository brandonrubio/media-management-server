# Cover images

Each title can have one accepted cover, shown in lists and on its page. Covers
come from:

- **an uploaded image** (any title page, or `POST /api/v1/works/{id}/covers`);
- **your photo of the front**, when you add a title with **Fill in from
  photos** and keep the photos: it shows your exact edition, so it becomes the
  cover straight away;
- **official cover art found online** (below);
- **a photo you took**, cleaned up by a cover generator (below).

Every cover keeps where it came from (upload, found online or generated, which
photo, which service or generator and version). This is stored, not shown, so covers can be remade
when better models exist. The original photo is never changed.

## Covers found online

When you add a title, the server looks for its official cover art and saves
what it finds as a **pending** cover, even when your front photo is already
the cover. The title page says so; open **Review cover** to accept it instead,
or reject it. Accepting one moves the other to "Earlier covers", where you can
switch back. Titles with no cover can use
**Find a cover online** under "Cover image" at any time.

| Category | Service | How it looks |
| --- | --- | --- |
| Books, graphic novels | [Open Library](https://openlibrary.org) (free, no key) | By the ISBN of a copy, or else by title and first author |
| Film & TV | [TMDB](https://www.themoviedb.org) (free key) | By its TMDB id when an integration linked one, or else by title and year. When every copy holds the same season, that season's poster |
| Games, other | none yet | Upload a cover or photograph the box |

Settings:

| Variable | Default | Meaning |
| --- | --- | --- |
| `MEDIA_COVER_LOOKUP` | `online` | `online` or `none` |
| `MEDIA_TMDB_TOKEN` / `_FILE` | unset | TMDB API key or API read access token; without it, film and TV are not looked up |

Get a TMDB key by making a free account, then **Settings → API**. Either the
short "API key" or the long "API read access token" works.

To be kind to these free services:

- A found image is saved in your database, so viewing covers never calls
  them again.
- Each lookup is remembered for a day, found or not, so asking again for the
  same title does not call them. Changing the title, year, author, ISBN or
  season looks again. A restart forgets.
- An image that is already one of the title's covers, even a rejected one, is
  not added again.
- The server sends at most one request a second to Open Library, for covers
  and for autofill's book lookups together.
- Lookups run only when you add a title in the web form or press **Find a
  cover online**; imports, the API and integration syncs never start them.

What leaves your server: the title, year, first author and ISBN go to Open
Library, and the title, year and TMDB id go to TMDB. Photos never do.

TMDB's artwork is usually the poster, not your exact DVD or Blu-ray case, and
Open Library may show a different printing. Check before accepting. This art
belongs to its publishers: it is fine in a private catalogue, but don't
publish it. TMDB asks apps that use it to say so: *This product uses the TMDB
API but is not endorsed or certified by TMDB.*

## Generated covers (scaffold)

The aim: turn a phone photo of a box or book into a flat, sharp,
"official-looking" cover. The interface, storage and review flow are built.
**No model ships with the app.**

Intended pipeline for a generator:

1. Find and crop the cover; correct perspective.
2. Remove glare, reflections and shadows; even out lighting.
3. Restore and upscale.
4. Generative clean-up constrained to the photo, so the artwork stays the
   same artwork.
5. Fidelity check: OCR the result and compare it with the title and creators
   sent as hints. Never invent or change text.

### Choosing a generator

`MEDIA_COVER_GENERATOR`:

- `none` (default): the feature is hidden.
- `passthrough`: returns the photo unchanged. For trying the flow; no AI.
- `https://…`: any service speaking the protocol below, so you can run your
  own model on your own hardware. A token goes in
  `MEDIA_COVER_GENERATOR_TOKEN_FILE`.

### Protocol

```
POST <url>
Authorization: Bearer <token>          (when configured)
Content-Type: multipart/form-data

photo   the image file (JPEG, PNG, WebP, …)
hints   JSON: {"title": "Blade Runner", "creators": ["Ridley Scott"], "year": 1982,
               "category": "film_tv", "format": "uhd_blu_ray", "extra": {"studio": "…"}}
```

Answer `200` with an `image/jpeg`, `image/png` or `image/webp` body, and an
`X-Generator: name/version` header. Any other status is a failure; its body is
shown to the person as the reason.

### Review, without JavaScript

1. On a title page, each photo has **Make a cover from photo N** (a normal
   form button; the page says it can take up to a minute).
2. The result opens next to the original photo with **Accept and use this
   cover**, **Reject**, **Try again** and **Delete this cover**.
3. Nothing is shown as the cover until it is accepted.

The same is available as `media cover generate|accept|reject`, the
`generate_cover` and `set_cover_status` MCP tools, and the API.
