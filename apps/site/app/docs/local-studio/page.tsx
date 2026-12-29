import { CodeBlock, Notice } from "@tinysql/ui";
import Image from "next/image";
import Link from "next/link";
import { DocPage, docMetadata } from "@/components/doc-page";
import connect from "@/public/studio-connect.png";

export const metadata = docMetadata("local-studio");

export default function LocalStudio() {
  return (
    <DocPage slug="local-studio">
      <p>
        Studio is a small web app that you run yourself. Your browser talks directly to the TINYSQL server on
        the same computer. This website cannot see it.
      </p>

      <h2>Start the server</h2>
      <CodeBlock label="Terminal 1" code="cargo run --release -p tinysql-cli -- serve my-data.tinydb" />
      <p>
        It prints an address and a token. The file must exist, and no shell may have it open. Leave this
        terminal running.
      </p>

      <h2>Start Studio</h2>
      <p>You need Node.js 26 and pnpm 9.</p>
      <CodeBlock
        label="Terminal 2"
        code={"pnpm install\npnpm --filter @tinysql/studio build\npnpm --filter @tinysql/studio start"}
      />
      <p>
        Open <code>http://127.0.0.1:3100</code>, enter the port and paste the token.
      </p>
      <Image
        src={connect}
        alt="The connect page of Studio with a field for the port, a field for the token and a button to connect."
        className="rounded-control border border-control"
      />

      <h2>What you can do</h2>
      <ul>
        <li>Run a statement with the button, or with Command and Enter (Ctrl and Enter on Linux).</li>
        <li>See results with exact values. NULL looks different from the text “NULL”.</li>
        <li>See the plan of a SELECT without running it.</li>
        <li>Browse tables, columns and indexes.</li>
        <li>See how long statements took in this session.</li>
      </ul>

      <h2>What Studio keeps</h2>
      <p>
        The token, your statements and your results live only in the memory of the browser tab. Reload the
        page and they are gone. Only display settings are stored in the browser.
      </p>

      <h2>Safety</h2>
      <ul>
        <li>The server accepts connections only from this computer.</li>
        <li>Without the token every request is refused. Each start of the server makes a new token.</li>
        <li>Other websites in your browser are refused, even if they know the port.</li>
      </ul>
      <Notice tone="warning" title="The token gives full access to the database">
        <p>Do not share it, and do not paste it into other pages. To cancel it, restart the server.</p>
      </Notice>
      <p>
        Problems connecting? See <Link href="/docs/troubleshooting/">Troubleshooting</Link>.
      </p>
    </DocPage>
  );
}
