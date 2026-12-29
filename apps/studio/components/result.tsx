"use client";

import { buttonClass, Notice, ScrollRegion } from "@tinysql/ui";
import { useState } from "react";
import {
  type ApiError,
  type Cell,
  type Column,
  NO_ANSWER,
  type Plan,
  type SqlType,
  STOPPED_WAITING,
  toStringIndex,
} from "@/lib/api";
import type { Run } from "@/lib/session";

const PAGE = 200;

export const milliseconds = (us: string) => `${(Number(us) / 1000).toFixed(2)} ms`;
export const plural = (n: number | string, noun: string) =>
  `${Number(n).toLocaleString("en")} ${noun}${String(n) === "1" ? "" : "s"}`;

function CellText({ value, type }: { value: Cell; type: SqlType }) {
  if (value === null) return <span className="text-ink-2 italic">NULL</span>;
  if (value === "") return <span className="text-ink-2 italic">empty text</span>;
  if (typeof value === "boolean") return value ? "TRUE" : "FALSE";
  // A REAL without a fraction must not look like an INTEGER.
  if (type === "REAL")
    return Number.isInteger(value) && Math.abs(Number(value)) < 1e15 ? `${value}.0` : String(value);
  return String(value);
}

export function ResultGrid({ columns, rows, label }: { columns: Column[]; rows: Cell[][]; label: string }) {
  const [page, setPage] = useState(0);
  const pages = Math.ceil(rows.length / PAGE);
  const first = page * PAGE;
  const shown = rows.slice(first, first + PAGE);
  if (rows.length === 0) {
    return <p className="rounded-control border border-hairline bg-surface p-4 text-ink-2">No rows match.</p>;
  }
  return (
    <div className="space-y-3">
      <ScrollRegion
        label={`${label}, scrollable`}
        className="max-h-[60dvh] w-fit max-w-full rounded-control border border-control bg-surface"
      >
        <table className="border-collapse text-left font-mono text-sm">
          <caption className="sr-only">{label}</caption>
          <thead className="sticky top-0 bg-elevated">
            <tr>
              {columns.map((c) => (
                <th key={c.name} scope="col" className={`px-3 py-2 align-bottom ${numeric(c.type)}`}>
                  {c.name}
                  <span className="block text-xs font-normal text-ink-2">{c.type}</span>
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {shown.map((row, i) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: rows have no other identity and never move
              <tr key={first + i} className="border-t border-hairline">
                {columns.map((c, j) => (
                  <td
                    key={c.name}
                    className={`max-w-[60ch] px-3 py-1.5 align-top break-words whitespace-pre-wrap ${numeric(c.type)}`}
                  >
                    <CellText value={row[j] ?? null} type={c.type} />
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </ScrollRegion>
      {pages > 1 ? (
        <div className="flex flex-wrap items-center gap-3 text-sm">
          <button
            type="button"
            disabled={page === 0}
            onClick={() => setPage(page - 1)}
            className={buttonClass()}
          >
            Previous
          </button>
          <button
            type="button"
            disabled={page === pages - 1}
            onClick={() => setPage(page + 1)}
            className={buttonClass()}
          >
            Next
          </button>
          <p role="status">
            Rows {(first + 1).toLocaleString("en")} to {(first + shown.length).toLocaleString("en")} of{" "}
            {rows.length.toLocaleString("en")}
          </p>
        </div>
      ) : null}
    </div>
  );
}

const numeric = (type: SqlType) => (type === "INTEGER" || type === "REAL" ? "text-right tabular-nums" : "");

const ACCESS: Record<string, [string, string]> = {
  heap_scan: ["Read every row of the table", "No index fits the condition."],
  pk_lookup: ["Find one row through the primary key index", "The index gives the exact page and slot."],
  pk_range: ["Read a range of the primary key index", "Only rows inside the range are fetched."],
  index_lookup: ["Find rows through the secondary index", "The index gives the page and slot of each match."],
  index_range: ["Read a range of the secondary index", "Only rows inside the range are fetched."],
};

/** The plan in the order the engine runs it. */
export function PlanSteps({ plan, text }: { plan: Plan; text: string }) {
  const { access } = plan;
  const [title, reason] = ACCESS[access.type] ?? [access.type, ""];
  const conditions =
    access.bounds ?? (access.op && access.value ? [{ op: access.op, value: access.value }] : []);
  const steps = [
    {
      title,
      detail: [
        plan.table + (access.column ? `.${access.column}` : ""),
        ...conditions.map((c) => `${c.op} ${c.value}`),
      ].join(" "),
      note: reason,
    },
    plan.residual && { title: "Keep rows that match", detail: plan.residual, note: "" },
    plan.sort && {
      title: "Sort",
      detail: `${plan.sort.column} ${plan.sort.direction}`,
      note: "NULL comes last. Ties follow the primary key.",
    },
    plan.limit && { title: "Stop after", detail: plural(plan.limit, "row"), note: "" },
    { title: "Return", detail: plan.projection.join(", "), note: "" },
  ].filter((step) => step !== null && step !== "");
  return (
    <div className="space-y-4">
      <ol className="space-y-0">
        {steps.map((step, i) => (
          <li key={step.title} className="flex gap-4">
            <div className="flex flex-col items-center">
              <span className="flex size-7 shrink-0 items-center justify-center rounded-full border border-accent bg-muted text-sm font-semibold text-accent">
                {i + 1}
              </span>
              {i < steps.length - 1 ? <span className="w-px flex-1 bg-control" /> : null}
            </div>
            <div className="min-w-0 pb-5">
              <p className="font-medium">{step.title}</p>
              <p className="font-mono text-sm break-words">{step.detail}</p>
              {step.note ? <p className="text-sm text-ink-2">{step.note}</p> : null}
            </div>
          </li>
        ))}
      </ol>
      <details className="text-sm">
        <summary>Plan as the engine prints it</summary>
        <pre className="mt-2 rounded-control bg-elevated p-3 font-mono break-words whitespace-pre-wrap">
          {text}
        </pre>
      </details>
    </div>
  );
}

/** The part of the draft an error points at. EXPLAIN shifts the offsets by its own length. */
export function errorRange({ sql, explain, reply }: Run) {
  if (reply.ok || !reply.error.span) return null;
  const shift = explain ? "EXPLAIN ".length : 0;
  const at = (byte: number) => toStringIndex(sql, Math.max(0, byte - shift));
  return { from: at(reply.error.span.start), to: at(reply.error.span.end) };
}

function ErrorLine({ run }: { run: Run }) {
  const range = errorRange(run);
  if (!range) return null;
  const { sql } = run;
  const start = sql.lastIndexOf("\n", range.from - 1) + 1;
  const end = sql.indexOf("\n", range.from);
  const line = sql.slice(start, end < 0 ? undefined : end);
  const [from, to] = [range.from - start, Math.min(range.to - start, line.length)];
  return (
    <>
      <p>Line {sql.slice(0, start).split("\n").length}:</p>
      <pre className="rounded-control bg-elevated p-3 font-mono break-words whitespace-pre-wrap">
        {line.slice(0, from)}
        <mark className="border-b-2 border-destructive bg-transparent font-semibold text-destructive">
          {line.slice(from, to) || " "}
        </mark>
        {line.slice(to)}
      </pre>
    </>
  );
}

function UncertainCommit({ error }: { error: ApiError }) {
  const title = "This change may or may not be saved";
  if (error.code === STOPPED_WAITING || error.code === NO_ANSWER) {
    return (
      <Notice tone="warning" title={title} role="alert">
        <p>
          {error.code === STOPPED_WAITING
            ? "Studio stopped waiting, but the server may still finish the statement. Stopping the wait does not undo it."
            : `${error.message} The connection broke before the server confirmed the change.`}
        </p>
        <p>Check your data with a SELECT before you run the statement again.</p>
      </Notice>
    );
  }
  return (
    <Notice tone="warning" title={title} role="alert">
      <p>
        Writing the commit failed, so the server cannot know the result. It refuses statements until it
        restarts.
      </p>
      <ol className="list-decimal space-y-1 pl-5">
        <li>Do not run the statement again yet.</li>
        <li>
          Stop the server with Ctrl-C and start it again with the same file. Opening the file settles the
          result.
        </li>
        <li>Connect with the new token and check your data with a SELECT.</li>
      </ol>
      <p className="font-mono text-xs">{error.code}</p>
    </Notice>
  );
}

export function ErrorView({ run, error }: { run: Run | null; error: ApiError }) {
  if (error.commit_outcome === "uncertain") return <UncertainCommit error={error} />;
  return (
    <Notice tone="error" title={error.message} role="alert">
      {run ? <ErrorLine run={run} /> : null}
      {error.commit_outcome === "not_committed" ? <p>Nothing was changed.</p> : null}
      {error.code === NO_ANSWER ? (
        <p>The server may have stopped. The statement only reads, so you can run it again.</p>
      ) : null}
      <p className="font-mono text-xs">{error.code}</p>
    </Notice>
  );
}

export function RunResult({ run }: { run: Run }) {
  const { reply } = run;
  if (!reply.ok) return <ErrorView run={run} error={reply.error} />;
  const { result, timing, warnings } = reply.data;
  const summary = {
    rows: () => plural(result.kind === "rows" ? result.rows.length : 0, "row"),
    affected: () => `${plural(result.kind === "affected" ? result.rows : 0, "row")} changed and saved`,
    ddl: () => (result.kind === "ddl" ? `Created ${result.object} ${result.name}` : ""),
    plan: () => "Plan only. The query did not run.",
  }[result.kind]();
  return (
    <div className="space-y-4">
      <p role="status" className="flex flex-wrap gap-x-6 gap-y-1 text-sm">
        <span className="font-semibold">{summary}</span>
        <span className="text-ink-2">Server {milliseconds(timing.server_elapsed_us)}</span>
        <span className="text-ink-2">Round trip {reply.roundTripMs.toFixed(1)} ms</span>
      </p>
      {warnings.map((w) => (
        <Notice key={w.code} tone="warning" title="Saved, but the database is now read only" role="alert">
          <p>{w.message}</p>
          <p className="font-mono text-xs">{w.code}</p>
        </Notice>
      ))}
      {result.kind === "rows" ? (
        <ResultGrid columns={result.columns} rows={result.rows} label="Query result" />
      ) : null}
      {result.kind === "plan" ? <PlanSteps plan={result.plan} text={result.text} /> : null}
    </div>
  );
}
