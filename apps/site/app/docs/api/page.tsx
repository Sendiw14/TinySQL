import { CodeBlock, Notice } from "@tinysql/ui";
import Link from "next/link";
import { DataTable } from "@/components/data-table";
import { DocPage, docMetadata } from "@/components/doc-page";
import { errorCodes, fixture } from "@/lib/repo";
import { source } from "@/lib/site";

export const metadata = docMetadata("api");

const json = (value: unknown) => JSON.stringify(value, null, 2);

function Example({ name, title }: { name: string; title: string }) {
  const { request, status, body } = fixture(name);
  return (
    <>
      <h3>{title}</h3>
      <CodeBlock
        label={`${title}: ${request.method} ${request.path}`}
        code={request.body === undefined ? "No body" : json(request.body)}
      />
      <CodeBlock label={`${title}: answer, status ${status}`} code={json(body)} />
    </>
  );
}

export default function Api() {
  return (
    <DocPage slug="api">
      <p>
        <code>tinysql serve</code> offers this API on your own computer. It exists for Studio, but you can use
        it from a script. The examples below are the files that the server is tested against.
      </p>
      <DataTable
        caption="Routes"
        head={["Route", "Does"]}
        rows={[
          [<code key="r">GET /v1/health</code>, "Tells whether the database accepts reads and writes"],
          [<code key="r">GET /v1/schema</code>, "Lists tables, columns and indexes"],
          [<code key="r">POST /v1/query</code>, "Runs one statement"],
        ]}
      />

      <h2>Call it from a script</h2>
      <CodeBlock
        label="Terminal"
        code={`curl http://127.0.0.1:8787/v1/query \\\n  -H "Authorization: Bearer $TOKEN" \\\n  -H "Content-Type: application/json" \\\n  -d '{"sql": "SELECT * FROM students ORDER BY id"}'`}
      />
      <p>
        Every route needs the token. A request from a web page also needs an allowed origin, which is Studio
        unless you set <code>--studio-origin</code>.
      </p>

      <h2>Values are text</h2>
      <p>
        Numbers arrive as text, because JavaScript would round large ones. The columns say which type each
        value has. NULL is <code>null</code>, and a BOOLEAN is <code>true</code> or <code>false</code>.
      </p>

      <h2>Examples</h2>
      <Example name="rows_students" title="Read rows" />
      <Example name="affected" title="Change rows" />
      <Example name="plan_pk_lookup" title="Show a plan" />
      <Example name="error_syntax_span" title="An error with its position" />

      <h2>When something fails</h2>
      <p>
        <code>commit_outcome</code> tells what happened to your change. <code>retry</code> tells whether
        sending the same request again is safe.
      </p>
      <Example name="error_commit_uncertain" title="An unknown result" />
      <Notice tone="warning" title="A lost connection is an unknown result too">
        <p>
          If the connection breaks after you sent a change, it may have been saved. Read the data before you
          send it again.
        </p>
      </Notice>

      <h2>Limits</h2>
      <DataTable
        caption="API limits"
        head={["What", "Limit", "Answer"]}
        rows={[
          ["Request body", "1 MiB", "413"],
          ["Response", "32 MiB", "422"],
          [
            "Waiting requests",
            "8 behind the running one, for up to 5 seconds",
            "429, and the statement did not run",
          ],
          ["Open connections", "32", "More of them wait"],
        ]}
      />
      <p>
        There is no time limit for a running statement. The limit of 1,000,000 examined rows bounds it
        instead.
      </p>

      <h2>Error codes</h2>
      <DataTable
        caption="Error codes"
        head={["Code", "Meaning"]}
        rows={errorCodes().map(({ code, meaning }) => [
          <code key={code}>{code}</code>,
          meaning.replaceAll("`", ""),
        ])}
      />
      <p>
        The <a href={source("docs/api/openapi.yaml")}>OpenAPI file</a> has the exact schemas. For help with a
        specific problem, see <Link href="/docs/troubleshooting/">Troubleshooting</Link>.
      </p>
    </DocPage>
  );
}
