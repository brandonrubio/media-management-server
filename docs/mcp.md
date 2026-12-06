# Using your inventory from AI assistants (MCP)

`media-mcp` is a [Model Context Protocol](https://modelcontextprotocol.io)
server. It lets assistants such as Claude search your inventory, add titles
and copies, attach photos and more. It runs on your computer and talks to
the assistant over standard input and output. Your data goes only to the
data source you choose.

## Setup

Choose the data the same way as for the [CLI](cli.md): `--store` for a local
database, `--server` with `--token-file` for a server, or the server saved by
`media login`.

**Start read-only.** With `--read-only` the assistant can only search and
read. Give it a read-only API token as well, so the server also refuses
changes.

Claude Code:

```bash
claude mcp add media -- media-mcp --read-only --server https://media.example.com --token-file /home/me/.media-token
```

Claude Desktop and other clients take a JSON configuration like:

```json
{
  "mcpServers": {
    "media": {
      "command": "media-mcp",
      "args": ["--read-only", "--store", "sqlite:///home/me/media/media.sqlite3"]
    }
  }
}
```

Leave out `--read-only` once you are happy for the assistant to make
changes. The delete tools are marked destructive, so clients ask you before
using them.

## Tools

| Tool | Changes data | What it does |
|---|---|---|
| `search_media` | no | Search or list titles with filters (typos tolerated) |
| `get_work` | no | One title with copies, photos and covers |
| `get_facets` | no | Counts by category, format, platform, store, genre |
| `get_categories` | no | Every category's fields and allowed values |
| `create_work` | yes | Add a title, with copies |
| `update_work`, `update_copy` | yes | Change some fields (pass `version` to avoid overwriting) |
| `add_copy` | yes | Add another format or edition of a title |
| `add_photo` | yes | Attach an image file from this computer, with a description |
| `generate_cover` | yes | Make a cover from a photo, to be reviewed |
| `set_cover_status` | yes | Accept or reject a cover |
| `sync_integration` | yes | Sync with Jellyfin, Emby, OPDS or Steam |
| `export_archive` | yes (writes a file) | Export everything to a .tar file |
| `delete_work`, `delete_copy` | yes, destructive | Delete permanently |

Results contain a short text summary and the same JSON as the REST API
(`structuredContent`). Invalid input comes back as a tool error listing each
field, so the assistant can correct it.

## Resources

- `media://categories`: the field schema
- `media://works/{id}`: one title as JSON

Supported protocol revisions: 2025-06-18, 2025-03-26 and 2024-11-05.
