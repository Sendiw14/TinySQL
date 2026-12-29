"use client";

import { buttonClass, CodeBlock, inputClass, Logo, Notice } from "@tinysql/ui";
import { type FormEvent, useState } from "react";
import { type ApiError, NO_ANSWER } from "@/lib/api";
import { useSession } from "@/lib/session";

function ConnectError({ error, port }: { error: ApiError; port: string }) {
  if (error.code === "HTTP_UNAUTHORIZED") {
    return (
      <Notice tone="error" title="The token does not match" role="alert">
        <p>The server prints a new token at every start. Copy the whole line after “Token:”.</p>
      </Notice>
    );
  }
  if (error.code === NO_ANSWER) {
    return (
      <Notice tone="error" title={`No answer from 127.0.0.1:${port}`} role="alert">
        <p>Start the server as shown below, and check that the port matches the address it prints.</p>
        <p>
          If it is running, it may not accept this page. Start it with{" "}
          <code className="font-mono break-all">--studio-origin {window.location.origin}</code>
        </p>
      </Notice>
    );
  }
  return (
    <Notice tone="error" title={error.message} role="alert">
      <p className="font-mono text-xs">{error.code}</p>
    </Notice>
  );
}

export function ConnectForm() {
  const { connect, notice } = useSession();
  const [busy, setBusy] = useState(false);
  const [visible, setVisible] = useState(false);
  const [failure, setFailure] = useState<{ error: ApiError; port: string } | null>(null);

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const data = new FormData(event.currentTarget);
    const port = String(data.get("port"));
    setBusy(true);
    setFailure(null);
    const error = await connect({ port: Number(port), token: String(data.get("token")).trim() });
    setBusy(false);
    if (error) setFailure({ error, port });
  };

  return (
    <div className="mx-auto max-w-lg space-y-8">
      <Logo />
      <div>
        <h1 className="text-3xl font-semibold">Connect to your database</h1>
        <p className="mt-3 text-ink-2">
          Studio talks only to a TINYSQL server on this computer. Nothing leaves it.
        </p>
      </div>
      {notice ? <Notice tone="warning" title={notice} role="status" /> : null}
      <form onSubmit={submit} className="space-y-5 rounded-panel border border-hairline bg-surface p-5">
        <div>
          <label htmlFor="port" className="font-medium">
            Server address
          </label>
          <div className="mt-1 flex items-center gap-1 font-mono">
            <span>http://127.0.0.1:</span>
            <input
              id="port"
              name="port"
              type="number"
              min={1}
              max={65535}
              defaultValue={8787}
              required
              className={`${inputClass} max-w-28`}
            />
          </div>
        </div>
        <div>
          <label htmlFor="token" className="font-medium">
            Token
          </label>
          <div className="mt-1 flex gap-2">
            <input
              id="token"
              name="token"
              type={visible ? "text" : "password"}
              autoComplete="off"
              autoCapitalize="none"
              spellCheck={false}
              required
              // biome-ignore lint/a11y/noAutofocus: the only task on this page is to paste the token
              autoFocus
              aria-describedby="token-help"
              className={`${inputClass} font-mono`}
            />
            <button type="button" onClick={() => setVisible(!visible)} className={buttonClass()}>
              {visible ? "Hide" : "Show"}
              <span className="sr-only">token</span>
            </button>
          </div>
          <p id="token-help" className="mt-2 text-sm text-ink-2">
            The server prints it when it starts. Studio keeps it in memory only, so a reload forgets it.
          </p>
        </div>
        <button type="submit" disabled={busy} className={`w-full ${buttonClass("primary")}`}>
          {busy ? "Connecting…" : "Connect"}
        </button>
        {failure ? <ConnectError {...failure} /> : null}
      </form>
      <section aria-labelledby="start" className="space-y-3">
        <h2 id="start" className="text-lg font-semibold">
          Start the server first
        </h2>
        <CodeBlock
          label="In the TinySQL folder"
          code="cargo run --release -p tinysql-cli -- serve my-data.tinydb"
        />
        <p className="text-sm text-ink-2">
          No database yet? Run the same command with{" "}
          <code className="font-mono">shell --create my-data.tinydb</code> once, then{" "}
          <code className="font-mono">.quit</code>.
        </p>
      </section>
    </div>
  );
}
