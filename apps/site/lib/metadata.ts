import type { Metadata } from "next";

export function pageMetadata(path: string, title: string, description: string): Metadata {
  return {
    title,
    description,
    alternates: { canonical: path },
    openGraph: {
      title,
      description,
      url: path,
      siteName: "TINYSQL",
      type: "website",
      images: [{ url: "/preview.png", width: 1200, height: 630, alt: "The start page of TINYSQL" }],
    },
    twitter: { card: "summary_large_image" },
  };
}
