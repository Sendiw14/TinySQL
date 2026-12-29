"use client";

import { buttonClass, Icon } from "@tinysql/ui";
import dynamic from "next/dynamic";
import { type KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";
import { changesRows, isExplain } from "@/lib/api";
import { useSession } from "@/lib/session";
import type { EditorProps } from "./editor";
import { errorRange, RunResult } from "./result";

const CodeEditor = dynamic(() => import("./editor"), {
  ssr: false,
  loading: () => <p className="p-3 text-sm text-ink-2">Loading the editor…</p>,
});

function TextEditor({ value, onChange, onRun }: EditorProps) {
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      onRun();
    }
  };
  return (
    <textarea
      value={value}
      onChange={(e) => onChange(e.target.value)}
      onKeyDown={onKeyDown}
      spellCheck={false}
      autoCapitalize="none"
      aria-label="SQL statement"
      aria-describedby="editor-help"
      className="block size-full resize-none bg-surface p-3 font-mono text-sm"
    />
  );
}

export function Workspace() {
  const { draft, setDraft, running, run, stopWaiting, lastRun, preferences, tables } = useSession();
  const [view, setView] = useState<"editor" | "result">("editor");
  const [asking, setAsking] = useState(false);
  const confirm = useRef<HTMLDialogElement>(null);
  const empty = draft.trim() === "";
  const Editor = preferences.editor === "code" ? CodeEditor : TextEditor;
  const mark = useMemo(
    () => (lastRun && lastRun.sql === draft ? errorRange(lastRun) : null),
    [lastRun, draft],
  );

  useEffect(() => {
    if (asking) confirm.current?.showModal();
    else confirm.current?.close();
  }, [asking]);

  const send = (explain: boolean) => {
    if (empty || running !== null) return;
    setView("result");
    run(draft, explain);
  };
  const onRun = () => {
    if (empty || running !== null) return;
    if (changesRows(draft)) setAsking(true);
    else send(false);
  };
  const onExplain = () => send(!isExplain(draft));

  const tab = (id: typeof view, label: string) => (
    <button
      type="button"
      aria-pressed={view === id}
      onClick={() => setView(id)}
      className={`min-h-10 flex-1 border-b-2 text-sm font-medium ${view === id ? "border-accent text-accent" : "border-hairline text-ink-2"}`}
    >
      {label}
    </button>
  );

  return (
    <div className="space-y-4 max-md:pb-24">
      <h1 className="text-xl font-semibold">Workspace</h1>
      {/* biome-ignore lint/a11y/useSemanticElements: a fieldset would add a border and a legend to two buttons */}
      <div role="group" aria-label="Show" className="flex md:hidden">
        {tab("editor", "Editor")}
        {tab("result", "Result")}
      </div>

      <section aria-label="Statement" className={view === "editor" ? "" : "max-md:hidden"}>
        <div className="h-56 min-h-32 resize-y overflow-hidden rounded-control border border-control bg-surface p-0.5 max-md:h-72">
          <Editor value={draft} onChange={setDraft} onRun={onRun} mark={mark} />
        </div>
        <p id="editor-help" className="mt-2 text-sm text-ink-2">
          One statement at a time. Ctrl+Enter or ⌘+Enter runs it.
        </p>
      </section>

      <div className="flex flex-wrap items-center gap-3 max-md:fixed max-md:inset-x-0 max-md:bottom-0 max-md:z-10 max-md:border-t max-md:border-hairline max-md:bg-surface max-md:p-3">
        <button
          type="button"
          onClick={onRun}
          disabled={empty || running !== null}
          className={`max-md:flex-1 ${buttonClass("primary")}`}
        >
          <Icon name="play" />
          Run
        </button>
        <button
          type="button"
          onClick={onExplain}
          disabled={empty || running !== null}
          className={`max-md:flex-1 ${buttonClass()}`}
        >
          Explain
        </button>
        {running !== null ? (
          <>
            <p role="status" className="text-sm text-ink-2">
              Waiting for the server…
            </p>
            <button type="button" onClick={stopWaiting} className={buttonClass()}>
              Stop waiting
            </button>
          </>
        ) : null}
      </div>

      <section aria-label="Result" className={view === "result" ? "" : "max-md:hidden"}>
        {lastRun ? (
          <RunResult key={lastRun.id} run={lastRun} />
        ) : (
          <div className="rounded-control border border-hairline bg-surface p-4 text-sm">
            <p>The result appears here.</p>
            <button
              type="button"
              onClick={() => {
                const first = tables?.[0];
                setDraft(
                  first
                    ? `SELECT * FROM ${first.name} LIMIT 20;`
                    : "CREATE TABLE students (\n  id INTEGER PRIMARY KEY,\n  name TEXT NOT NULL,\n  year INTEGER\n);",
                );
                setView("editor");
              }}
              className={`mt-3 ${buttonClass()}`}
            >
              {tables?.[0] ? `Write a SELECT for ${tables[0].name}` : "Write a CREATE TABLE example"}
            </button>
          </div>
        )}
      </section>

      <dialog
        ref={confirm}
        onClose={() => setAsking(false)}
        aria-labelledby="confirm-title"
        className="m-auto w-[min(36rem,calc(100vw-2rem))] rounded-panel bg-surface p-6 shadow-overlay"
      >
        <h2 id="confirm-title" className="text-lg font-semibold">
          This will change data
        </h2>
        <p className="mt-2 text-sm text-ink-2">
          Every row that matches is changed at once. There is no undo.
        </p>
        <pre className="mt-4 max-h-48 overflow-auto rounded-control bg-elevated p-3 font-mono text-sm break-words whitespace-pre-wrap">
          {draft}
        </pre>
        <div className="mt-6 flex justify-end gap-3">
          <button type="button" onClick={() => setAsking(false)} className={buttonClass()}>
            Cancel
          </button>
          <button
            type="button"
            onClick={() => {
              setAsking(false);
              send(false);
            }}
            className={buttonClass("danger")}
          >
            Run and change data
          </button>
        </div>
      </dialog>
    </div>
  );
}
