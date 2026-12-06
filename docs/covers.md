# Cover images

Each title can have one accepted cover, shown in lists and on its page. Covers
come from:

- **an uploaded image** (any title page, or `POST /api/v1/works/{id}/covers`);
- **a photo you took**, cleaned up by a cover generator (below).

Every cover keeps where it came from (upload or generated, which photo, which
generator and version). This is stored, not shown, so covers can be remade
when better models exist. The original photo is never changed.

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
