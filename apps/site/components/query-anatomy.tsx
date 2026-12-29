"use client";

import anatomy from "@/content/anatomy.json";
import { PageFigure, RecordFigure } from "./figures";
import { Stepper } from "./stepper";

const { tokens, plan, index, heap, result, table } = anatomy;

/** For each step, the words of the query it deals with. */
const FOCUS = [
  tokens.map((_, i) => i),
  tokens.flatMap((t, i) => (["WHERE", "id", "=", "7", "name"].includes(t.text) ? [i] : [])),
  tokens.flatMap((t, i) => (["id", "7"].includes(t.text) ? [i] : [])),
  tokens.flatMap((t, i) => (t.text === "students" ? [i] : [])),
  tokens.flatMap((t, i) => (t.text === "name" ? [i] : [])),
];

function Query({ active }: { active: number }) {
  return (
    <div className="mb-8">
      <p className="sr-only">The query: {anatomy.sql}</p>
      <ol
        aria-label="Tokens with their byte positions"
        className="flex flex-wrap gap-x-[0.6ch] gap-y-5 font-mono text-[clamp(1.5rem,3.55vw,2.7rem)] leading-none tracking-tight"
      >
        {tokens.map((token, i) => {
          const focus = FOCUS[active]?.includes(i);
          const joined = tokens[i - 1]?.end === token.start;
          return (
            <li key={token.start} className={joined ? "-ml-[0.6ch]" : ""}>
              <span
                className={`transition-colors ${focus ? (token.kind === "keyword" ? "text-accent" : "text-ink") : "text-ink-2"}`}
              >
                {token.text}
              </span>
              <span
                aria-hidden="true"
                style={{ animationDelay: `${i * 70}ms` }}
                className={`token-bar mt-3 block h-1 transition-colors ${focus ? "bg-accent" : "bg-hairline"} ${joined ? "ml-0.5" : ""}`}
              />
              <span className="mt-2 block text-xs tracking-normal text-ink-2">
                <span className="sr-only">bytes </span>
                {token.start}
                <span className="sr-only"> to {token.end}</span>
              </span>
            </li>
          );
        })}
      </ol>
    </div>
  );
}

const [access = "", projection = ""] = plan.split("\n");
const lead = "max-w-[68ch] text-lg";

const steps = [
  {
    name: "Read the text",
    body: (
      <p className={lead}>
        The lexer cuts the text into {tokens.length} tokens and remembers the byte where each one starts. The
        numbers under the query are those positions. When something is wrong, the error points at the exact
        bytes.
      </p>
    ),
  },
  {
    name: "Choose a plan",
    body: (
      <div className="space-y-5">
        <p className={lead}>
          <code className="font-mono">id</code> is the primary key and the condition asks for one value, so
          there is no need to read the whole table. <code className="font-mono">EXPLAIN</code> shows the
          decision:
        </p>
        <pre className="font-mono text-lg font-semibold">
          {access}
          {"\n"}
          {projection}
        </pre>
      </div>
    ),
  },
  {
    name: "Search the index",
    body: (
      <p className={lead}>
        The primary key index is a tree of sorted keys. This table has {table.rows} rows, so one page holds
        all {index.entries} keys. The engine finds 7 by halving the range, and the entry says where the row
        is: page {heap.page}, slot {heap.slot}.
      </p>
    ),
  },
  {
    name: "Open the page",
    body: (
      <div className="space-y-6">
        <p className={lead}>
          Everything in the file is a page of 4096 bytes. This is page {heap.page}, drawn to scale. The slot
          points at the row.
        </p>
        <PageFigure />
      </div>
    ),
  },
  {
    name: "Decode the row",
    body: (
      <div className="space-y-6">
        <p className={lead}>
          The row is a short run of bytes in a fixed order. The query asks for{" "}
          <code className="font-mono">name</code>, so the answer is{" "}
          <strong className="font-mono">{result}</strong>.
        </p>
        <RecordFigure />
      </div>
    ),
  },
];

export function QueryAnatomy() {
  return (
    <Stepper label="One query, step by step" steps={steps} head={(active) => <Query active={active} />} />
  );
}
