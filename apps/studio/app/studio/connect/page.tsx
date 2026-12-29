import type { Metadata } from "next";
import { ConnectForm } from "@/components/connect-form";

export const metadata: Metadata = { title: "Connect" };

export default function Page() {
  return <ConnectForm />;
}
