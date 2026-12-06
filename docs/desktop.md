# Desktop app

`media-desktop` is a native window around the same accessible pages as the web
app, using the operating system's own web view (WebView2 on Windows, WKWebView
on macOS, WebKitGTK on Linux), so screen readers and system settings work as
they do in the browser. It needs no server and no internet connection.

```bash
cargo run --release -p media-desktop
```

Linux needs WebKitGTK to build (`libwebkit2gtk-4.1-dev` on Debian/Ubuntu);
Windows and macOS need nothing extra.

## How it works

- It runs the server inside the app on `127.0.0.1`, on a random port.
- A secret made at each launch is required on every request (as a cookie), so
  other programs on the computer and your browser cannot use that server.
- The window only shows the app's own pages. Other links open in your
  browser. Exports are saved to your Downloads folder.
- No scripts are injected and there is no bridge between the page and the
  app; the window title follows each page's title.

## Where data is kept

| System | Folder |
| --- | --- |
| Windows | `%APPDATA%\Media Inventory` |
| macOS | `~/Library/Application Support/Media Inventory` |
| Linux | `$XDG_DATA_HOME/media-inventory` (usually `~/.local/share/media-inventory`) |

To use a server instead (for example the one at home), create
`desktop.json` in the configuration folder the `media` CLI also uses
(`%APPDATA%\media-inventory`, `~/Library/Application Support/media-inventory`
or `$XDG_CONFIG_HOME/media-inventory`, usually `~/.config/media-inventory`):

```json
{ "store": "https://media.example.com", "token_file": "/home/me/.media-token" }
```

`cover_generator` can be set the same way. To move local data to a server, use
Export and then Import on the server, or `media-server migrate`.
