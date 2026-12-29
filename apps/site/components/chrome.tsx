import { buttonClass, Icon, Logo } from "@tinysql/ui";
import Link from "next/link";
import { DOCS, NAV, REPO, source } from "@/lib/site";
import { NavLink } from "./nav-link";

export const container = "mx-auto w-full max-w-[75rem] px-4 sm:px-6 lg:px-8";

function Links() {
  return (
    <>
      {NAV.map(([href, label]) => (
        <li key={href}>
          <NavLink href={href}>{label}</NavLink>
        </li>
      ))}
      <li>
        <a href={REPO} className="flex min-h-10 items-center px-3 text-sm font-medium hover:text-accent">
          GitHub
        </a>
      </li>
    </>
  );
}

export function Header() {
  return (
    <header className="border-b border-hairline bg-surface">
      <div className={`${container} relative flex min-h-16 items-center gap-4`}>
        <Link href="/" aria-label="TINYSQL home" className="flex">
          <Logo />
        </Link>
        <nav aria-label="Main" className="ml-auto max-md:hidden">
          <ul className="flex items-center gap-1">
            <Links />
          </ul>
        </nav>
        <Link href="/docs/getting-started/" className={`max-md:ml-auto ${buttonClass("primary")}`}>
          Get started
        </Link>
        <details className="md:hidden">
          <summary
            aria-label="Menu"
            className="-mr-2 flex size-10 list-none items-center justify-center [&::-webkit-details-marker]:hidden"
          >
            <Icon name="menu" />
          </summary>
          <nav
            aria-label="Main, small screen"
            className="absolute inset-x-0 top-full z-20 border-b border-hairline bg-surface px-1 py-3 shadow-overlay"
          >
            <ul>
              <Links />
            </ul>
          </nav>
        </details>
      </div>
    </header>
  );
}

export function Footer() {
  const group = (title: string, links: [string, string][]) => (
    <nav aria-label={title}>
      <h2 className="text-sm font-semibold">{title}</h2>
      <ul className="mt-3 space-y-1 text-sm">
        {links.map(([href, label]) => (
          <li key={href}>
            {href.startsWith("/") ? (
              <Link href={href} className="inline-block py-1 text-ink-2 hover:text-accent">
                {label}
              </Link>
            ) : (
              <a href={href} className="inline-block py-1 text-ink-2 hover:text-accent">
                {label}
              </a>
            )}
          </li>
        ))}
      </ul>
    </nav>
  );
  return (
    <footer className="mt-24 border-t border-hairline bg-surface">
      <div className={`${container} grid gap-10 py-12 sm:grid-cols-2 lg:grid-cols-[2fr_1fr_1fr_1fr]`}>
        <div className="max-w-sm space-y-3 text-sm text-ink-2">
          <Logo />
          <p>A small SQL database written from scratch in Rust, for learning. MIT license.</p>
          <p>This website is a set of static files. It runs no SQL, sets no cookies and collects nothing.</p>
        </div>
        {group("Product", [...NAV.map(([href, label]): [string, string] => [href, label]), [REPO, "GitHub"]])}
        {group(
          "Documentation",
          DOCS.map((d) => [`/docs/${d.slug}/`, d.title]),
        )}
        {group("Project", [
          [source("docs/decisions/README.md"), "Design decisions"],
          [source("CONTRIBUTING.md"), "Contributing"],
          [source("SECURITY.md"), "Report a security problem"],
          [source("LICENSE"), "License"],
        ])}
      </div>
    </footer>
  );
}
