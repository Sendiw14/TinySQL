import { container } from "@/components/chrome";
import { pageMetadata } from "@/lib/metadata";
import { REPO, source } from "@/lib/site";

export const metadata = pageMetadata("/changelog/", "Changelog", "What each version of TINYSQL contains.");

export default function Changelog() {
  return (
    <div className={`${container} py-14`}>
      <h1 className="text-4xl font-semibold tracking-tight sm:text-5xl">Changelog</h1>
      <div className="prose mt-8 max-w-3xl">
        <h2>0.3.0</h2>
        <p>You build TINYSQL from source. There are no downloads.</p>
        <ul>
          <li>The SQL engine: tables, one extra index per table, transactions, EXPLAIN</li>
          <li>Database files with checksums, a write-ahead log and recovery</li>
          <li>The tinysql command with a shell, a file check and a local server</li>
          <li>Studio, the local browser workbench</li>
        </ul>
        <h2>Files and versions</h2>
        <p>
          Database files say which format they use. The format is version 1. A program that does not know a
          format refuses the file and never guesses. Before version 1.0, a new version can change the format,
          and there is no tool to convert older files.
        </p>
        <p>
          <a href={source("CHANGELOG.md")}>Detailed list of changes</a> and{" "}
          <a href={`${REPO}/commits/main`}>all commits</a> on GitHub.
        </p>
      </div>
    </div>
  );
}
