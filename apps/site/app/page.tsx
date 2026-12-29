import { buttonClass, CodeBlock, Icon } from "@tinysql/ui";
import type { Metadata } from "next";
import Image from "next/image";
import Link from "next/link";
import { container } from "@/components/chrome";
import { CommitSteps } from "@/components/commit-steps";
import { QueryAnatomy } from "@/components/query-anatomy";
import { pageMetadata } from "@/lib/metadata";
import { demoOutput, demoSql, reopenOutput } from "@/lib/repo";
import { REPO, source } from "@/lib/site";
import studioPlan from "@/public/studio-plan.png";
import studioResult from "@/public/studio-result.png";

export const metadata: Metadata = {
  ...pageMetadata(
    "/",
    "TINYSQL: a SQL database written from scratch in Rust",
    "A small SQL database with its own parser, planner, B+ trees and write-ahead log. Follow one real query from text to bytes.",
  ),
  title: { absolute: "TINYSQL: a SQL database written from scratch in Rust" },
};

const PARTS = [
  [
    "Parser",
    "crates/tinysql-engine/src/sql",
    "Written by hand. Every error carries the exact byte range it is about.",
  ],
  [
    "Planner",
    "crates/tinysql-engine/src/query",
    "Fixed rules, no guesses: primary key first, then the extra index, then a full scan.",
  ],
  [
    "B+ trees",
    "crates/tinysql-engine/src/storage/btree.rs",
    "One for each primary key and one optional index per table, both on 64-bit integers.",
  ],
  [
    "Pages",
    "crates/tinysql-engine/src/storage/page.rs",
    "4096 bytes each, with a checksum that is verified on every read from disk.",
  ],
  [
    "Write-ahead log",
    "crates/tinysql-engine/src/storage/wal.rs",
    "Changes are saved in a log first, so a crash cannot leave half a change.",
  ],
  [
    "Command and Studio",
    "crates/tinysql-cli",
    "A terminal shell, and a browser workbench that talks only to your own computer.",
  ],
] as const;

const CAN = [
  "Create tables and one extra index per table",
  "Insert, update, delete and select with AND, OR, NOT and IS NULL",
  "Sort, limit and count rows",
  "Group changes with BEGIN, COMMIT and ROLLBACK in the shell",
  "Recover by itself after the program is killed",
  "Refuse a damaged file with an error, never with wrong rows",
];
const CANNOT = [
  "Join tables, group rows, or compute expressions",
  "Serve several programs at once: one process owns the file",
  "Give space back after deletes: files only grow, up to 1 GiB",
  "Promise anything about power loss: it was tested with killed programs, not pulled plugs",
  "Run on Windows, or on network drives",
  "Replace SQLite or PostgreSQL. Do not keep your only copy of anything in it",
];

const section = `${container} mt-24`;
const h2 = "text-3xl font-semibold tracking-tight";

export default function Home() {
  return (
    <>
      <div className="border-b border-hairline bg-surface">
        <div className={`${container} py-14 lg:py-20`}>
          <div className="grid items-end gap-x-16 gap-y-8 lg:grid-cols-[3fr_2fr]">
            <h1 className="text-4xl font-semibold tracking-tight sm:text-5xl">
              A small SQL database, written from scratch in Rust
            </h1>
            <div className="space-y-6">
              <p className="max-w-[52ch] text-lg text-ink-2">
                Its own parser, planner, B+ trees and crash recovery, small enough to read from end to end.
                Below is one real query on its way from text to bytes.
              </p>
              <div className="flex flex-wrap gap-3">
                <Link href="/docs/getting-started/" className={buttonClass("primary")}>
                  Run it on your computer
                </Link>
                <a href={REPO} className={buttonClass()}>
                  Read the source
                </a>
              </div>
            </div>
          </div>
          <div className="mt-14 border-t border-hairline pt-10">
            <h2 className="sr-only">The path of one query</h2>
            <QueryAnatomy />
          </div>
        </div>
      </div>

      <section aria-labelledby="parts" className={`${section} grid gap-10 lg:grid-cols-[1fr_2fr]`}>
        <div className="space-y-4">
          <h2 id="parts" className={h2}>
            Six parts, each one a folder or file you can open
          </h2>
          <p className="max-w-[45ch] text-ink-2">
            No database library is used underneath. The{" "}
            <Link href="/architecture/" className="text-link">
              architecture page
            </Link>{" "}
            shows how they fit together.
          </p>
        </div>
        <dl className="divide-y divide-hairline border-y border-hairline">
          {PARTS.map(([name, path, text]) => (
            <div key={name} className="grid gap-x-8 gap-y-1 py-4 sm:grid-cols-[11rem_1fr]">
              <dt className="font-semibold">
                <a href={source(path)} className="text-link">
                  {name}
                </a>
              </dt>
              <dd>{text}</dd>
            </div>
          ))}
        </dl>
      </section>

      <section aria-labelledby="example" className={section}>
        <h2 id="example" className={h2}>
          Statements in, answers out
        </h2>
        <p className="mt-4 max-w-[68ch] text-ink-2">
          The output is what the program really prints for these statements. A check fails when the two no
          longer match.
        </p>
        <div className="mt-8 grid items-start gap-6 lg:grid-cols-2">
          <div className="min-w-0">
            <CodeBlock label="examples/demo.sql" code={demoSql} />
          </div>
          <div className="min-w-0 space-y-6">
            <CodeBlock label="Output" code={demoOutput} />
            <CodeBlock label="After closing and opening the file again" code={reopenOutput} />
          </div>
        </div>
      </section>

      <section aria-labelledby="commit" className={section}>
        <h2 id="commit" className={h2}>
          What happens when you save
        </h2>
        <p className="mt-4 mb-8 max-w-[68ch] text-ink-2">
          A database has one hard job: after a crash, a change must be there completely or not at all. This is
          how one insert gets there.
        </p>
        <CommitSteps />
        <p className="mt-8">
          <Link href="/docs/transactions/" className="text-link">
            Read what COMMIT promises, and when the result is unknown
          </Link>
        </p>
      </section>

      <section aria-labelledby="studio" className={section}>
        <div className="grid gap-x-16 gap-y-4 lg:grid-cols-[1fr_1fr]">
          <h2 id="studio" className={h2}>
            Studio, a workbench that stays on your computer
          </h2>
          <p className="max-w-[60ch] text-ink-2">
            Write SQL, see exact values and look at the plan of a query. Studio runs locally and connects to
            the server you start, with a token that changes every time. It is not part of this website.{" "}
            <Link href="/docs/local-studio/" className="text-link">
              Set up Studio
            </Link>
          </p>
        </div>
        <div className="mt-8 grid items-start gap-8 lg:grid-cols-2">
          <figure>
            <Image
              src={studioResult}
              alt="Studio with a SELECT statement in the editor and a table of three students below it. A missing grade is shown as NULL."
              className="rounded-control border border-control"
            />
            <figcaption className="mt-3 text-sm text-ink-2">
              A result. Server time and round trip are measured separately.
            </figcaption>
          </figure>
          <figure>
            <Image
              src={studioPlan}
              alt="Studio showing a query plan in three numbered steps: find rows through the secondary index, keep rows that match, return the name column."
              className="rounded-control border border-control"
            />
            <figcaption className="mt-3 text-sm text-ink-2">
              The plan of a query, in the order it runs.
            </figcaption>
          </figure>
        </div>
      </section>

      <section aria-labelledby="limits" className={section}>
        <h2 id="limits" className={h2}>
          What it does, and what it does not
        </h2>
        <div className="mt-8 grid gap-10 md:grid-cols-2">
          {(
            [
              ["It does", CAN, "check", "text-success"],
              ["It does not", CANNOT, "close", "text-destructive"],
            ] as const
          ).map(([title, items, icon, color]) => (
            <div key={title}>
              <h3 className="text-lg font-semibold">{title}</h3>
              <ul className="mt-4 space-y-3">
                {items.map((item) => (
                  <li key={item} className="flex gap-3">
                    <Icon name={icon} className={`mt-1 ${color}`} />
                    {item}
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      </section>

      <section aria-labelledby="start" className={section}>
        <h2 id="start" className={h2}>
          Try it in three steps
        </h2>
        <ol className="mt-8 grid gap-8 lg:grid-cols-3">
          {[
            ["Get the source", "You need Git and Rust.", `git clone ${REPO}.git\ncd TinySQL`],
            [
              "Create a database",
              "This builds the program and opens a shell.",
              "cargo run --release -p tinysql-cli -- \\\n  shell --create my-data.tinydb",
            ],
            [
              "Type SQL",
              "Leave with .quit. The data is in my-data.tinydb.",
              "CREATE TABLE notes (\n  id INTEGER PRIMARY KEY,\n  text TEXT NOT NULL\n);",
            ],
          ].map(([title, text, code], i) => (
            <li key={title} className="min-w-0 space-y-3">
              <h3 className="text-lg font-semibold">
                {i + 1}. {title}
              </h3>
              <p className="text-ink-2">{text}</p>
              <CodeBlock
                label={i === 2 ? "In the shell" : i === 1 ? "Terminal, in the TinySQL folder" : "Terminal"}
                code={code ?? ""}
              />
            </li>
          ))}
        </ol>
        <div className="mt-8 flex flex-wrap gap-3">
          <Link href="/docs/getting-started/" className={buttonClass("primary")}>
            Open the full guide
          </Link>
          <Link href="/docs/" className={buttonClass()}>
            Browse the docs
          </Link>
        </div>
      </section>
    </>
  );
}
