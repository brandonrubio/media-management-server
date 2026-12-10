# Filling in the add form from photos

Take photos of the front, back and spine of a book, disc case or game box,
and the add form is filled in from what is printed on them: title, authors or
directors, cast, publisher or studio, running time, age rating, format, number
of discs, ISBN or barcode, and so on. Nothing is saved until you have checked
the form and pressed **Add title**.

## Using it

1. **Add a title**, then choose what you are adding.
2. At the top of the form, under **Fill in from photos**, take or choose a
   photo of the front, the back and the spine. Any one of them is enough, but
   the back usually has the most detail and the barcode.
3. Press **Fill in from photos**. It can take up to a minute.
4. The form comes back filled in, with a list of which fields were filled.
   **Check every field**: the AI can misread small print.
5. The photos are kept, and saved with the copy when you add the title. Your
   photo of the front becomes the title's cover, since it shows your exact
   edition; official cover art found online is offered too, for you to review
   (see [covers](covers.md)). To leave the photos out, untick **Save the
   photos … with this copy**.

Tips:

- Use good light and avoid glare on shiny cases.
- Get the barcode in focus. For books, the ISBN under it is used to look up
  the title, authors, publisher and page count on Open Library, which is more
  reliable than reading the cover.
- A barcode whose check digit is wrong is left out, rather than saved with a
  misread digit.

The same is available to apps as `POST /api/v1/autofill` (see the
[API](api.md)). It takes `category` and the image files `front`, `back` and
`spine` as `multipart/form-data`, and returns the suggested `work` and `copy`
fields. It saves nothing.

## Turning it on

The feature is hidden until `MEDIA_AUTOFILL` is set:

| Variable | Default | Purpose |
| --- | --- | --- |
| `MEDIA_AUTOFILL` | `none` | `none`, `anthropic`, `demo`, or an `https://` URL of your own service |
| `MEDIA_AUTOFILL_TOKEN` / `_FILE` | unset | The Anthropic API key, or the token sent to your own service. Prefer `_FILE` |
| `MEDIA_AUTOFILL_MODEL` | `claude-sonnet-5-5` | The Claude model, for `anthropic` |
| `MEDIA_AUTOFILL_BOOK_LOOKUP` | `openlibrary` | `openlibrary` or `none`: look up books by ISBN |

- `anthropic` uses Claude through the Anthropic API. Create an API key in the
  [Claude Console](https://platform.claude.com/) and put it in a file:

  ```bash
  mkdir -p secrets && chmod 700 secrets
  printf '%s\n' 'sk-ant-…' > secrets/media_autofill_token
  chmod 644 secrets/media_autofill_token
  ```

  then set `MEDIA_AUTOFILL=anthropic` and
  `MEDIA_AUTOFILL_TOKEN_FILE=/run/secrets/media_autofill_token` (see the
  commented lines in `compose.yaml`).
- `demo` uses no AI: it always suggests the same sample title. Use it to try
  the flow, and in tests.
- An `https://` URL sends the photos to your own service; see the protocol
  below.

### Cost

Each scan is one request with up to three photos. Rough cost for each item:

| Model | About |
| --- | --- |
| `claude-sonnet-5-5` (default) | 4–5¢ |
| `claude-opus-5-5` | 8–10¢ (most accurate on blurry or small print) |
| `claude-haiku-5-5` | well under 1¢ (more likely to miss fields) |

Photos must be JPEG, PNG, GIF or WebP, up to 7 MB each. iPhones normally
upload photos as JPEG; if one arrives as HEIC, set **Settings → Camera →
Formats** to **Most Compatible**.

## What leaves your server

- **The photos** go to Anthropic (with `anthropic`) or to your own service.
  Nothing else from your inventory is sent.
- **The ISBN only** goes to Open Library (openlibrary.org), for books and
  graphic novels. Set `MEDIA_AUTOFILL_BOOK_LOOKUP=none` to turn this off.
- Scan photos wait on your server in `$MEDIA_DATA_DIR/pending` until the title
  is added, and are deleted after a day if it never is.

## Your own service

To use another model, such as one running on your own hardware, set
`MEDIA_AUTOFILL` to its URL. The server sends:

```
POST <url>
Authorization: Bearer <token>          (when configured)
Content-Type: multipart/form-data

category   film_tv, book, graphic_novel, video_game or other
schema     JSON Schema the answer must match (built from the category's fields)
front      image file (when given)
back       image file (when given)
spine      image file (when given)
```

Answer `200` with JSON matching the schema:

```json
{
  "work": {"title": "Blade Runner", "year": 1982, "creators": ["Ridley Scott"], "kind": "film"},
  "copy": {"format": "uhd_blu_ray", "discs": 2},
  "barcode": "5051892220026"
}
```

Use `null` for anything not visible. Unknown fields and values outside a
field's choices are dropped. Any other status is a failure, and its body is
shown to the person as the reason.
