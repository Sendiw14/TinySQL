import { CodeBlock, Notice } from "@tinysql/ui";
import Link from "next/link";
import { DocPage, docMetadata } from "@/components/doc-page";
import { demoOutput, demoSql, reopenOutput } from "@/lib/repo";
import { REPO } from "@/lib/site";

export const metadata = docMetadata("getting-started");

export default function GettingStarted() {
  return (
    <DocPage slug="getting-started">
      <h2>What you need</h2>
      <ul>
        <li>macOS with an APFS disk, or Linux with ext4. Windows does not work.</li>
        <li>
          Git, and Rust from <a href="https://rustup.rs">rustup.rs</a>. Rustup picks the right version by
          itself.
        </li>
        <li>
          Only for Studio: Node.js and pnpm. See <Link href="/docs/local-studio/">Local Studio</Link>.
        </li>
      </ul>

      <h2>Create a database</h2>
      <CodeBlock
        label="Terminal: build and create"
        code={`git clone ${REPO}.git\ncd TinySQL\ncargo run --release -p tinysql-cli -- shell --create my-data.tinydb`}
      />
      <p>
        The first run downloads a few Rust packages and compiles. Then the shell waits for a statement. Every
        statement ends with a semicolon.
      </p>

      <h2>Run some statements</h2>
      <p>Paste this, or type your own.</p>
      <CodeBlock label="In the shell" code={demoSql} />
      <p>You will see:</p>
      <CodeBlock label="Output" code={demoOutput} />
      <p>
        The last block is a plan. It says that TINYSQL uses the index <code>by_year</code> to find the rows
        and then checks <code>active</code> on each of them.
      </p>

      <h2>Close it and come back</h2>
      <p>
        Type <code>.quit</code>. The data is in <code>my-data.tinydb</code>. Open it again, this time without{" "}
        <code>--create</code>:
      </p>
      <CodeBlock
        label="Terminal: open again"
        code="cargo run --release -p tinysql-cli -- shell my-data.tinydb"
      />
      <CodeBlock
        label="In the shell, after reopening"
        code="SELECT * FROM students WHERE year = 2026 ORDER BY id;"
      />
      <CodeBlock label="Output after reopening" code={reopenOutput} />

      <h2>Make a backup</h2>
      <p>
        First close every shell and server that uses the file. Then copy <code>my-data.tinydb</code>. If a
        file <code>my-data.tinydb.wal</code> is next to it and is not empty, copy both together.
      </p>
      <Notice tone="warning" title="Never copy a database that is in use">
        <p>The copy can miss changes or mix old and new pages.</p>
      </Notice>
      <Notice tone="warning" title="This is a learning project">
        <p>Do not keep your only copy of important data in it.</p>
      </Notice>
    </DocPage>
  );
}
