import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";
import { DOCS, NAV, REPO } from "../lib/site";

const PAGES = [...NAV.map(([href]) => href as string), ...DOCS.map((d) => `/docs/${d.slug}/`)];
const root = join(import.meta.dirname, "../../..");

for (const path of PAGES) {
  test(`${path} is accessible and fits at every width`, async ({ page }) => {
    const errors: string[] = [];
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
    // Finished states only: the check would measure half-drawn bars.
    await page.emulateMedia({ reducedMotion: "reduce" });
    for (const width of [320, 375, 768, 1024, 1440]) {
      await page.setViewportSize({ width, height: 900 });
      await page.goto(path);
      const { violations } = await new AxeBuilder({ page })
        .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"])
        .analyze();
      expect(
        violations.map((v) => [v.id, v.nodes.map((n) => n.target)]),
        `${width}px`,
      ).toEqual([]);
      const overflow = await page.evaluate(
        () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
      );
      expect(overflow, `${width}px scrolls sideways`).toBe(0);
      const name = path.replaceAll("/", "_");
      await page.screenshot({ path: `test-results/pages/${name}-${width}.png`, fullPage: true });
    }
    expect(errors).toEqual([]);
  });
}

test("every link leads somewhere", async ({ page, request }) => {
  const seen = new Set<string>();
  for (const path of PAGES) {
    await page.goto(path);
    const links = await page
      .locator("a[href]")
      .evaluateAll((all) => all.map((a) => (a as HTMLAnchorElement).href));
    for (const link of links) seen.add(link);
  }
  const origin = new URL(page.url()).origin;
  for (const link of seen) {
    const url = new URL(link);
    if (url.origin === origin) {
      const answer = await request.get(url.pathname);
      expect(answer.status(), link).toBe(200);
      if (url.hash) expect(await answer.text(), link).toContain(`id="${url.hash.slice(1)}"`);
    } else if (link.startsWith(`${REPO}/blob/main/`)) {
      // Checked in this checkout: the page and the file it names are published together.
      expect(existsSync(join(root, link.slice(`${REPO}/blob/main/`.length))), link).toBe(true);
    } else {
      expect(link.startsWith(REPO) || link.startsWith("https://rustup.rs"), link).toBe(true);
    }
  }
});

test("each page has its own title, description and address", async ({ page, request }) => {
  const titles = new Set<string>();
  const descriptions = new Set<string | null>();
  for (const path of PAGES) {
    await page.goto(path);
    titles.add(await page.title());
    descriptions.add(await page.locator('meta[name="description"]').getAttribute("content"));
    const canonical = await page.locator('link[rel="canonical"]').getAttribute("href");
    expect(new URL(canonical ?? "").pathname).toBe(path);
    const image = await page.locator('meta[property="og:image"]').getAttribute("content");
    expect((await request.get(new URL(image ?? "").pathname)).status()).toBe(200);
    await expect(page.getByRole("heading", { level: 1 })).toHaveCount(1);
  }
  expect(titles.size).toBe(PAGES.length);
  expect(descriptions.size).toBe(PAGES.length);
});

test("sitemap, robots and the 404 page", async ({ request }) => {
  const map = await (await request.get("/sitemap.xml")).text();
  const listed = [...map.matchAll(/<loc>(.*?)<\/loc>/g)].map((m) => new URL(m[1] ?? "").pathname);
  expect(listed.sort()).toEqual([...PAGES].sort());
  expect(await (await request.get("/robots.txt")).text()).toContain("/sitemap.xml");
  const missing = await request.get("/nothing/");
  expect(missing.status()).toBe(404);
  expect(await missing.text()).toContain("No page has this address");
});

// ADR-09: the public site never talks to the user's computer or to any other host.
test("pages request nothing outside the site", async ({ page, baseURL }) => {
  const outside: string[] = [];
  page.on("request", (r) => {
    if (!r.url().startsWith(baseURL ?? "") && !r.url().startsWith("data:")) outside.push(r.url());
  });
  for (const path of PAGES) {
    await page.goto(path, { waitUntil: "networkidle" });
    const blocked = await page.evaluate(() =>
      fetch("http://127.0.0.1:8787/v1/health").then(
        () => false,
        () => true,
      ),
    );
    expect(blocked, "the policy must block this").toBe(true);
  }
  expect(outside).toEqual([]);
  expect(await page.evaluate(() => [localStorage.length, document.cookie])).toEqual([0, ""]);
});

test.describe("without JavaScript", () => {
  test.use({ javaScriptEnabled: false });
  test("every step of the explanations is readable", async ({ page }) => {
    await page.goto("/");
    const steps = page.locator(".steps > li");
    expect(await steps.count()).toBeGreaterThan(4);
    for (const step of await steps.all()) await expect(step).toBeVisible();
    await expect(page.getByRole("button", { name: "Next" }).first()).toBeHidden();
    await page.getByRole("link", { name: "Docs", exact: true }).first().click();
    await expect(page.getByRole("heading", { level: 1 })).toHaveText("Docs");
  });
});

test("the reader controls the steps", async ({ page }) => {
  await page.goto("/");
  const story = page.getByRole("region", { name: /query/i }).first();
  await expect(story.getByRole("status")).toContainText("Step 1");
  await expect(story.getByRole("button", { name: "Previous" })).toBeDisabled();
  await story.getByRole("button", { name: "Next" }).focus();
  await page.keyboard.press("Enter");
  await expect(story.getByRole("status")).toContainText("Step 2");
  await expect(story.locator(".steps > li").nth(1)).toBeVisible();
  await expect(story.locator(".steps > li").nth(0)).toBeHidden();
});

test("reduced motion stops all animation", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/");
  const longest = await page.evaluate(() =>
    Math.max(0, ...document.getAnimations().map((a) => Number(a.effect?.getComputedTiming().duration ?? 0))),
  );
  expect(longest).toBeLessThanOrEqual(1);
});

test("the skip link comes first", async ({ page }) => {
  await page.goto("/docs/api/");
  await page.keyboard.press("Tab");
  const skip = page.getByRole("link", { name: /skip/i });
  await expect(skip).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/#/);
});

test("outputs on the pages are the recorded ones", async ({ page }) => {
  await page.goto("/");
  const recorded = readFileSync(join(root, "apps/site/content/demo-output.txt"), "utf8").trimEnd();
  expect(await page.locator("pre").allTextContents()).toContain(recorded);
});
