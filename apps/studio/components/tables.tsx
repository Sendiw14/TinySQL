"use client";

import { buttonClass, CodeBlock, Icon, inputClass, ScrollRegion } from "@tinysql/ui";
import Link from "next/link";
import { useEffect, useState } from "react";
import type { QuerySuccess, Reply, Table } from "@/lib/api";
import { useSession } from "@/lib/session";
import { ErrorView, plural, ResultGrid } from "./result";

const SAMPLE = 50;

function NoTables() {
  return (
    <div className="space-y-4">
      <p>This database has no tables yet. Create one in the workspace, for example:</p>
      <CodeBlock
        label="Example"
        code={"CREATE TABLE students (\n  id INTEGER PRIMARY KEY,\n  name TEXT NOT NULL,\n  year INTEGER\n);"}
      />
      <Link href="/studio" className={buttonClass("primary")}>
        Open workspace
      </Link>
    </div>
  );
}

const tableLink = (t: Table) => (
  <Link
    href={`/studio/tables/${t.name}`}
    className="font-mono font-medium break-all text-accent underline underline-offset-4"
  >
    {t.name}
  </Link>
);

export function TableList() {
  const { tables, refresh } = useSession();
  const [filter, setFilter] = useState("");
  const shown = (tables ?? []).filter((t) => t.name.includes(filter.trim().toLowerCase()));
  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h1 className="text-xl font-semibold">Tables</h1>
        <button type="button" onClick={() => refresh()} className={buttonClass()}>
          Reload
        </button>
      </div>
      {tables === null ? <p>The tables are not loaded. The server must answer first.</p> : null}
      {tables?.length === 0 ? <NoTables /> : null}
      {tables && tables.length > 8 ? (
        <div className="max-w-sm">
          <label htmlFor="filter" className="text-sm font-medium">
            Find a table by name
          </label>
          <input
            id="filter"
            value={filter}
            onChange={(e) => setFilter(e.target.value)}
            className={inputClass}
          />
        </div>
      ) : null}
      {tables && tables.length > 0 ? (
        <>
          <ul className="divide-y divide-hairline rounded-control border border-hairline bg-surface">
            {shown.map((t) => (
              <li key={t.name} className="grid gap-x-6 gap-y-1 p-4 sm:grid-cols-[minmax(0,2fr)_1fr_1fr_1fr]">
                {tableLink(t)}
                <span className="text-sm">{plural(t.columns.length, "column")}</span>
                <span className="text-sm">
                  Key <code className="font-mono">{t.primary_key}</code>
                </span>
                <span className="text-sm">
                  {t.index ? (
                    <>
                      Index on <code className="font-mono">{t.index.column}</code>
                    </>
                  ) : (
                    "No extra index"
                  )}
                </span>
              </li>
            ))}
          </ul>
          {shown.length === 0 ? <p role="status">No table name contains “{filter}”.</p> : null}
        </>
      ) : null}
    </div>
  );
}

function createStatement(t: Table) {
  const columns = t.columns.map((c) => {
    const rule = c.name === t.primary_key ? " PRIMARY KEY" : c.nullable ? "" : " NOT NULL";
    return `  ${c.name} ${c.type}${rule}`;
  });
  const index = t.index ? `\nCREATE INDEX ${t.index.name} ON ${t.name} (${t.index.column});` : "";
  return `CREATE TABLE ${t.name} (\n${columns.join(",\n")}\n);${index}`;
}

function Sample({ table }: { table: Table }) {
  const { query } = useSession();
  const [sample, setSample] = useState<Reply<QuerySuccess> | null>(null);
  const [count, setCount] = useState<Reply<QuerySuccess> | null>(null);
  useEffect(() => {
    let current = true;
    query(`SELECT * FROM ${table.name} ORDER BY ${table.primary_key} LIMIT ${SAMPLE}`).then((reply) => {
      if (current) setSample(reply);
    });
    return () => {
      current = false;
    };
  }, [query, table.name, table.primary_key]);
  const counted = count?.ok && count.data.result.kind === "rows" ? count.data.result.rows[0]?.[0] : null;
  return (
    <section aria-labelledby="sample" className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 id="sample" className="text-lg font-semibold">
          First {SAMPLE} rows
        </h2>
        <div className="flex items-center gap-3">
          {counted ? <p role="status">{plural(String(counted), "row")} in the table</p> : null}
          <button
            type="button"
            onClick={() => query(`SELECT COUNT(*) FROM ${table.name}`).then(setCount)}
            className={buttonClass()}
          >
            Count rows
          </button>
        </div>
      </div>
      {count && !count.ok ? <ErrorView run={null} error={count.error} /> : null}
      {sample === null ? <p className="text-ink-2">Loading…</p> : null}
      {sample && !sample.ok ? <ErrorView run={null} error={sample.error} /> : null}
      {sample?.ok && sample.data.result.kind === "rows" ? (
        <ResultGrid
          columns={sample.data.result.columns}
          rows={sample.data.result.rows}
          label={`First rows of ${table.name}`}
        />
      ) : null}
    </section>
  );
}

export function TableDetail({ name }: { name: string }) {
  const { tables } = useSession();
  const table = tables?.find((t) => t.name === name);
  if (!table) {
    return (
      <div className="space-y-4">
        <h1 className="text-xl font-semibold">Table not found</h1>
        <p>This database has no table with that name.</p>
        <Link href="/studio/tables" className={buttonClass("primary")}>
          Show all tables
        </Link>
      </div>
    );
  }
  return (
    <div className="space-y-8">
      <h1 className="font-mono text-xl font-semibold break-all">{table.name}</h1>
      <section aria-labelledby="columns" className="space-y-3">
        <h2 id="columns" className="text-lg font-semibold">
          Columns
        </h2>
        <ScrollRegion
          label="Columns, scrollable"
          className="rounded-control border border-hairline bg-surface"
        >
          <table className="w-full text-left text-sm">
            <caption className="sr-only">Columns of {table.name}</caption>
            <thead className="bg-elevated">
              <tr>
                <th scope="col" className="px-3 py-2">
                  Name
                </th>
                <th scope="col" className="px-3 py-2">
                  Type
                </th>
                <th scope="col" className="px-3 py-2">
                  Can be NULL
                </th>
                <th scope="col" className="px-3 py-2">
                  Role
                </th>
              </tr>
            </thead>
            <tbody>
              {table.columns.map((c) => (
                <tr key={c.name} className="border-t border-hairline">
                  <th scope="row" className="px-3 py-2 font-mono font-medium">
                    {c.name}
                  </th>
                  <td className="px-3 py-2 font-mono">{c.type}</td>
                  <td className="px-3 py-2">{c.nullable ? "Yes" : "No"}</td>
                  <td className="px-3 py-2">
                    {c.name === table.primary_key ? (
                      <span className="inline-flex items-center gap-1.5">
                        <Icon name="key" />
                        Primary key
                      </span>
                    ) : c.name === table.index?.column ? (
                      <>
                        Index <code className="font-mono">{table.index.name}</code>
                      </>
                    ) : null}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </ScrollRegion>
      </section>
      <Sample key={table.name} table={table} />
      <CodeBlock label="Schema" code={createStatement(table)} />
    </div>
  );
}

export function IndexList() {
  const { tables } = useSession();
  return (
    <div className="max-w-3xl space-y-6">
      <h1 className="text-xl font-semibold">Indexes</h1>
      <p>
        An index is a sorted tree of keys. Each key holds the page and slot of its row, so the engine can go
        straight to the row and skip the rest of the table. Every index also has to be updated when rows
        change.
      </p>
      <p>
        TINYSQL always indexes the primary key. Each table can have one more index, on an INTEGER column. Rows
        with NULL in that column are not in it. Use Explain in the workspace to see which index a query uses.
      </p>
      {tables?.length === 0 ? <NoTables /> : null}
      <ul className="space-y-4">
        {tables?.map((t) => (
          <li key={t.name} className="rounded-control border border-hairline bg-surface p-4">
            <h2>{tableLink(t)}</h2>
            <dl className="mt-3 grid gap-x-6 gap-y-2 text-sm sm:grid-cols-[10rem_1fr]">
              <dt className="text-ink-2">Primary key index</dt>
              <dd className="font-mono">{t.primary_key}</dd>
              <dt className="text-ink-2">Extra index</dt>
              <dd>
                {t.index ? (
                  <span className="font-mono">
                    {t.index.name} on {t.index.column}
                  </span>
                ) : (
                  "None"
                )}
              </dd>
            </dl>
          </li>
        ))}
      </ul>
    </div>
  );
}
