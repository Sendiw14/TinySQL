import { Notice } from "@tinysql/ui";
import { container } from "@/components/chrome";
import { pageMetadata } from "@/lib/metadata";
import { REPO, source } from "@/lib/site";

export const metadata = pageMetadata("/changelog/", "Changelog", "Releases of TINYSQL. There is none yet.");

export default function Changelog() {
  return (
    <div className={`${container} py-14`}>
      <h1 className="text-4xl font-semibold tracking-tight sm:text-5xl">Changelog</h1>
      <div className="prose mt-8 max-w-3xl">
        <Notice tone="info" title="There is no release yet">
          <p>
            The source calls itself 0.3.0-alpha.1. There are no tagged versions and no downloads. You build
            TINYSQL from source.
          </p>
        </Notice>
        <h2>What the current source contains</h2>
        <ul>
          <li>The SQL engine: tables, one extra index per table, transactions, EXPLAIN</li>
          <li>Database files with checksums, a write-ahead log and recovery</li>
          <li>The tinysql command with a shell, a file check and a local server</li>
          <li>Studio, the local browser workbench</li>
        </ul>
        <h2>Files and versions</h2>
        <p>
          Database files say which format they use. The format is version 1. Until the first release it can
          still change, and there will be no tool to convert older files. After the release, a program that
          does not know a format refuses the file and never guesses.
        </p>
        <p>
          <a href={source("CHANGELOG.md")}>Detailed list of changes</a> and{" "}
          <a href={`${REPO}/commits/main`}>all commits</a> on GitHub.
        </p>
      </div>
    </div>
  );
}
