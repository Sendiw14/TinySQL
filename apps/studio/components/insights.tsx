"use client";

import { buttonClass, ScrollRegion } from "@tinysql/ui";
import { useSession } from "@/lib/session";
import { milliseconds } from "./result";

export function Insights() {
  const { history, clearHistory, keepHistory, setKeepHistory } = useSession();
  return (
    <div className="space-y-6">
      <h1 className="text-xl font-semibold">Insights</h1>
      <div className="max-w-2xl space-y-3">
        <label className="flex items-start gap-3">
          <input
            type="checkbox"
            checked={keepHistory}
            onChange={(e) => setKeepHistory(e.target.checked)}
            className="mt-1 size-5 accent-accent"
          />
          <span>
            <span className="font-medium">Record the statements I run in the workspace</span>
            <span className="block text-sm text-ink-2">
              Off by default. The last 50 stay in memory with their values. Turning this off, disconnecting or
              reloading deletes them.
            </span>
          </span>
        </label>
        <p className="text-sm text-ink-2">
          Server time is measured by the server around the engine. Round trip is measured by this browser and
          includes the network stack and reading the answer.
        </p>
      </div>
      {history.length === 0 ? (
        <p>{keepHistory ? "Nothing recorded yet. Run a statement in the workspace." : "Recording is off."}</p>
      ) : (
        <>
          <button type="button" onClick={clearHistory} className={buttonClass()}>
            Delete all
          </button>
          <ScrollRegion
            label="Recorded statements, scrollable"
            className="rounded-control border border-control bg-surface"
          >
            <table className="w-full text-left text-sm">
              <caption className="sr-only">Recorded statements, newest first</caption>
              <thead className="bg-elevated">
                <tr>
                  <th scope="col" className="px-3 py-2">
                    Statement
                  </th>
                  <th scope="col" className="px-3 py-2">
                    Outcome
                  </th>
                  <th scope="col" className="px-3 py-2 text-right">
                    Server
                  </th>
                  <th scope="col" className="px-3 py-2 text-right">
                    Round trip
                  </th>
                </tr>
              </thead>
              <tbody>
                {history.map((entry) => (
                  <tr key={entry.id} className="border-t border-hairline align-top">
                    <td className="max-w-[60ch] px-3 py-2 font-mono break-words whitespace-pre-wrap">
                      {entry.sql}
                    </td>
                    <td className="px-3 py-2">{entry.outcome === "ok" ? "Done" : entry.outcome}</td>
                    <td className="px-3 py-2 text-right whitespace-nowrap tabular-nums">
                      {entry.serverUs ? milliseconds(entry.serverUs) : "Not measured"}
                    </td>
                    <td className="px-3 py-2 text-right whitespace-nowrap tabular-nums">
                      {entry.roundTripMs ? `${entry.roundTripMs.toFixed(1)} ms` : "Not measured"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </ScrollRegion>
        </>
      )}
    </div>
  );
}
