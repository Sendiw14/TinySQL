import { connect, expect, run, STUDENTS, test, write } from "./support";

// Makes the pictures of the public site: SCREENSHOTS=1 pnpm --filter @tinysql/studio test screenshots
test.skip(!process.env.SCREENSHOTS, "only on request");
test.use({ viewport: { width: 1120, height: 700 }, deviceScaleFactor: 2 });

test("pictures for the site", async ({ page, serve }) => {
  const save = (name: string) => page.screenshot({ path: `../site/public/studio-${name}.png` });
  await page.goto("/studio/connect");
  await expect(page.getByLabel("Server address")).toBeVisible();
  await save("connect");
  await connect(page, await serve(STUDENTS));
  await run(page, "SELECT id, name, gpa, active, year\nFROM students\nORDER BY gpa DESC");
  await expect(page.getByRole("cell", { name: "Amara" })).toBeVisible();
  await save("result");
  await write(page, "SELECT name\nFROM students\nWHERE year = 2026 AND active = TRUE");
  await page.getByRole("button", { name: "Explain" }).click();
  await expect(page.getByText("Find rows through the secondary index")).toBeVisible();
  await save("plan");
});
