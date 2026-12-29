"use client";

import { useEffect, useState } from "react";
import { Icon } from "./index";
import { ScrollRegion } from "./scroll-region";

export function CodeBlock({ code, label }: { code: string; label: string }) {
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  useEffect(() => {
    if (state === "idle") return;
    const timer = setTimeout(() => setState("idle"), 2000);
    return () => clearTimeout(timer);
  }, [state]);
  const copy = () =>
    navigator.clipboard.writeText(code).then(
      () => setState("copied"),
      () => setState("failed"),
    );
  return (
    <figure className="overflow-hidden rounded-panel border border-hairline bg-elevated">
      <figcaption className="flex min-h-10 items-center justify-between gap-4 border-b border-hairline pl-4 text-sm text-ink-2">
        {label}
        <button
          type="button"
          onClick={copy}
          aria-label={`Copy: ${label}`}
          className="inline-flex min-h-10 items-center gap-1.5 px-3 text-ink hover:text-accent"
        >
          <Icon name={state === "copied" ? "check" : "copy"} />
          <span aria-live="polite">
            {state === "copied" ? "Copied" : state === "failed" ? "Select and copy by hand" : "Copy"}
          </span>
        </button>
      </figcaption>
      <ScrollRegion label={label} className="p-4">
        <pre className="font-mono text-sm leading-relaxed">{code}</pre>
      </ScrollRegion>
    </figure>
  );
}
