import { defineConfig, devices } from "@playwright/test";

/** Set SITE_PORT if another program uses the default port. */
const port = process.env.SITE_PORT ?? "3201";
const origin = `http://127.0.0.1:${port}`;

export default defineConfig({
  testDir: "tests",
  fullyParallel: true,
  workers: 4,
  forbidOnly: !!process.env.CI,
  reporter: "list",
  use: { ...devices["Desktop Chrome"], baseURL: origin, trace: "retain-on-failure" },
  // Serves the files exactly as they will be uploaded. Needs `pnpm build` first.
  webServer: {
    command: `node tests/serve.mjs ${port}`,
    url: origin,
    reuseExistingServer: false,
  },
});
