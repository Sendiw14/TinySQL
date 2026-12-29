import Link from "next/link";
import type { ReactNode } from "react";
import { pageMetadata } from "@/lib/metadata";
import { DOCS, type DocSlug, source } from "@/lib/site";

const find = (slug: DocSlug) => DOCS.findIndex((d) => d.slug === slug);

export function docMetadata(slug: DocSlug) {
  const doc = DOCS[find(slug)];
  return pageMetadata(`/docs/${slug}/`, doc?.title ?? "", doc?.description ?? "");
}

export function DocPage({ slug, children }: { slug: DocSlug; children: ReactNode }) {
  const at = find(slug);
  const doc = DOCS[at];
  const near = [
    ["Previous", DOCS[at - 1]],
    ["Next", DOCS[at + 1]],
  ] as const;
  return (
    <>
      <nav aria-label="Breadcrumb" className="text-sm text-ink-2">
        <Link href="/docs/" className="text-link">
          Docs
        </Link>{" "}
        / <span aria-current="page">{doc?.title}</span>
      </nav>
      <h1 className="mt-4 text-3xl sm:text-4xl font-semibold tracking-tight">{doc?.title}</h1>
      <p className="mt-4 max-w-[60ch] text-lg text-ink-2">{doc?.description}</p>
      <div className="prose mt-8">{children}</div>
      <nav
        aria-label="Next pages"
        className="mt-16 flex flex-wrap justify-between gap-6 border-t border-hairline pt-6"
      >
        {near.map(([label, other]) =>
          other ? (
            <Link key={label} href={`/docs/${other.slug}/`} className="group">
              <span className="block text-sm text-ink-2">{label}</span>
              <span className="font-medium text-accent group-hover:underline">{other.title}</span>
            </Link>
          ) : null,
        )}
      </nav>
      <p className="mt-8 text-sm">
        <a href={source(`apps/site/app/docs/${slug}/page.tsx`)} className="text-link">
          Suggest a change to this page on GitHub
        </a>
      </p>
    </>
  );
}
