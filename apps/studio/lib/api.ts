/** Client for the local TINYSQL API. Types follow docs/api/openapi.yaml. */

export type SqlType = "INTEGER" | "REAL" | "TEXT" | "BOOLEAN";
/** INTEGER is a decimal string, because JavaScript numbers lose digits above 2^53. */
export type Cell = null | string | number | boolean;
export type Column = { name: string; type: SqlType; nullable: boolean };
export type Table = {
  name: string;
  columns: Column[];
  primary_key: string;
  index: { name: string; column: string } | null;
};
type Condition = { op: string; value: string };
export type Plan = {
  table: string;
  access: { type: string; column?: string; bounds?: Condition[] } & Partial<Condition>;
  residual: string | null;
  sort: { column: string; direction: string } | null;
  projection: string[];
  limit: string | null;
};
export type Result =
  | { kind: "rows"; columns: Column[]; rows: Cell[][] }
  | { kind: "affected"; rows: string }
  | { kind: "ddl"; object: "table" | "index"; name: string }
  | { kind: "plan"; plan: Plan; text: string };
export type QuerySuccess = {
  result: Result;
  timing: { server_elapsed_us: string };
  warnings: { code: string; message: string }[];
};
export type Health = {
  status: "ok" | "read_only_degraded" | "quarantined";
  engine_version: string;
  format_version: number;
};
export type Span = { start: number; end: number };
export type ApiError = {
  code: string;
  message: string;
  /** Byte offsets into the UTF-8 form of the statement. */
  span: Span | null;
  commit_outcome: "not_applicable" | "not_committed" | "uncertain";
};
export type Reply<T> = { ok: true; data: T; roundTripMs: number } | { ok: false; error: ApiError };
export type Connection = { port: number; token: string };

/** Studio's own codes, for requests that got no usable answer. */
export const NO_ANSWER = "NO_ANSWER";
export const STOPPED_WAITING = "STOPPED_WAITING";

function firstWord(sql: string) {
  const text = sql.replace(/^(?:\s+|--[^\n]*(?:\n|$)|\/\*[\s\S]*?\*\/)+/, "");
  return /^[A-Za-z]+/.exec(text)?.[0].toUpperCase() ?? "";
}

/** True unless the statement surely only reads. */
export const mayWrite = (sql: string) => !["SELECT", "EXPLAIN"].includes(firstWord(sql));
export const changesRows = (sql: string) => ["UPDATE", "DELETE"].includes(firstWord(sql));
export const isExplain = (sql: string) => firstWord(sql) === "EXPLAIN";

/** Converts a byte offset to an index into the string. */
export function toStringIndex(text: string, byteOffset: number) {
  return new TextDecoder().decode(new TextEncoder().encode(text).subarray(0, byteOffset)).length;
}

export async function request<T>(
  { port, token }: Connection,
  path: "/v1/health" | "/v1/schema" | "/v1/query",
  options: { sql?: string; signal?: AbortSignal } = {},
): Promise<Reply<T>> {
  const { sql, signal } = options;
  const outcome = sql !== undefined && mayWrite(sql) ? "uncertain" : "not_applicable";
  const failed = (code: string, message: string): Reply<T> => ({
    ok: false,
    error: { code, message, span: null, commit_outcome: outcome },
  });
  const started = performance.now();
  try {
    const response = await fetch(`http://127.0.0.1:${port}${path}`, {
      method: sql === undefined ? "GET" : "POST",
      headers: {
        Authorization: `Bearer ${token}`,
        ...(sql === undefined ? {} : { "Content-Type": "application/json" }),
      },
      body: sql === undefined ? undefined : JSON.stringify({ sql }),
      cache: "no-store",
      credentials: "omit",
      referrerPolicy: "no-referrer",
      signal,
    });
    const body = await response.json();
    if (response.ok) return { ok: true, data: body, roundTripMs: performance.now() - started };
    if (body?.error?.code) return { ok: false, error: body.error };
  } catch {
    if (signal?.aborted) return failed(STOPPED_WAITING, "Studio stopped waiting for the answer.");
  }
  return failed(NO_ANSWER, `No usable answer from 127.0.0.1:${port}.`);
}
