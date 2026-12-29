import { defineConfig, devices } from "@playwright/test";
import { STUDIO_PORT } from "./tests/support";

const origin = `http://127.0.0.1:${STUDIO_PORT}`;

export default defineConfig({
  testDir: "tests",
  fullyParallel: true,
  workers: 4,
  forbidOnly: !!process.env.CI,
  reporter: "list",
  use: { ...devices["Desktop Chrome"], baseURL: origin, trace: "retain-on-failure" },
  // Needs `pnpm build` and `cargo build -p tinysql-cli -p tinysql-server --bins --examples` first.
  webServer: {
    command: `pnpm exec next start -H 127.0.0.1 -p ${STUDIO_PORT}`,
    url: `${origin}/studio/connect`,
    reuseExistingServer: false,
  },
});
