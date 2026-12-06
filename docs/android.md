# Android app

A Kotlin and Jetpack Compose app in `android/`, for Android 8.0 (API 26) and
newer. It talks to any Media Inventory server through the [API](api.md).

- **Connect:** server address and an API token (Settings → API tokens on the
  server). The token is encrypted with a key kept in the Android Keystore and
  is excluded from backups.
- **Browse** by category, **search** (typos are fine).
- **Title page:** details, every copy with its photos and their descriptions,
  "Take a photo of copy N" (camera, no storage permission needed), add another
  copy or format, delete with confirmation.
- **Add** titles and copies with forms built from the server's
  `GET /categories`, so new fields appear without an app update. Validation
  errors from the server appear on the right fields.
- **Export** the full archive through the share sheet.

Design: stock Material 3 with the system's dynamic colours, no custom
branding. Accessibility notes are in [accessibility.md](accessibility.md).

## Building

Use Android Studio, or:

```bash
cd android && ./gradlew testDebugUnitTest assembleDebug
```

This needs JDK 17 or newer and the Android SDK (`ANDROID_HOME`) with platform
`android-37.2`. The APK is `android/app/build/outputs/apk/debug/app-debug.apk`.
Instrumented accessibility tests need a device or emulator:
`./gradlew connectedDebugAndroidTest`.

For a server on your computer, an emulator reaches it at `http://10.0.2.2:8080`.
Plain `http://` is allowed only for `localhost`, the emulator's `10.0.2.2`, and
names ending in `.local`, `.lan` or `.home.arpa` (see
`res/xml/network_security_config.xml`); use HTTPS everywhere else.
