"use client";

import { buttonClass } from "@tinysql/ui";

export default function ErrorPage({ reset }: { reset: () => void }) {
  return (
    <main className="mx-auto max-w-xl px-4 py-24">
      <h1 className="text-3xl font-semibold">Studio stopped working on this page</h1>
      <p className="mt-4 text-ink-2">
        If a statement was running, it may still have changed data. Check with a SELECT before you run it
        again.
      </p>
      <div className="mt-8 flex flex-wrap gap-3">
        <button type="button" onClick={reset} className={buttonClass("primary")}>
          Back to workspace
        </button>
        {/* A full page load on purpose: it drops the token and every state that may be broken. */}
        <a href="/studio/connect" className={buttonClass()}>
          Reconnect
        </a>
      </div>
    </main>
  );
}
