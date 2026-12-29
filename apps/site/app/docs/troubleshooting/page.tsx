import { CodeBlock, Notice } from "@tinysql/ui";
import Link from "next/link";
import { DocPage, docMetadata } from "@/components/doc-page";
import { REPO } from "@/lib/site";

export const metadata = docMetadata("troubleshooting");

export default function Troubleshooting() {
  return (
    <DocPage slug="troubleshooting">
      <h2>Opening a file</h2>
      <h3>LOCKED: the database is open in another process</h3>
      <p>
        Only one program can use a file. Close the other shell or stop the server. If a program crashed, its
        lock is gone already. Do not delete any files.
      </p>
      <h3>CORRUPT_FILE or CORRUPT_WAL</h3>
      <p>
        A check found damage, and TINYSQL changed nothing. First copy the <code>.tinydb</code> file and the{" "}
        <code>.wal</code> file to a safe place. Then restore a backup. There is no repair tool.
      </p>
      <Notice tone="error" title="Do not delete the .wal file to make the error go away">
        <p>It can hold the only copy of your last changes.</p>
      </Notice>
      <h3>FORMAT_VERSION</h3>
      <p>
        The file is not a TINYSQL database, or a different version made it. Use the version that created it.
      </p>
      <h3>UNSUPPORTED_FILESYSTEM</h3>
      <p>
        TINYSQL supports APFS and ext4. Move the file to such a disk. The option{" "}
        <code>--allow-unsupported-fs</code> opens it anyway, but then saved changes may be lost in a crash.
      </p>
      <h3>UNSUPPORTED_PATH, creation was interrupted</h3>
      <p>
        The program died while it created the database. The message names a leftover file such as{" "}
        <code>my-data.tinydb.tmp-0123456789abcdef</code>. Delete that file and only that file. Then open the
        database again.
      </p>
      <h3>UNSUPPORTED_PATH, link</h3>
      <p>
        The path is a symbolic link, or the file has a second name. Two names could defeat the lock. Use the
        real path, and remove the second name.
      </p>

      <h2>Check a database</h2>
      <p>
        This finishes an interrupted commit if there is one. Then it reads every page and compares every index
        with its table.
      </p>
      <CodeBlock label="Terminal" code="cargo run --release -p tinysql-cli -- doctor my-data.tinydb" />

      <h2>Running statements</h2>
      <h3>TYPE_MISMATCH with a number</h3>
      <p>
        A REAL column needs a decimal point: <code>3.0</code>, not <code>3</code>.
      </p>
      <h3>TXN_ABORTED</h3>
      <p>
        An earlier statement in the transaction failed. Run <code>ROLLBACK</code> and start again.
      </p>
      <h3>QUARANTINED, READ_ONLY_DEGRADED or COMMIT_OUTCOME_UNCERTAIN</h3>
      <p>
        The disk reported an error during a commit. Close the program and open the file again. Then check your
        data. <Link href="/docs/transactions/">What each result means</Link>
      </p>
      <h3>NO_SPACE although the disk has room</h3>
      <p>
        The file reached 1 GiB. Deleted rows do not free space. Read the rows you need and insert them into a
        new database.
      </p>

      <h2>Studio</h2>
      <h3>Studio cannot reach the server</h3>
      <ul>
        <li>
          Is <code>tinysql serve</code> still running in its terminal?
        </li>
        <li>Is the port in Studio the one that the server printed?</li>
        <li>
          Is Studio open at <code>http://127.0.0.1:3100</code>? For another address, start the server with{" "}
          <code>--studio-origin</code>.
        </li>
      </ul>
      <h3>The token is not accepted</h3>
      <p>Each start of the server makes a new token. Copy the one from the current run.</p>
      <h3>The connection broke while a change was running</h3>
      <p>The change may be saved. Connect again and look at the data before you repeat it.</p>

      <h2>Report a problem</h2>
      <p>
        Open an <a href={`${REPO}/issues`}>issue on GitHub</a> with the command, the error code and your
        operating system. Do not attach a database with private data, and never post a token.
      </p>
    </DocPage>
  );
}
