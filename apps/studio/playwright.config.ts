import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "tests",
  fullyParallel: true,
  workers: 4,
  forbidOnly: !!process.env.CI,
  reporter: "list",
  use: { ...devices["Desktop Chrome"], baseURL: "http://127.0.0.1:3100", trace: "retain-on-failure" },
  // Needs `pnpm build` and `cargo build -p tinysql-cli -p tinysql-server --bins --examples` first.
  webServer: {
    command: "pnpm start",
    url: "http://127.0.0.1:3100/studio/connect",
    reuseExistingServer: false,
  },
});
