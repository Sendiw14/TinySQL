"use client";

import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import {
  type ApiError,
  type Connection,
  type Health,
  NO_ANSWER,
  type QuerySuccess,
  type Reply,
  request,
  type Table,
} from "./api";

export type Run = { id: number; sql: string; explain: boolean; reply: Reply<QuerySuccess> };
export type HistoryEntry = {
  id: number;
  sql: string;
  outcome: string;
  serverUs: string | null;
  roundTripMs: number | null;
};
export type Preferences = { editor: "code" | "text"; motion: "system" | "reduced" };

const MAX_HISTORY = 50;
const PREFERENCES = "tinysql-studio-preferences";

function useSessionState() {
  // The token lives only here, in memory. A reload or a closed tab forgets it.
  const [connection, setConnection] = useState<Connection | null>(null);
  const [health, setHealth] = useState<Health | null>(null);
  const [reachable, setReachable] = useState(true);
  const [tables, setTables] = useState<Table[] | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const [draft, setDraft] = useState("");
  const [running, setRunning] = useState<string | null>(null);
  const [lastRun, setLastRun] = useState<Run | null>(null);
  const [history, setHistory] = useState<HistoryEntry[]>([]);
  const [keepHistory, setKeepHistory] = useState(false);
  const abort = useRef<AbortController | null>(null);

  const [preferences, setPreferences] = useState<Preferences>({ editor: "code", motion: "system" });
  useEffect(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(PREFERENCES) ?? "{}");
      setPreferences({
        editor: saved.editor === "text" ? "text" : "code",
        motion: saved.motion === "reduced" ? "reduced" : "system",
      });
    } catch {
      // Storage is off or damaged. The defaults work.
    }
  }, []);
  useEffect(() => {
    document.documentElement.dataset.motion = preferences.motion;
  }, [preferences.motion]);
  const savePreferences = useCallback((next: Preferences) => {
    setPreferences(next);
    try {
      localStorage.setItem(PREFERENCES, JSON.stringify(next));
    } catch {
      // The choice still holds until the page is closed.
    }
  }, []);

  const disconnect = useCallback((reason: string | null = null) => {
    abort.current?.abort();
    setConnection(null);
    setHealth(null);
    setTables(null);
    setLastRun(null);
    setHistory([]);
    setNotice(reason);
  }, []);

  /** Notes what an answer says about the connection. */
  const observe = useCallback(
    <T,>(reply: Reply<T>) => {
      setReachable(reply.ok || reply.error.code !== NO_ANSWER);
      if (!reply.ok && reply.error.code === "HTTP_UNAUTHORIZED") {
        disconnect(
          "The server restarted, so the old token no longer works. Paste the new one from its terminal.",
        );
      }
      return reply;
    },
    [disconnect],
  );

  const load = useCallback(
    async (target: Connection): Promise<ApiError | null> => {
      const state = observe(await request<Health>(target, "/v1/health"));
      if (!state.ok) return state.error;
      setHealth(state.data);
      if (state.data.status === "quarantined") return null;
      const schema = observe(await request<{ tables: Table[] }>(target, "/v1/schema"));
      if (!schema.ok) return schema.error;
      setTables(schema.data.tables);
      return null;
    },
    [observe],
  );

  const connect = useCallback(
    async (target: Connection) => {
      setNotice(null);
      const error = await load(target);
      if (!error) setConnection(target);
      return error;
    },
    [load],
  );

  const refresh = useCallback(async () => (connection ? load(connection) : null), [connection, load]);

  /** Sends one statement that does not belong to the workspace, such as a preview. */
  const query = useCallback(
    async (sql: string) =>
      connection ? observe(await request<QuerySuccess>(connection, "/v1/query", { sql })) : null,
    [connection, observe],
  );

  const run = useCallback(
    async (sql: string, explain: boolean) => {
      // One statement at a time: a double click must not run a change twice.
      if (!connection || abort.current) return;
      abort.current = new AbortController();
      setRunning(sql);
      const sent = explain ? `EXPLAIN ${sql}` : sql;
      const reply = observe(
        await request<QuerySuccess>(connection, "/v1/query", { sql: sent, signal: abort.current.signal }),
      );
      abort.current = null;
      setRunning(null);
      if (!reply.ok && reply.error.code === "HTTP_UNAUTHORIZED") return;
      setLastRun({ id: performance.now(), sql, explain, reply });
      if (keepHistory) {
        const entry = {
          sql: sent,
          outcome: reply.ok ? "ok" : reply.error.code,
          serverUs: reply.ok ? reply.data.timing.server_elapsed_us : null,
          roundTripMs: reply.ok ? reply.roundTripMs : null,
        };
        setHistory((old) => [{ id: (old[0]?.id ?? 0) + 1, ...entry }, ...old].slice(0, MAX_HISTORY));
      }
      const unusual = reply.ok
        ? reply.data.warnings.length > 0
        : reply.error.commit_outcome !== "not_applicable";
      if (unusual || (reply.ok && reply.data.result.kind === "ddl")) await load(connection);
    },
    [connection, keepHistory, load, observe],
  );
  const stopWaiting = useCallback(() => abort.current?.abort(), []);

  return useMemo(
    () => ({
      connection,
      health,
      reachable,
      tables,
      notice,
      connect,
      disconnect,
      refresh,
      query,
      draft,
      setDraft,
      running,
      run,
      stopWaiting,
      lastRun,
      history,
      clearHistory: () => setHistory([]),
      keepHistory,
      setKeepHistory: (keep: boolean) => {
        setKeepHistory(keep);
        if (!keep) setHistory([]);
      },
      preferences,
      savePreferences,
    }),
    [
      connection,
      health,
      reachable,
      tables,
      notice,
      connect,
      disconnect,
      refresh,
      query,
      draft,
      running,
      run,
      stopWaiting,
      lastRun,
      history,
      keepHistory,
      preferences,
      savePreferences,
    ],
  );
}

const Context = createContext<ReturnType<typeof useSessionState> | null>(null);

export function SessionProvider({ children }: { children: ReactNode }) {
  return <Context value={useSessionState()}>{children}</Context>;
}

export function useSession() {
  const session = useContext(Context);
  if (!session) throw new Error("SessionProvider is missing");
  return session;
}
