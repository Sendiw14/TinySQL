import Link from "next/link";
import { pageMetadata } from "@/lib/metadata";
import { DOCS, source } from "@/lib/site";

export const metadata = pageMetadata("/docs/", "Docs", "Guides and reference for TINYSQL.");

export default function Docs() {
  return (
    <>
      <h1 className="text-3xl sm:text-4xl font-semibold tracking-tight">Docs</h1>
      <p className="mt-4 max-w-[60ch] text-lg text-ink-2">
        New here? Start with{" "}
        <Link href="/docs/getting-started/" className="text-link">
          Getting started
        </Link>
        . The other pages are for looking things up.
      </p>
      <dl className="mt-10 divide-y divide-hairline border-y border-hairline">
        {DOCS.map((doc) => (
          <div key={doc.slug} className="grid gap-x-8 gap-y-1 py-4 sm:grid-cols-[11rem_1fr]">
            <dt className="font-semibold">
              <Link href={`/docs/${doc.slug}/`} className="text-link">
                {doc.title}
              </Link>
            </dt>
            <dd>{doc.description}</dd>
          </div>
        ))}
      </dl>
      <p className="mt-8 max-w-[68ch]">
        For the reasons behind the design, read the{" "}
        <a href={source("docs/decisions/README.md")} className="text-link">
          decision records
        </a>{" "}
        in the repository.
      </p>
    </>
  );
}
