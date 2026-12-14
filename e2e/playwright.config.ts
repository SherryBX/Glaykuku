import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: '.',
  timeout: 30_000,
  retries: 0,
  workers: 1,
  reporter: 'list',
  use: {
    baseURL: 'http://127.0.0.1:1422',
    channel: 'msedge',
    headless: true,
    viewport: { width: 760, height: 136 },
    deviceScaleFactor: 1,
  },
  webServer: {
    command: 'pnpm --filter desktop exec vite --host 127.0.0.1 --port 1422 --strictPort',
    url: 'http://127.0.0.1:1422',
    reuseExistingServer: false,
    timeout: 30_000,
  },
});
