import type { MetadataRoute } from "next";
import { DOCS, NAV, SITE_URL } from "@/lib/site";

export const dynamic = "force-static";

export default function sitemap(): MetadataRoute.Sitemap {
  const paths = [...NAV.map(([href]) => href), ...DOCS.map((d) => `/docs/${d.slug}/`)];
  return paths.map((path) => ({ url: SITE_URL.replace(/\/$/, "") + path }));
}
