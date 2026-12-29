import Link from "next/link";
import { container } from "@/components/chrome";
import { CommitSteps } from "@/components/commit-steps";
import { DataTable } from "@/components/data-table";
import { PageFigure, RecordFigure, TreeFigure } from "@/components/figures";
import { Stepper } from "@/components/stepper";
import anatomy from "@/content/anatomy.json";
import { pageMetadata } from "@/lib/metadata";
import { source } from "@/lib/site";

export const metadata = pageMetadata(
  "/architecture/",
  "Architecture",
  "How TINYSQL turns text into a plan, finds rows in pages and trees, and survives a crash.",
);

const SECTIONS = [
  ["path", "The path of a statement"],
  ["plan", "Choosing a plan"],
  ["page", "Pages and rows"],
  ["tree", "Index trees"],
  ["commit", "Saving a change"],
  ["limits", "What the design gives up"],
  ["decisions", "Decisions on record"],
] as const;

const full = anatomy.trees[0]?.rows ?? 0;

export default function Architecture() {
  return (
    <div className={`${container} py-14`}>
      <h1 className="text-4xl font-semibold tracking-tight sm:text-5xl">Architecture</h1>
      <p className="mt-4 max-w-[60ch] text-lg text-ink-2">
        One library holds all of the database. The terminal command and the local server only pass statements
        to it and show what comes back.
      </p>
      <nav aria-label="On this page" className="mt-8 border-y border-hairline py-3">
        <ul className="flex flex-wrap gap-x-6">
          {SECTIONS.map(([id, title]) => (
            <li key={id}>
              <a
                href={`#${id}`}
                className="inline-block py-2 text-sm font-medium text-accent hover:underline"
              >
                {title}
              </a>
            </li>
          ))}
        </ul>
      </nav>

      <div className="prose mt-6 [&>h2]:mt-10">
        <h2 id="path">The path of a statement</h2>
        <p>
          Each stage hands a checked result to the next one. An error at any stage stops the statement before
          it changes anything.
        </p>
        <DataTable
          caption="Stages of a statement"
          head={["Stage", "Takes", "Gives", "Stops at"]}
          rows={[
            ["Lexer", "Bytes", "Tokens with positions", "Invalid UTF-8, open strings, unknown characters"],
            ["Parser", "Tokens", "A tree of the statement", "Anything outside the supported grammar"],
            [
              "Binder",
              "The tree and the catalog",
              "Column numbers and typed values",
              "Unknown names, wrong types",
            ],
            ["Planner", "The bound query", "One way to reach the rows", "Nothing: a full scan always works"],
            ["Executor", "The plan", "Rows, or a count of changed rows", "Constraints and limits"],
            ["Pager", "Page numbers", "Checked pages", "Damaged pages, a full disk"],
          ]}
        />

        <h2 id="plan">Choosing a plan</h2>
        <p>
          The planner has no statistics and does not pretend to. It takes the first rule that applies, so the
          same query always gets the same plan.
        </p>
        <ol>
          <li>A condition on the primary key: use the primary key tree.</li>
          <li>A condition on the indexed column: use the extra tree.</li>
          <li>Otherwise, and for every condition with OR at the top: read the whole table.</li>
        </ol>
        <p>
          Conditions the tree cannot answer are checked on each row it finds. <code>EXPLAIN</code> prints the
          choice without running the query. For <code>{anatomy.sql}</code> it prints:
        </p>
        <pre className="font-mono font-semibold">{anatomy.plan}</pre>

        <h2 id="page">Pages and rows</h2>
        <p>
          A database file is a row of pages, 4096 bytes each. Rows sit at the end of a page and grow toward
          its start. A small directory at the start says where each row is, so an index can say “page 2, slot
          6” and stay right even when other rows are added.
        </p>
        <p>
          This is page {anatomy.heap.page} of a table with {anatomy.table.rows} rows, drawn to scale from a
          real file:
        </p>
        <PageFigure />
        <p>And these are the bytes of the marked row, written in hexadecimal with the lowest byte first:</p>
        <RecordFigure />
        <p>
          A deleted row is only marked as deleted. Its space and its slot are never used again, so an old
          address can never point at a new row.{" "}
          <Link href="/docs/file-format/">See every field of the file</Link>
        </p>

        <h2 id="tree">Index trees</h2>
        <p>
          An index is a B+ tree. All keys are in the leaf pages, sorted, and the pages above only say which
          way to go. A primary key leaf has room for {full} keys. This is what the engine does when one more
          arrives:
        </p>
        <Stepper
          label="A leaf page splits"
          steps={[
            {
              name: `${full} rows, one full page`,
              body: <TreeFigure index={0} />,
            },
            {
              name: `Row ${full + 1}, the page splits`,
              body: <TreeFigure index={1} />,
            },
          ]}
        />
        <p>
          Every leaf stays the same distance from the root, so finding a key among a million takes a read of
          three pages. Leaves also point to their right neighbor, which makes ranges cheap.
        </p>

        <h2 id="commit">Saving a change</h2>
        <p>
          Changed pages stay in memory until the statement or transaction is complete. Then they are saved in
          this order. The example adds one row to a table with an extra index.
        </p>
        <CommitSteps />
        <p>
          <Link href="/docs/transactions/">Read about failures in each of these steps</Link>
        </p>

        <h2 id="limits">What the design gives up</h2>
        <ul>
          <li>Space is never reclaimed. A table with many updates grows until the file reaches 1 GiB.</li>
          <li>One process, one writer, one statement at a time.</li>
          <li>
            Whole pages go to the log, so a one-row insert writes about 16 KB there. That is simple, not fast.
          </li>
          <li>Recovery was tested by killing the program and by injecting errors, not by cutting power.</li>
        </ul>

        <h2 id="decisions">Decisions on record</h2>
        <p>
          Each choice has a short document with the alternatives and the reason. The ones behind this page:
        </p>
        <ul>
          <li>
            <a href={source("docs/decisions/ADR-03-page-catalog-row-formats.md")}>Pages, catalog and rows</a>
          </li>
          <li>
            <a href={source("docs/decisions/ADR-04-btree-keys-locators-plans.md")}>Trees and plans</a>
          </li>
          <li>
            <a href={source("docs/decisions/ADR-05-transactions-wal-recovery.md")}>Commit and recovery</a>
          </li>
        </ul>
      </div>
    </div>
  );
}
