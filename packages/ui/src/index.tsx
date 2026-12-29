import type { ReactNode } from "react";

export { CodeBlock } from "./code-block";
export { ScrollRegion } from "./scroll-region";

const PATHS = {
  check: "M3 8.5 6.5 12 13 4.5",
  warning: "M8 2 14.5 13.5h-13L8 2Zm0 4.5v3.5m0 1.7v.1",
  error: "M8 1.5a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13ZM5.5 5.5l5 5m0-5-5 5",
  info: "M8 1.5a6.5 6.5 0 1 1 0 13 6.5 6.5 0 0 1 0-13ZM8 7v4.5M8 4.6v.1",
  copy: "M5.5 5.5h8v8h-8zM10.5 5.5v-3h-8v8h3",
  menu: "M2 4h12M2 8h12M2 12h12",
  close: "m3.5 3.5 9 9m0-9-9 9",
  play: "M4.5 2.5v11l9-5.5-9-5.5Z",
  key: "M6 6.5a3 3 0 1 1-1.5 5.6A3 3 0 0 1 6 6.5Zm1.7 1L13.5 2m-2.7 2.6 2 2",
};

/** Decorative. Text or a label beside it always carries the meaning. */
export function Icon({ name, className = "" }: { name: keyof typeof PATHS; className?: string }) {
  return (
    <svg
      viewBox="0 0 16 16"
      aria-hidden="true"
      className={`size-4 shrink-0 fill-none stroke-current ${className}`}
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
    >
      <path d={PATHS[name]} />
    </svg>
  );
}

/** The mark is a slotted page: header, two slots at the top, rows growing from the bottom. */
export function Logo() {
  return (
    <span className="inline-flex items-center gap-2 font-mono font-semibold tracking-tight">
      <svg viewBox="0 0 20 24" aria-hidden="true" className="h-6 w-5">
        <rect
          x="1"
          y="1"
          width="18"
          height="22"
          rx="1.5"
          className="fill-surface stroke-ink"
          strokeWidth="1.5"
        />
        <path d="M1 6h18" className="stroke-ink" strokeWidth="1.5" />
        <path d="M4 9h2m2 0h2" className="stroke-accent" strokeWidth="1.75" />
        <path d="M4 19.5h12M4 16h12" className="stroke-accent" strokeWidth="2" />
      </svg>
      TINYSQL
    </span>
  );
}

const BUTTONS = {
  primary:
    "border-accent bg-accent text-white hover:border-accent-deep hover:bg-accent-deep disabled:border-control disabled:bg-elevated disabled:text-ink-2",
  secondary:
    "border-control bg-surface text-ink hover:border-accent hover:text-accent disabled:bg-elevated disabled:text-ink-2",
  danger: "border-destructive bg-surface text-destructive hover:bg-destructive hover:text-white",
};

export function buttonClass(kind: keyof typeof BUTTONS = "secondary") {
  return `inline-flex min-h-10 items-center justify-center gap-2 rounded-control border px-4 text-sm font-medium active:translate-y-px ${BUTTONS[kind]}`;
}

export const inputClass =
  "min-h-10 w-full rounded-control border border-control bg-surface px-3 text-base disabled:bg-elevated";

const TONES = {
  info: { icon: "info", style: "border-accent bg-muted", text: "text-accent" },
  success: { icon: "check", style: "border-success bg-surface", text: "text-success" },
  warning: { icon: "warning", style: "border-warning bg-surface", text: "text-warning" },
  error: { icon: "error", style: "border-destructive bg-surface", text: "text-destructive" },
} as const;

export type Tone = keyof typeof TONES;

export function Notice({
  tone,
  title,
  role,
  children,
}: {
  tone: Tone;
  title: string;
  role?: "alert" | "status";
  children?: ReactNode;
}) {
  const { icon, style, text } = TONES[tone];
  return (
    <div role={role} className={`rounded-control border border-l-4 p-4 ${style}`}>
      <p className={`flex items-start gap-2 font-semibold ${text}`}>
        <Icon name={icon} className="mt-1" />
        {title}
      </p>
      {children ? <div className="mt-2 space-y-2 pl-6 text-sm">{children}</div> : null}
    </div>
  );
}

export function Pill({ tone, children }: { tone: Tone; children: ReactNode }) {
  const { icon, text } = TONES[tone];
  return (
    <span className={`inline-flex items-center gap-1.5 text-sm font-medium ${text}`}>
      <Icon name={icon} />
      {children}
    </span>
  );
}

export function SkipLink() {
  return (
    <a
      href="#main"
      className="fixed top-2 left-2 z-50 -translate-y-20 rounded-control bg-accent px-4 py-2 text-white focus:translate-y-0"
    >
      Skip to content
    </a>
  );
}
