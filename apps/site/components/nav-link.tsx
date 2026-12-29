"use client";

import Link from "next/link";
import { usePathname } from "next/navigation";
import type { ReactNode } from "react";

/** `exact` is for a list where a parent page is an entry of its own. */
export function NavLink({
  href,
  exact = false,
  children,
}: {
  href: string;
  exact?: boolean;
  children: ReactNode;
}) {
  const path = usePathname();
  const inside = !exact && href !== "/" && path.startsWith(href);
  const current = path === href || inside;
  return (
    <Link
      href={href}
      aria-current={path === href ? "page" : inside ? "true" : undefined}
      className={`flex min-h-10 items-center rounded-control px-3 text-sm font-medium ${current ? "bg-muted text-accent" : "hover:text-accent"}`}
    >
      {children}
    </Link>
  );
}
