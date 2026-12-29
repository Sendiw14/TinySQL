import { AxeBuilder } from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { connect, editor, expect, run, STUDENTS, test, write } from "./support";

const result = (page: Page) => page.getByRole("region", { name: "Result", exact: true });
const grid = (page: Page) => page.getByRole("table", { name: "Query result" });

test("connects with the token, keeps it in memory only and forgets it on reload", async ({ page, serve }) => {
  const server = await serve(STUDENTS);
  const hosts = new Set<string>();
  page.on("request", (r) => hosts.add(new URL(r.url()).hostname));
  await page.goto("/");
  await expect(page).toHaveURL(/\/studio\/connect$/);
  await expect(page.getByLabel("Token", { exact: true })).toBeFocused();

  await page.getByLabel("Server address").fill(String(server.port));
  await page.getByLabel("Token", { exact: true }).fill("wrong");
  await page.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(page.getByRole("alert").filter({ hasText: "The token does not match" })).toBeVisible();

  await page.getByRole("button", { name: "Show token" }).click();
  await expect(page.getByLabel("Token", { exact: true })).toHaveAttribute("type", "text");
  await connect(page, server);
  await expect(page.getByText("Connected")).toBeVisible();
  const stored = await page.evaluate(async () =>
    JSON.stringify([
      { ...localStorage },
      { ...sessionStorage },
      document.cookie,
      await indexedDB.databases(),
    ]),
  );
  expect(stored).not.toContain(server.token);
  await page.getByRole("link", { name: "Settings" }).click();
  await expect(page.getByText("In memory, not shown")).toBeVisible();
  expect(await page.content()).not.toContain(server.token);
  expect([...hosts]).toEqual(["127.0.0.1"]);

  await page.reload();
  await expect(page.getByRole("heading", { name: "Connect to your database" })).toBeVisible();
});

test("journey: create, insert, select, update with review, explain, inspect, disconnect", async ({
  page,
  serve,
}) => {
  await connect(page, await serve(""));
  await page.getByRole("button", { name: "Write a CREATE TABLE example" }).click();
  await editor(page).press("ControlOrMeta+Enter");
  await expect(result(page)).toContainText("Created table students");
  await run(page, "INSERT INTO students (id, name, year) VALUES (1, 'Amara', 2026);");
  await expect(result(page)).toContainText("1 row changed and saved");
  await run(page, "SELECT * FROM students;");
  await expect(grid(page).getByRole("row").nth(1)).toHaveText("1Amara2026");
  await expect(result(page)).toContainText(/Server \d+\.\d\d ms/);

  await run(page, "/* why */ UPDATE students SET year = 2030 WHERE id = 1");
  const dialog = page.getByRole("dialog", { name: "This will change data" });
  await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(result(page)).not.toContainText("changed and saved");
  await page.getByRole("button", { name: "Run", exact: true }).click();
  await dialog.getByRole("button", { name: "Run and change data" }).click();
  await expect(result(page)).toContainText("1 row changed and saved");
  await run(page, "SELECT COUNT(*) FROM students WHERE year = 2030");
  await expect(grid(page).getByRole("cell")).toHaveText("1");

  await run(page, "CREATE INDEX by_year ON students (year)");
  await expect(result(page)).toContainText("Created index by_year");
  await write(page, "SELECT name FROM students WHERE year = 2030 ORDER BY name LIMIT 5");
  await page.getByRole("button", { name: "Explain" }).click();
  await expect(result(page)).toContainText("Find rows through the secondary index");
  await expect(result(page)).toContainText("students.year = 2030");

  await page.getByRole("link", { name: "Indexes" }).click();
  await expect(page.getByText("by_year on year")).toBeVisible();
  await page.getByRole("link", { name: "Tables", exact: true }).click();
  await page.getByRole("main").getByRole("link", { name: "students" }).click();
  await expect(page.getByRole("row", { name: /^id INTEGER No Primary key/ })).toBeVisible();
  await expect(page.getByRole("table", { name: "First rows of students" })).toContainText("Amara");
  await page.getByRole("button", { name: "Count rows" }).click();
  await expect(page.getByText("1 row in the table")).toBeVisible();
  await page.getByRole("button", { name: "Disconnect" }).click();
  await expect(page).toHaveURL(/\/studio\/connect$/);
});

test("marks the exact text of an error, also after non-ASCII text and in EXPLAIN", async ({
  page,
  serve,
}) => {
  await connect(page, await serve(STUDENTS));
  const sql = "SELECT name\nFROM students WHERE name = 'é漢' AND nope = 1";
  for (const button of ["Run", "Explain"]) {
    await write(page, sql);
    await page.getByRole("button", { name: button, exact: true }).click();
    await expect(result(page).getByRole("alert")).toContainText("UNKNOWN_COLUMN");
    await expect(result(page).locator("mark")).toHaveText("nope");
    await expect(page.locator(".sql-error")).toHaveText("nope");
  }
  await run(page, "SELECT * FROM students JOIN x");
  await expect(result(page).locator("mark")).toHaveText("JOIN");
  await expect(editor(page)).toBeVisible();
});

test("shows every value exactly and never runs text as markup", async ({ page, serve }) => {
  const evil = "<img src=x onerror=\"document.title=''hacked''\">";
  await connect(
    page,
    await serve(`CREATE TABLE v (id INTEGER PRIMARY KEY, r REAL, t TEXT, b BOOLEAN);
      INSERT INTO v (id, r, t, b) VALUES (-9223372036854775808, 3.0, '${evil}', TRUE);
      INSERT INTO v (id, t) VALUES (9007199254740993, '');
      INSERT INTO v (id, r, b) VALUES (9223372036854775807, 0.1, FALSE);`),
  );
  await run(page, "SELECT * FROM v ORDER BY id");
  const rows = grid(page).getByRole("row");
  await expect(rows.nth(1)).toHaveText(`-92233720368547758083.0${evil.replaceAll("''", "'")}TRUE`);
  await expect(rows.nth(2)).toHaveText("9007199254740993NULLempty textNULL");
  await expect(rows.nth(3)).toHaveText("92233720368547758070.1NULLFALSE");
  await expect(page).toHaveTitle(/TINYSQL Studio/);
  await expect(page.locator("img")).toHaveCount(0);
});

test("shows 10,000 rows in pages and explains the row limit", async ({ page, serve }) => {
  const inserts = Array.from({ length: 10_001 }, (_, i) => `INSERT INTO n (id) VALUES (${i + 1});`).join(
    "\n",
  );
  await connect(page, await serve(`CREATE TABLE n (id INTEGER PRIMARY KEY);\nBEGIN;\n${inserts}\nCOMMIT;`));
  await write(page, "SELECT * FROM n ORDER BY id LIMIT 10000");
  const started = Date.now();
  await page.getByRole("button", { name: "Run", exact: true }).click();
  await expect(result(page)).toContainText("Rows 1 to 200 of 10,000");
  const elapsed = Date.now() - started;
  test.info().annotations.push({ type: "10,000 rows, click to shown", description: `${elapsed} ms` });
  expect(elapsed).toBeLessThan(2000);
  await page.getByRole("button", { name: "Next" }).click();
  await expect(grid(page).getByRole("row").nth(1)).toHaveText("201");
  await run(page, "SELECT * FROM n");
  await expect(result(page).getByRole("alert")).toContainText("LIMIT_RESULT_ROWS");
});

test("an uncertain commit never offers a retry", async ({ page, failing }) => {
  await connect(page, failing);
  failing.set("uncertain");
  await run(page, "INSERT INTO t (id) VALUES (1)");
  const alert = result(page).getByRole("alert");
  await expect(alert).toContainText("This change may or may not be saved");
  await expect(alert).toContainText("Do not run the statement again yet");
  await expect(alert.getByRole("button")).toHaveCount(0);
  await expect(page.getByText("Restart needed")).toBeVisible();
  await expect(page.getByText("The server refuses all statements until it restarts")).toBeVisible();
});

test("a committed change with a failed checkpoint is reported as saved", async ({ page, failing }) => {
  await connect(page, failing);
  failing.set("degraded");
  await run(page, "INSERT INTO t (id) VALUES (1)");
  await expect(result(page)).toContainText("1 row changed and saved");
  await expect(result(page).getByRole("alert")).toContainText("COMMITTED_CHECKPOINT_DEGRADED");
  await expect(page.getByText("Read only", { exact: true })).toBeVisible();
  await run(page, "INSERT INTO t (id) VALUES (2)");
  await expect(result(page).getByRole("alert")).toContainText("READ_ONLY_DEGRADED");
  await expect(result(page)).toContainText("Nothing was changed.");
});

test("a full disk is reported as not saved", async ({ page, failing }) => {
  await connect(page, failing);
  failing.set("full");
  await run(page, "INSERT INTO t (id) VALUES (1)");
  await expect(result(page).getByRole("alert")).toContainText("NO_SPACE");
  await expect(result(page)).toContainText("Nothing was changed.");
});

test("a double click runs a change once, and stopping the wait does not claim an undo", async ({
  page,
  failing,
}) => {
  await connect(page, failing);
  failing.set("blocked");
  let sent = 0;
  page.on("request", (r) => {
    if (r.method() === "POST") sent += 1;
  });
  await write(page, "INSERT INTO t (id) VALUES (1)");
  await page.getByRole("button", { name: "Run", exact: true }).dblclick();
  await expect(page.getByText("Waiting for the server…")).toBeVisible();
  await expect(page.getByRole("button", { name: "Run", exact: true })).toBeDisabled();
  await editor(page).press("ControlOrMeta+Enter");
  expect(sent).toBe(1);
  await page.getByRole("button", { name: "Stop waiting" }).click();
  await expect(result(page).getByRole("alert")).toContainText("Stopping the wait does not undo it");
  failing.set("normal");
  await run(page, "SELECT COUNT(*) FROM t");
  await expect(grid(page).getByRole("cell")).toHaveText("1");
});

test("explains a stopped server, reconnects, and asks for the new token after a restart", async ({
  page,
  serve,
}) => {
  const server = await serve(STUDENTS);
  await connect(page, server);
  await server.stop();
  await run(page, "INSERT INTO students (id, name, active) VALUES (9, 'Zed', TRUE)");
  await expect(result(page).getByRole("alert")).toContainText("This change may or may not be saved");
  await run(page, "SELECT * FROM students");
  await expect(result(page).getByRole("alert")).toContainText("NO_ANSWER");
  await expect(page.getByText("Server not answering")).toBeVisible();

  await server.start(server.port);
  await page.getByRole("button", { name: "Try again" }).click();
  await expect(page.getByText("The server restarted, so the old token no longer works.")).toBeVisible();
  await connect(page, server);
  await expect(editor(page)).toHaveText("SELECT * FROM students");
  await run(page, "SELECT * FROM students");
  await expect(result(page)).toContainText("3 rows");
});

test("says what to do when no server runs", async ({ page }) => {
  await page.goto("/studio/connect");
  await page.getByLabel("Server address").fill("9");
  await page.getByLabel("Token", { exact: true }).fill("x");
  await page.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(page.getByRole("alert").filter({ hasText: "No answer from 127.0.0.1:9" })).toBeVisible();
});

test("history is off until asked for and is deleted when turned off", async ({ page, serve }) => {
  await connect(page, await serve(STUDENTS));
  await run(page, "SELECT id FROM students");
  await expect(result(page)).toContainText("3 rows");
  await page.getByRole("link", { name: "Insights" }).click();
  await expect(page.getByText("Recording is off.")).toBeVisible();
  await page.getByRole("checkbox").check();
  await page.getByRole("link", { name: "Workspace", exact: true }).click();
  await run(page, "SELECT name FROM students");
  await expect(result(page)).toContainText("3 rows");
  await page.getByRole("link", { name: "Insights" }).click();
  await expect(page.getByRole("table")).toContainText("SELECT name FROM students");
  await page.getByRole("checkbox").uncheck();
  await expect(page.getByText("Recording is off.")).toBeVisible();
});

test("works with the plain text field and the keyboard alone", async ({ page, serve }) => {
  await connect(page, await serve(STUDENTS));
  await page.getByRole("link", { name: "Settings" }).click();
  await page.getByRole("radio", { name: /Plain text field/ }).check();
  await page.getByRole("link", { name: "Workspace", exact: true }).click();
  await editor(page).focus();
  await page.keyboard.type("SELECT * FROM students");
  await page.keyboard.press("Tab");
  await expect(page.getByRole("button", { name: "Run", exact: true })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(result(page)).toContainText("3 rows");
  await editor(page).press("ControlOrMeta+Enter");
  await expect(editor(page)).toBeFocused();
});

test("Tab leaves the code editor", async ({ page, serve }) => {
  await connect(page, await serve(STUDENTS));
  await write(page, "SELECT * FROM students");
  await editor(page).press("Tab");
  await expect(page.getByRole("button", { name: "Run", exact: true })).toBeFocused();
});

test("unknown pages and tables lead back", async ({ page, serve }) => {
  expect((await page.goto("/nope"))?.status()).toBe(404);
  await expect(page.getByRole("link", { name: "Back to workspace" })).toBeVisible();
  await connect(page, await serve(STUDENTS));
  // A full page load would forget the token, so this uses the router that Next.js puts on the window.
  await page.evaluate(() => {
    const { next } = window as unknown as { next: { router: { push: (url: string) => void } } };
    next.router.push("/studio/tables/students%3B%20DELETE");
  });
  await expect(page.getByRole("heading", { name: "Table not found" })).toBeVisible();
});

const PAGES = ["Workspace", "Tables", "Indexes", "Insights", "Settings", "students"];

for (const width of [320, 375, 768, 1024, 1440]) {
  test(`every page fits and passes axe at ${width} px`, async ({ page, serve }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width, height: 800 });
    const check = async (name: string) => {
      const wide = await page.evaluate(() => document.documentElement.scrollWidth - innerWidth);
      expect(wide, `${name} scrolls sideways`).toBeLessThanOrEqual(0);
      const { violations } = await new AxeBuilder({ page })
        .withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"])
        .analyze();
      expect(
        violations.map((v) => [v.id, v.nodes.map((n) => n.target)]),
        name,
      ).toEqual([]);
      await page.screenshot({ path: `test-results/pages/${name}-${width}.png` });
    };
    await page.goto("/studio/connect");
    await check("connect");
    await connect(page, await serve(STUDENTS));
    await run(page, "SELECT * FROM students WHERE nope = 1");
    await expect(result(page).getByRole("alert")).toBeVisible();
    await check("error");
    if (width < 768) await page.getByRole("button", { name: "Editor", exact: true }).click();
    await run(page, "SELECT * FROM students");
    await expect(grid(page)).toBeVisible();
    await check("result");
    for (const name of PAGES) {
      if (width < 768) {
        await page.getByRole("button", { name: "Open menu" }).click();
        await expect(page.getByRole("button", { name: "Close menu" })).toBeFocused();
        if (name === "Tables") {
          await check("menu");
          await page.keyboard.press("Escape");
          await expect(page.getByRole("button", { name: "Open menu" })).toBeFocused();
          await page.getByRole("button", { name: "Open menu" }).click();
        }
      }
      await page.getByRole("link", { name, exact: true }).filter({ visible: true }).first().click();
      await expect(page.getByRole("heading", { name, level: 1 })).toBeVisible();
      if (name === "students")
        await expect(page.getByRole("table", { name: "First rows of students" })).toBeVisible();
      await check(name);
    }
  });
}
