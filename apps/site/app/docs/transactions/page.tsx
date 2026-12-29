import { CodeBlock, Notice } from "@tinysql/ui";
import Link from "next/link";
import { CommitSteps } from "@/components/commit-steps";
import { DataTable } from "@/components/data-table";
import { DocPage, docMetadata } from "@/components/doc-page";

export const metadata = docMetadata("transactions");

export default function Transactions() {
  return (
    <DocPage slug="transactions">
      <p>
        Every statement that changes something is a transaction of its own. In the shell you can also group
        several:
      </p>
      <CodeBlock
        label="In the shell"
        code={`BEGIN;\nUPDATE accounts SET balance = 50 WHERE id = 1;\nUPDATE accounts SET balance = 150 WHERE id = 2;\nCOMMIT;`}
      />
      <p>
        ROLLBACK drops the changes instead. After an error inside a transaction, only ROLLBACK is accepted.
        Leaving the shell drops an open transaction too. The <Link href="/docs/api/">local API</Link> has no
        BEGIN: each request stands alone.
      </p>

      <h2>What COMMIT promises</h2>
      <p>
        When the shell reports success, all changes are in the log and the operating system has confirmed that
        the log is saved. If the program is killed right after, the next start finishes the work.
      </p>
      <CommitSteps />

      <h2>What you can see, and what it means</h2>
      <DataTable
        caption="Results of a commit"
        head={["You see", "Your change", "What to do"]}
        rows={[
          ["Success", "Saved", "Nothing"],
          [
            <code key="c">NO_SPACE</code>,
            "Not saved",
            "Free some disk space, or check whether the file reached 1 GiB. Then try again.",
          ],
          [
            <code key="c">IO_ERROR</code>,
            "Not saved",
            "Check the disk. If every statement now fails with QUARANTINED, close the program and open the file again.",
          ],
          [
            "A warning that the database is read-only",
            "Saved",
            "It is in the log but not yet in the main file. Close and open the database to finish. Keep the .wal file.",
          ],
          [
            <code key="c">COMMIT_OUTCOME_UNCERTAIN</code>,
            "Unknown",
            "Close and open the database. Then look at the data before you repeat anything.",
          ],
        ]}
      />
      <Notice tone="warning" title="Do not repeat a statement with an unknown result">
        <p>
          The change may be saved already. Repeating it could apply it twice. TINYSQL says “unknown” because
          the operating system failed at the one moment that decides, and it does not guess.
        </p>
      </Notice>

      <h2>After a crash</h2>
      <p>Opening a database always runs these checks. You do not have to do anything.</p>
      <ol>
        <li>Read the log. An unfinished transaction at its end is dropped.</li>
        <li>Check that the log belongs to this file and is not older than it.</li>
        <li>Save the log again, then copy its pages into the database file. Repeating this is harmless.</li>
        <li>Check the table definitions, then empty the log.</li>
      </ol>
      <p>
        If the log is damaged in the middle, or is from another database, TINYSQL refuses to open and changes
        nothing.
      </p>

      <h2>What was tested</h2>
      <p>
        The tests inject an error or a kill at every single file operation of a workload, and at pairs of
        them, and model a disk that loses or tears unsaved data. Another test kills the real program while it
        writes. Nobody pulled a real power plug, so TINYSQL makes no promise about power loss.
      </p>
    </DocPage>
  );
}
