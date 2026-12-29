import { test } from "@playwright/test";

// Makes the picture that chat apps show for a link: SCREENSHOTS=1 pnpm --filter @tinysql/site test preview-image
test.skip(!process.env.SCREENSHOTS, "only on request");
test.use({ viewport: { width: 1200, height: 630 } });

test("preview image", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/");
  await page.screenshot({ path: "public/preview.png" });
});
