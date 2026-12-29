import { CodeBlock } from "@tinysql/ui";
import Link from "next/link";
import { DataTable } from "@/components/data-table";
import { DocPage, docMetadata } from "@/components/doc-page";
import { grammar } from "@/lib/repo";

export const metadata = docMetadata("sql-dialect");

export default function SqlDialect() {
  return (
    <DocPage slug="sql-dialect">
      <h2>Types</h2>
      <DataTable
        caption="Data types"
        head={["Type", "Holds", "Written as"]}
        rows={[
          [<code key="t">INTEGER</code>, "Whole numbers from −2⁶³ to 2⁶³−1", <code key="e">42</code>],
          [
            <code key="t">REAL</code>,
            "64-bit decimal numbers. No infinity, no NaN. −0.0 is saved as 0.0.",
            <code key="e">3.0</code>,
          ],
          [<code key="t">TEXT</code>, "UTF-8 text, compared byte by byte", <code key="e">{"'it''s'"}</code>],
          [<code key="t">BOOLEAN</code>, "True or false", <code key="e">TRUE</code>],
        ]}
      />
      <p>
        Types never convert by themselves. <code>gpa &gt;= 3</code> is an error if <code>gpa</code> is a REAL.
        Write <code>gpa &gt;= 3.0</code>.
      </p>

      <h2>Tables</h2>
      <ul>
        <li>Every table has exactly one INTEGER PRIMARY KEY. Its value cannot be changed later.</li>
        <li>A column can be NOT NULL. Other columns become NULL when you leave them out of an INSERT.</li>
        <li>
          Names use letters, digits and underscores, up to 64 bytes. Upper and lower case are the same, and
          names are shown in lower case.
        </li>
        <li>
          A table can have one extra index, on an INTEGER column that is not the primary key. Values in it may
          repeat.
        </li>
      </ul>
      <CodeBlock
        label="Create a table and its index"
        code={`CREATE TABLE books (\n  id INTEGER PRIMARY KEY,\n  title TEXT NOT NULL,\n  year INTEGER\n);\nCREATE INDEX by_year ON books (year);`}
      />

      <h2>Changing rows</h2>
      <p>
        INSERT adds one row and names its columns. UPDATE and DELETE always need a WHERE, so a forgotten
        condition cannot empty a table. To change every row, say so: <code>WHERE id IS NOT NULL</code>.
      </p>
      <CodeBlock
        label="Insert, update, delete"
        code={`INSERT INTO books (id, title, year) VALUES (1, 'Dune', 1965);\nUPDATE books SET year = 1966 WHERE id = 1;\nDELETE FROM books WHERE year < 1900;`}
      />

      <h2>Reading rows</h2>
      <ul>
        <li>
          Conditions compare a column with a value. Combine them with NOT, AND, OR and parentheses. NOT binds
          first, OR last.
        </li>
        <li>
          Comparing with NULL is never true. Use <code>IS NULL</code> or <code>IS NOT NULL</code>.
        </li>
        <li>
          ORDER BY takes one column. NULL comes last in both directions, and equal values follow the primary
          key.
        </li>
        <li>Without ORDER BY the order of rows can change.</li>
        <li>
          <code>COUNT(*)</code> stands alone, with an optional WHERE.
        </li>
      </ul>
      <CodeBlock
        label="Select"
        code={`SELECT title, year FROM books WHERE year >= 1960 AND NOT id = 7 ORDER BY year DESC LIMIT 10;\nSELECT COUNT(*) FROM books WHERE year IS NULL;`}
      />

      <h2>Seeing the plan</h2>
      <p>
        Put EXPLAIN in front of a SELECT. TINYSQL prints how it would find the rows and does not run the
        query. The <Link href="/architecture/#plan">architecture page</Link> lists the rules.
      </p>

      <h2>Transactions</h2>
      <p>
        BEGIN, COMMIT and ROLLBACK work in the shell. CREATE statements must stand outside of them. After any
        error inside a transaction, only ROLLBACK is accepted.{" "}
        <Link href="/docs/transactions/">More on transactions</Link>
      </p>

      <h2>What it rejects</h2>
      <p>
        JOIN, GROUP BY, HAVING, DISTINCT, subqueries, OFFSET, DROP, ALTER, expressions such as{" "}
        <code>year + 1</code>, functions other than <code>COUNT(*)</code>, names in double quotes, and{" "}
        <code>&lt;&gt;</code>. Use <code>!=</code> instead. The error shows where the unsupported part starts.
      </p>

      <h2>Limits</h2>
      <DataTable
        caption="Limits"
        head={["What", "Limit"]}
        rows={[
          ["One statement", "256 KiB, 65,536 tokens, 32 nested levels"],
          ["One row", "3,000 bytes"],
          ["One table", "64 columns"],
          ["One database", "128 tables, 1 GiB"],
          ["One result", "10,000 rows"],
          ["Rows examined by one statement", "1,000,000"],
          ["Rows sorted by one statement", "100,000 rows or 64 MiB"],
          ["Pages changed by one transaction", "1,024, which is 4 MiB"],
        ]}
      />
      <p>A statement over a limit fails with an error. It never returns a shortened result.</p>

      <h2>Full grammar</h2>
      <p>
        Comments start with <code>--</code> or stand between <code>/*</code> and <code>*/</code>.
      </p>
      <CodeBlock label="EBNF, from the specification" code={grammar()} />
    </DocPage>
  );
}
