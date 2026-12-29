"use client";

import { buttonClass } from "@tinysql/ui";
import { type ReactNode, useState } from "react";
import { useSession } from "@/lib/session";
import { ConnectionStatus } from "./shell";

const LIMITS = [
  ["Statement", "256 KiB, 65,536 tokens, 32 levels of parentheses and NOT"],
  ["Result", "10,000 rows and 32 MiB"],
  ["Rows examined by one statement", "1,000,000"],
  ["Rows sorted by one statement", "100,000 and 64 MiB"],
  ["Row", "3,000 bytes"],
  ["Table", "64 columns, one extra index"],
  ["Database", "128 tables, 1 GiB"],
];

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="space-y-4 border-t border-hairline pt-6">
      <h2 className="text-lg font-semibold">{title}</h2>
      {children}
    </section>
  );
}

export function Settings() {
  const { connection, health, disconnect, refresh, preferences, savePreferences } = useSession();
  const [checked, setChecked] = useState("");
  const choice = <K extends keyof typeof preferences>(
    key: K,
    legend: string,
    options: [(typeof preferences)[K], string, string][],
  ) => (
    <fieldset className="space-y-2">
      <legend className="font-medium">{legend}</legend>
      {options.map(([value, label, help]) => (
        <label key={value} className="flex items-start gap-3">
          <input
            type="radio"
            name={key}
            checked={preferences[key] === value}
            onChange={() => savePreferences({ ...preferences, [key]: value })}
            className="mt-1 size-5 accent-accent"
          />
          <span>
            {label}
            <span className="block text-sm text-ink-2">{help}</span>
          </span>
        </label>
      ))}
    </fieldset>
  );
  return (
    <div className="max-w-3xl space-y-8">
      <h1 className="text-xl font-semibold">Settings</h1>
      <Section title="Connection">
        <dl className="grid gap-x-6 gap-y-2 text-sm sm:grid-cols-[12rem_1fr]">
          <dt className="text-ink-2">Server</dt>
          <dd className="font-mono">http://127.0.0.1:{connection?.port}</dd>
          <dt className="text-ink-2">State</dt>
          <dd>
            <ConnectionStatus />
          </dd>
          <dt className="text-ink-2">Engine version</dt>
          <dd className="font-mono">{health?.engine_version}</dd>
          <dt className="text-ink-2">File format</dt>
          <dd className="font-mono">{health?.format_version}</dd>
          <dt className="text-ink-2">Token</dt>
          <dd>In memory, not shown</dd>
        </dl>
        <div className="flex flex-wrap items-center gap-3">
          <button
            type="button"
            onClick={async () => {
              setChecked("");
              const error = await refresh();
              setChecked(error ? "The server did not answer." : "The server answered.");
            }}
            className={buttonClass()}
          >
            Check connection
          </button>
          <button type="button" onClick={() => disconnect()} className={buttonClass()}>
            Disconnect
          </button>
          <p role="status" className="text-sm">
            {checked}
          </p>
        </div>
      </Section>
      <Section title="Editor">
        {choice("editor", "Type of editor", [
          ["code", "Code editor", "Colors, line numbers and error marks."],
          ["text", "Plain text field", "Works best with screen readers."],
        ])}
        <dl className="grid gap-x-6 gap-y-2 text-sm sm:grid-cols-[12rem_1fr]">
          <dt className="font-mono">Ctrl+Enter, ⌘+Enter</dt>
          <dd>Run the statement</dd>
          <dt className="font-mono">Tab</dt>
          <dd>Leave the editor</dd>
          <dt className="font-mono">Ctrl+Z, ⌘+Z</dt>
          <dd>Undo typing. This does not undo changes to the database.</dd>
        </dl>
      </Section>
      <Section title="Motion">
        {choice("motion", "Transitions", [
          [
            "system",
            "Follow the system setting",
            "Short color changes, unless your system asks for less motion.",
          ],
          ["reduced", "Off", "Everything changes at once."],
        ])}
      </Section>
      <Section title="Limits">
        <dl className="grid gap-x-6 gap-y-2 text-sm sm:grid-cols-[16rem_1fr]">
          {LIMITS.map(([name, value]) => (
            <div key={name} className="contents">
              <dt className="text-ink-2">{name}</dt>
              <dd>{value}</dd>
            </div>
          ))}
        </dl>
        <p className="text-sm">
          BEGIN, COMMIT and ROLLBACK work only in <code className="font-mono">tinysql shell</code>. Here, each
          statement is saved on its own.
        </p>
      </Section>
      <Section title="Privacy">
        <p>
          Studio sends statements only to the server above. It collects nothing. The browser keeps the two
          choices on this page and nothing else.
        </p>
      </Section>
    </div>
  );
}
