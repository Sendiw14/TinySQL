import type { ReactNode } from "react";
import { container } from "@/components/chrome";
import { NavLink } from "@/components/nav-link";
import { DOCS } from "@/lib/site";

export default function DocsLayout({ children }: { children: ReactNode }) {
  return (
    <div className={`${container} grid gap-x-12 gap-y-8 py-10 lg:grid-cols-[14rem_minmax(0,1fr)] lg:py-14`}>
      <nav aria-label="Docs">
        <ul className="flex flex-wrap gap-1 lg:sticky lg:top-8 lg:block lg:space-y-1">
          <li>
            <NavLink href="/docs/" exact>
              Overview
            </NavLink>
          </li>
          {DOCS.map((doc) => (
            <li key={doc.slug}>
              <NavLink href={`/docs/${doc.slug}/`}>{doc.title}</NavLink>
            </li>
          ))}
        </ul>
      </nav>
      <div className="min-w-0 max-w-4xl">{children}</div>
    </div>
  );
}
