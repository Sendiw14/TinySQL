import { type ChildProcess, execFileSync, spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { test as base, expect, type Page } from "@playwright/test";

const target = join(import.meta.dirname, "../../../target/debug");
const tinysql = join(target, "tinysql");

/** Set STUDIO_PORT if another program uses the default port. */
export const STUDIO_PORT = process.env.STUDIO_PORT ?? "3100";
const origin = `http://127.0.0.1:${STUDIO_PORT}`;
const otherPort = STUDIO_PORT !== "3100";

export const STUDENTS = `
CREATE TABLE students (id INTEGER PRIMARY KEY, name TEXT NOT NULL, gpa REAL, active BOOLEAN NOT NULL, year INTEGER);
CREATE INDEX by_year ON students (year);
INSERT INTO students (id, name, gpa, active, year) VALUES (1, 'Amara', 3.85, TRUE, 2026);
INSERT INTO students (id, name, active, year) VALUES (2, 'Bjorn', FALSE, 2025);
INSERT INTO students (id, name, gpa, active) VALUES (3, 'Chidi', 3.0, TRUE);
`;

/** The real `tinysql serve` on a real file. */
export class Server {
  private process: ChildProcess | null = null;
  port = 0;
  token = "";

  constructor(readonly file: string) {}

  async start(port = 0) {
    const origins = otherPort ? ["--studio-origin", origin] : [];
    this.process = spawn(tinysql, ["serve", this.file, "--port", String(port), ...origins], {
      stdio: ["ignore", "pipe", "ignore"],
    });
    for await (const line of createInterface({ input: this.process.stdout as NodeJS.ReadableStream })) {
      if (line.startsWith("TINYSQL API")) this.port = Number(line.split(":").at(-1));
      if (line.startsWith("Token")) {
        this.token = line.split(/\s+/).at(-1) ?? "";
        return this;
      }
    }
    throw new Error("the server did not start");
  }

  async stop() {
    const server = this.process;
    if (!server || server.exitCode !== null) return;
    const exit = new Promise((done) => server.once("exit", done));
    server.kill("SIGINT");
    await exit;
  }
}

/** The real server code with commits that fail on request (crates/tinysql-server/examples/failpoint_server.rs). */
export class FailpointServer {
  private process: ChildProcess;
  port = 0;
  token = "";

  constructor() {
    this.process = spawn(join(target, "examples/failpoint_server"), otherPort ? [origin] : [], {
      stdio: ["pipe", "pipe", "ignore"],
    });
  }

  async start() {
    for await (const line of createInterface({ input: this.process.stdout as NodeJS.ReadableStream })) {
      const [port, token] = line.split(" ");
      this.port = Number(port);
      this.token = token ?? "";
      return this;
    }
    throw new Error("the failpoint server did not start");
  }

  set(mode: "normal" | "uncertain" | "degraded" | "full" | "blocked") {
    this.process.stdin?.write(`${mode}\n`);
  }

  stop() {
    this.process.kill();
  }
}

type Fixtures = { serve: (sql: string) => Promise<Server>; failing: FailpointServer };

export const test = base.extend<Fixtures>({
  // biome-ignore lint/correctness/noEmptyPattern: Playwright requires a destructured first argument
  serve: async ({}, use) => {
    const directory = mkdtempSync(join(tmpdir(), "tinysql-studio-"));
    const servers: Server[] = [];
    await use(async (sql) => {
      const file = join(directory, `${servers.length}.tinydb`);
      execFileSync(tinysql, ["shell", "--create", file], { input: sql, maxBuffer: 1e8 });
      const server = new Server(file);
      servers.push(server);
      return server.start();
    });
    await Promise.all(servers.map((s) => s.stop()));
    rmSync(directory, { recursive: true });
  },
  // biome-ignore lint/correctness/noEmptyPattern: Playwright requires a destructured first argument
  failing: async ({}, use) => {
    const server = await new FailpointServer().start();
    await use(server);
    server.stop();
  },
});

export { expect };

export async function connect(page: Page, { port, token }: { port: number; token: string }) {
  if (!page.url().includes("/studio/connect")) await page.goto("/studio/connect");
  await page.getByLabel("Server address").fill(String(port));
  await page.getByLabel("Token", { exact: true }).fill(token);
  await page.getByRole("button", { name: "Connect", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Workspace", level: 1 })).toBeVisible();
}

export const editor = (page: Page) => page.getByRole("textbox", { name: "SQL statement" });

export async function write(page: Page, sql: string) {
  await editor(page).fill(sql);
}

export async function run(page: Page, sql: string) {
  await write(page, sql);
  await page.getByRole("button", { name: "Run", exact: true }).click();
}
