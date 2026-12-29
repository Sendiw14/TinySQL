import { buttonClass } from "@tinysql/ui";
import type { Metadata } from "next";
import Link from "next/link";
import { container } from "@/components/chrome";

export const metadata: Metadata = { title: "Page not found" };

export default function NotFound() {
  return (
    <div className={`${container} py-24`}>
      <h1 className="text-3xl sm:text-4xl font-semibold tracking-tight">No page has this address</h1>
      <p className="mt-4 max-w-[60ch] text-lg text-ink-2">The link may be old, or the address has a typo.</p>
      <div className="mt-8 flex flex-wrap gap-3">
        <Link href="/docs/" className={buttonClass("primary")}>
          Browse the docs
        </Link>
        <Link href="/" className={buttonClass()}>
          Go to the start page
        </Link>
      </div>
    </div>
  );
}
