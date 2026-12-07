# iOS app

A Swift and SwiftUI app in `ios/` for iPhone and iPad on iOS 17 and newer. It
talks to any Media Inventory server through the [API](api.md), the same way
as the [Android app](android.md).

- **Connect:** server address and an API token (Settings → API tokens on the
  server). The token is kept in the Keychain, available only while the device
  is unlocked, and never synced to iCloud or restored to another device.
- **Browse** by category and **search** (typos are fine). Pull to refresh.
- **Title page:** details, cover, every copy with its photos and their
  descriptions, "Take a photo of copy N" (camera) or "Choose a photo" (photo
  library, no permission needed), add another copy or format, and delete with
  confirmation.
- **Add** titles and copies with forms built from the server's
  `GET /categories`, so new fields appear without an app update. Validation
  errors from the server appear on the right fields.
- **Export** the full archive through the share sheet (More → Export everything).

Design: stock SwiftUI lists and forms with the system's colours, no custom
branding. Accessibility notes are in [accessibility.md](accessibility.md).

## Building

This needs a Mac with Xcode 16 or newer and
[XcodeGen](https://github.com/yonaskolb/XcodeGen) (`brew install xcodegen`).
The Xcode project is generated from `ios/project.yml` and is not committed.

```bash
cd ios && xcodegen generate && open MediaInventory.xcodeproj
```

Run tests from Xcode (⌘U), or:

```bash
cd ios && xcodebuild test -scheme MediaInventory -destination 'platform=iOS Simulator,name=iPhone 16'
```

Simulator builds need no signing. To run on your own iPhone, choose your team
under Signing & Capabilities in Xcode (regenerating the project resets it), or
pass `DEVELOPMENT_TEAM=…` to `xcodebuild`.

The data layer (`MediaInventory/Data`, apart from the Keychain code) has no
Apple-only dependencies, so its unit tests also compile with Swift on Linux.

## Plain http://

App Transport Security allows plain `http://` only for local network names
(such as `nas.local`) and IP addresses, for a server at home. Use HTTPS
everywhere else. The first connection to a server on your network asks for
Local Network permission.

## In CI

The `ios` job in `.github/workflows/ci.yml` runs on a macOS runner. It
generates the project, builds for devices without signing, then runs the unit
tests and the accessibility audit on an iPhone simulator. The test results
(`.xcresult`) are uploaded as an artifact.
