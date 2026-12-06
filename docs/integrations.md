# Integrations

Connect services you already use in **Settings → Integrations**. Their
addresses and keys are stored with your inventory, so they move with it. A
sync never deletes anything.

| Service | What happens |
| --- | --- |
| **Jellyfin**, **Emby** | Films and shows in your library are linked to the titles you own, with a "Play in Jellyfin" link. The report lists discs not in the library yet ("rip these"), and library titles with no disc recorded. |
| **OPDS** (Calibre content server, Calibre-Web, Kavita, Komga…) | Books and comics are linked. With *import*, titles you don't have yet are added as digital copies. |
| **Steam** | With *import*, owned games are added as digital copies with storefront Steam. Needs a Web API key and your SteamID64. |

## Matching

1. Provider ids first: TMDB, IMDb, ISBN, Steam app id.
2. Otherwise an exact title match (after normalising case and punctuation)
   in the same category, and the same year when both are known. If several
   titles match, none is linked, so you can sort it out.

Links are kept in each work's `external_ids` as `<kind>:<integration id>` →
the service's id, so they are part of every export.

## Running a sync

- Web: **Sync now** on the integration.
- Server, for cron or a systemd timer: `media-server sync` (all) or
  `media-server sync 2 --import`.
- CLI: `media integrations sync 2 --import`.
- API: `POST /api/v1/integrations/2/sync?import=true`.

Integrations need outbound network access (the `net` cargo feature, on by
default).

## Next candidates

Plex, Audiobookshelf and RomM would fit the same small interface in
`crates/media-core/src/integrations.rs` (`test_connection`, `fetch`, `item_url`).
