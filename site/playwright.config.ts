import { defineConfig, devices } from '@playwright/test'

const origin = (process.env.SITE_ORIGIN ?? 'http://127.0.0.1:4173').replace(/\/$/, '')
const base = process.env.SITE_BASE ?? '/briskmic/'
const baseURL = `${origin}${base}`

export default defineConfig({
  testDir: './tests/e2e',
  fullyParallel: false,
  workers: 1,
  timeout: 45_000,
  expect: { timeout: 8_000 },
  reporter: [['list']],
  use: {
    baseURL,
    trace: 'retain-on-failure',
    screenshot: 'only-on-failure',
  },
  projects: [
    { name: 'chromium', use: { ...devices['Desktop Chrome'] } },
    { name: 'firefox', use: { ...devices['Desktop Firefox'] } },
    { name: 'webkit', use: { ...devices['Desktop Safari'] } },
  ],
  webServer: {
    command: './node_modules/.bin/tsx scripts/preview.ts',
    url: baseURL,
    reuseExistingServer: false,
    timeout: 30_000,
    env: {
      ...process.env,
      SITE_ORIGIN: origin,
      SITE_BASE: base,
    },
  },
})
