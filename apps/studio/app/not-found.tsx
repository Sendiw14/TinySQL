import { buttonClass } from "@tinysql/ui";
import Link from "next/link";

export default function NotFound() {
  return (
    <main className="mx-auto max-w-xl px-4 py-24">
      <h1 className="text-3xl font-semibold">This page does not exist</h1>
      <p className="mt-4 text-ink-2">The address may be mistyped. Your database is not affected.</p>
      <Link href="/studio" className={`mt-8 ${buttonClass("primary")}`}>
        Back to workspace
      </Link>
    </main>
  );
}
