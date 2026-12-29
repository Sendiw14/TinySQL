import type { Metadata } from "next";
import { IndexList } from "@/components/tables";

export const metadata: Metadata = { title: "Indexes" };

export default function Page() {
  return <IndexList />;
}
