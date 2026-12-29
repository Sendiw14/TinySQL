export const REPO = "https://github.com/Sendiw14/TinySQL";

/** Set SITE_URL when you build for a real address. A path such as https://name.github.io/TinySQL works too. */
export const SITE_URL = process.env.SITE_URL ?? "https://tinysql.example";

export const source = (path: string) => `${REPO}/blob/main/${path}`;

export const NAV = [
  ["/", "Product"],
  ["/architecture/", "Architecture"],
  ["/docs/", "Docs"],
  ["/changelog/", "Changelog"],
] as const;

export const DOCS = [
  {
    slug: "getting-started",
    title: "Getting started",
    description: "Build TINYSQL, run your first statements and see them survive a restart.",
  },
  {
    slug: "sql-dialect",
    title: "SQL dialect",
    description: "Every statement TINYSQL accepts, how NULL and sorting work, and what it rejects.",
  },
  {
    slug: "file-format",
    title: "File format",
    description: "Where each byte of a database file lives: superblock, pages, rows and index entries.",
  },
  {
    slug: "transactions",
    title: "Transactions",
    description: "What COMMIT promises, what happens after a crash, and what an unknown result means.",
  },
  {
    slug: "local-studio",
    title: "Local Studio",
    description: "Start the browser workbench, connect it with a token and understand what it can see.",
  },
  {
    slug: "api",
    title: "Local API",
    description: "The three HTTP routes that Studio uses, with real requests, answers and errors.",
  },
  {
    slug: "troubleshooting",
    title: "Troubleshooting",
    description: "What each problem means and the next safe step.",
  },
] as const;

export type DocSlug = (typeof DOCS)[number]["slug"];
