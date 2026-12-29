import type { NextConfig } from "next";
import { SITE_URL } from "./lib/site";

const config: NextConfig = {
  output: "export",
  // Folders with an index.html work on every static host.
  trailingSlash: true,
  basePath: new URL(SITE_URL).pathname.replace(/\/$/, ""),
  images: { unoptimized: true },
  transpilePackages: ["@tinysql/ui"],
};

export default config;
