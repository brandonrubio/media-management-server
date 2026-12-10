import { defineConfig } from '@playwright/test';

// The server under test: a fresh data folder, a cover generator and photo
// autofill that need no AI (so their flows can be tested), and a fixed port.
const PORT = Number(process.env.A11Y_PORT ?? 18190);

export default defineConfig({
  testDir: './specs',
  // One server with one database: run in order.
  workers: 1,
  fullyParallel: false,
  reporter: [['list']],
  use: {
    baseURL: `http://127.0.0.1:${PORT}`,
    // The app must work completely without JavaScript.
    javaScriptEnabled: false,
    launchOptions: process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {},
  },
  webServer: {
    command: 'rm -rf .data && cargo run --quiet -p media-server -- serve',
    url: `http://127.0.0.1:${PORT}/health`,
    timeout: 300_000,
    reuseExistingServer: false,
    env: {
      MEDIA_BIND: `127.0.0.1:${PORT}`,
      MEDIA_DATA_DIR: '.data',
      MEDIA_COVER_GENERATOR: 'passthrough',
      MEDIA_AUTOFILL: 'demo',
    },
  },
});
