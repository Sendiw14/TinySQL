import type { Metadata } from "next";
import { TableDetail } from "@/components/tables";

export const metadata: Metadata = { title: "Table" };

export default async function Page({ params }: PageProps<"/studio/tables/[table]">) {
  // Only looked up in the schema the browser has loaded. It never becomes part of a statement unchecked.
  return <TableDetail name={(await params).table} />;
}
