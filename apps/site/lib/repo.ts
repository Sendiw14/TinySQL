import { readFileSync } from "node:fs";
import { join } from "node:path";

// Read at build time, so these pages cannot say something else than the repository does.
const read = (path: string) => readFileSync(join(process.cwd(), "../..", path), "utf8");

export const demoSql = read("examples/demo.sql").trimEnd();
export const demoOutput = read("apps/site/content/demo-output.txt").trimEnd();
export const reopenOutput = read("apps/site/content/reopen-output.txt").trimEnd();

export function grammar() {
  const found = /```ebnf\n([\s\S]*?)```/.exec(read("docs/implementation/master-prompt.md"))?.[1];
  if (!found) throw new Error("the grammar is missing from the specification");
  return found.trimEnd();
}

export function errorCodes() {
  const rows = [...read("docs/error-codes.md").matchAll(/^\| (\w+) \| ([A-Z_0-9]+) \| (.+) \|$/gm)];
  if (rows.length === 0) throw new Error("no error codes found");
  return rows.map(([, category = "", code = "", meaning = ""]) => ({ category, code, meaning }));
}

type Fixture = {
  request: { method: string; path: string; headers: Record<string, string>; body?: unknown };
  status: number;
  body?: unknown;
};
export const fixture = (name: string): Fixture => JSON.parse(read(`docs/api/fixtures/${name}.json`));
