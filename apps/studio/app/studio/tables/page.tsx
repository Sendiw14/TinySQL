import type { Metadata } from "next";
import { TableList } from "@/components/tables";

export const metadata: Metadata = { title: "Tables" };

export default function Page() {
  return <TableList />;
}
