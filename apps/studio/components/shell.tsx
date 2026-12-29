"use client";

import { buttonClass, Icon, Logo, Notice, Pill, SkipLink } from "@tinysql/ui";
import Link from "next/link";
import { usePathname, useRouter } from "next/navigation";
import { type ReactNode, useEffect, useRef } from "react";
import { useSession } from "@/lib/session";

const LINKS = [
  ["/studio", "Workspace"],
  ["/studio/tables", "Tables"],
  ["/studio/indexes", "Indexes"],
  ["/studio/insights", "Insights"],
  ["/studio/settings", "Settings"],
] as const;

export function ConnectionStatus() {
  const { health, reachable } = useSession();
  if (!reachable) return <Pill tone="error">Server not answering</Pill>;
  if (health?.status === "read_only_degraded") return <Pill tone="warning">Read only</Pill>;
  if (health?.status === "quarantined") return <Pill tone="error">Restart needed</Pill>;
  return <Pill tone="success">Connected</Pill>;
}

function Navigation({ onNavigate }: { onNavigate?: () => void }) {
  const path = usePathname();
  const { tables } = useSession();
  const item = (href: string, label: string, mono = false) => {
    const current = path === href;
    return (
      <li key={href}>
        <Link
          href={href}
          onClick={onNavigate}
          aria-current={current ? "page" : undefined}
          className={`flex min-h-9 items-center rounded-control border-l-2 px-3 text-sm break-all ${mono ? "font-mono" : ""} ${
            current
              ? "border-accent bg-muted font-medium text-accent"
              : "border-transparent hover:bg-elevated"
          }`}
        >
          {label}
        </Link>
      </li>
    );
  };
  return (
    <nav aria-label="Studio" className="space-y-6">
      <ul className="space-y-1">{LINKS.map(([href, label]) => item(href, label))}</ul>
      {tables && tables.length > 0 ? (
        <div>
          <h2 className="px-3 text-sm font-semibold">Tables in this file</h2>
          <ul className="mt-2 space-y-1">
            {tables.map((t) => item(`/studio/tables/${t.name}`, t.name, true))}
          </ul>
        </div>
      ) : null}
    </nav>
  );
}

function Banner() {
  const { health, reachable, refresh, connection } = useSession();
  if (!reachable) {
    return (
      <Notice tone="error" title={`No answer from 127.0.0.1:${connection?.port}`} role="alert">
        <p>The server may have stopped. Look at the terminal where you started it.</p>
        <button type="button" onClick={() => refresh()} className={buttonClass()}>
          Try again
        </button>
      </Notice>
    );
  }
  if (health?.status === "read_only_degraded") {
    return (
      <Notice tone="warning" title="The database is read only until the server restarts" role="status">
        <p>
          Your last change is saved in the log file, but copying it to the database file failed. Stop the
          server with Ctrl-C and start it again: it finishes the copy when it opens the file.
        </p>
      </Notice>
    );
  }
  if (health?.status === "quarantined") {
    return (
      <Notice tone="error" title="The server refuses all statements until it restarts" role="alert">
        <p>
          A commit failed. Stop the server with Ctrl-C and start it again with the same file, connect with the
          new token, then check your data with a SELECT.
        </p>
      </Notice>
    );
  }
  return null;
}

export function Shell({ children }: { children: ReactNode }) {
  const { connection, disconnect } = useSession();
  const router = useRouter();
  const connecting = usePathname() === "/studio/connect";
  const drawer = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    if (!connection && !connecting) router.replace("/studio/connect");
    if (connection && connecting) router.replace("/studio");
  }, [connection, connecting, router]);

  if (!connection || connecting) {
    return (
      <>
        <SkipLink />
        <main id="main" className="min-h-dvh px-4 py-12">
          {connecting ? children : <p className="text-center text-ink-2">Opening the connection page…</p>}
        </main>
      </>
    );
  }
  return (
    <div className="flex min-h-dvh flex-col">
      <SkipLink />
      <header className="flex min-h-14 items-center gap-4 border-b border-hairline bg-surface px-4">
        <button
          type="button"
          aria-label="Open menu"
          onClick={() => drawer.current?.showModal()}
          className="-ml-2 inline-flex size-10 items-center justify-center md:hidden"
        >
          <Icon name="menu" />
        </button>
        <Link href="/studio" aria-label="TINYSQL Studio workspace" className="flex">
          <Logo />
        </Link>
        <div className="ml-auto flex items-center gap-4">
          <ConnectionStatus />
          <button type="button" onClick={() => disconnect()} className={`max-sm:hidden ${buttonClass()}`}>
            Disconnect
          </button>
        </div>
      </header>
      {/* The browser traps focus in a modal dialog and gives it back on close. */}
      <dialog
        ref={drawer}
        aria-label="Menu"
        className="m-0 h-dvh max-h-none w-72 max-w-[85vw] bg-surface p-4 shadow-overlay"
      >
        <button type="button" onClick={() => drawer.current?.close()} className={`mb-4 ${buttonClass()}`}>
          <Icon name="close" />
          Close menu
        </button>
        <Navigation onNavigate={() => drawer.current?.close()} />
        <button type="button" onClick={() => disconnect()} className={`mt-6 ${buttonClass()}`}>
          Disconnect
        </button>
      </dialog>
      <div className="flex flex-1">
        <aside className="w-60 shrink-0 border-r border-hairline bg-surface p-3 max-md:hidden">
          <Navigation />
        </aside>
        <main id="main" className="min-w-0 flex-1 space-y-6 p-4 lg:p-6">
          <Banner />
          {children}
        </main>
      </div>
    </div>
  );
}
