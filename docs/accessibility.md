# Accessibility

Target: **WCAG 2.2 level AA** everywhere, AAA where practical (44px targets,
no time limits, no motion). The running app has a statement at `/accessibility`.

## How the apps are built

- **Web (and desktop, which shows the same pages):** semantic HTML, the
  browser's own colours, fonts and controls, and no JavaScript at all (the CSP
  is `default-src 'none'`). Every page has one `h1`, landmarks, a skip link and
  a unique `<title>`. Forms have visible labels, hints tied with
  `aria-describedby`, and an error summary linking to each field. Status
  messages are live regions. CSS adds layout, 44px targets, visible focus,
  `forced-colors` and `prefers-reduced-motion` support, nothing else.
- **Android:** stock Material 3 with dynamic colour, headings and live regions
  marked in semantics, radio groups and merged rows for TalkBack, 48dp targets,
  and layouts that scroll at 200% font size.
- **iOS:** stock SwiftUI lists and forms, so VoiceOver, Dynamic Type, Bold
  Text and Increase Contrast work as in Apple's own apps. Status messages are
  announced, rows read as one item, field hints and errors are spoken with
  their field, and deleting asks first.
- **CLI:** plain aligned text, no colour, spinners or box drawing; `--json` for
  scripts. **MCP:** lets people work with the inventory through an AI assistant
  in plain language.
- **Content:** photos have editable descriptions (a sensible default
  otherwise). Film and TV copies record SDH subtitles and audio description,
  and both are filters, so deaf and blind people can find media they can use.
  Nothing in the app uses sound or video.

## Automated tests (`tests/a11y`)

Playwright drives the real server in Chromium:

- `journey.spec.ts`: with **JavaScript off** and **keyboard only**, add a film
  with a DVD and a 4K copy, edit it, add a photo, make and accept a cover,
  filter, search, export and delete.
- `pages.spec.ts`: axe-core (WCAG 2.0/2.1/2.2 A and AA plus best practices) on
  25 pages and states: empty, filled, every error state, settings, API
  reference. axe needs to inject a script, so only this check turns JavaScript on.
- `layout.spec.ts`: 320px reflow without sideways scrolling, the WCAG
  text-spacing override, and a 44px minimum size for every control.
- `responsive.spec.ts`: no sideways scrolling at phone and tablet widths
  (360, 390, 768 and 1024px), axe at each width, results shown as stacked
  rows on phones while screen readers still get a table with headers, and
  result pages walked by keyboard with JavaScript off.

```bash
cd tests/a11y && npm ci && npm test
```

On a machine with its own Chromium, set `CHROMIUM_PATH` to use it.

Android: `AccessibilityTest` runs the Accessibility Test Framework checks
(touch target size, labels, contrast) on an emulator in CI
(`./gradlew connectedDebugAndroidTest`).

iOS: `AccessibilityTests` runs Xcode's accessibility audit (labels, contrast,
hit areas, Dynamic Type, clipped text) on a simulator in CI, including at the
largest accessibility text size.

## Manual test script

Automated tools find roughly a third of problems. Before a release, go through
this with each setup below: **add a book with a genre, add a second copy,
fix a validation error, add a photo with a description, filter by category,
search with a typo, export, delete a title.**

| Setup | Check especially |
| --- | --- |
| NVDA + Firefox (Windows) | Error summary is announced and its links move focus to fields; radio groups announce their legend |
| JAWS + Chrome (Windows) | Tables (inventory list) read headers; form hints read with fields |
| VoiceOver + Safari (macOS) | Rotor lists headings and landmarks sensibly; the desktop app reads the same |
| VoiceOver (iOS), TalkBack (Android) in the browser | Camera upload button is labelled; nothing needs a gesture without an alternative |
| TalkBack with the Android app | Headings navigation, status messages read once, radio groups, delete confirmation |
| Windows high contrast / forced colours | Focus, borders, current tab and errors still visible |
| 200% and 400% zoom, 320px wide | No sideways scrolling except inside wide tables; nothing overlaps |
| Keyboard only | Visible focus everywhere, logical order, no traps, skip link works |
| Voice control (Voice Access, Dragon) | Every control can be named by its visible label |
| Android font size 200% | All text fits; buttons stay reachable |

Record problems as issues with the page, steps, browser and assistive
technology used.
