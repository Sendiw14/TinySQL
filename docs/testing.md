# How to run every check

Run from the repository root. CI runs the same commands ([ci.yml](../.github/workflows/ci.yml)) on macOS and Linux, except where the table says otherwise.

## Engine, command and server

| Command | What it proves |
|---|---|
| `cargo fmt --all -- --check` | Formatting |
| `cargo clippy --workspace --all-targets -- -D warnings` | No lint warnings |
| `cargo test --workspace` | Everything below |
| `cargo test -p tinysql-engine --test sql_golden --test semantics` | Lexer, parser and SQL rules match the golden cases |
| `cargo test -p tinysql-engine --test format_golden` | Pages and tree nodes match the golden bytes, and each changed byte is found |
| `cargo test -p tinysql-engine --test model` | Random operations match a simple model; limits |
| `cargo test -p tinysql-engine --test recovery` | Each disk operation fails or crashes, then the file is opened again |
| `cargo test -p tinysql-engine --test files` | Real files: locks, links, permissions, reopening |
| `cargo test -p tinysql-server` | API examples, hostile requests, limits, slow clients, cancelled requests |
| `cargo test -p tinysql-cli` | The shell journey, two processes, killed processes |
| `cargo deny check` | Advisories, licenses and sources of Rust packages |

## Studio and website

First `pnpm install --frozen-lockfile`, `pnpm --filter @tinysql/site exec playwright install chromium` and `cargo build --workspace --examples --bins`.

| Command | What it proves |
|---|---|
| `pnpm lint` | Biome: format and lint |
| `pnpm typecheck` | Types |
| `pnpm build` | Both apps build |
| `pnpm test:studio` | Studio in a browser against the real server: journeys, failures, double clicks, keyboard, axe, five widths |
| `pnpm test:site` | Every page: links, metadata, no outside requests, axe, five widths, reduced motion |
| `scripts/check-static-artifact.sh` | The built website holds no Studio page and no local API code. `--self-test` proves that the scan finds them. |
| `scripts/site-content.sh --check` | The outputs shown on the website are what the program prints |
| `pnpm audit` | Advisories of npm packages. Not in CI, because a new advisory would break unrelated changes. |

If a port is in use, set `STUDIO_PORT` or `SITE_PORT` for the tests. `SCREENSHOTS=1 pnpm test:studio screenshots` takes the pictures for the website again.

## Contracts

| Command | What it proves |
|---|---|
| `python3 scripts/fixtures/run.py check` | Golden files equal what the generators write, and every error code is registered |
| `python3 scripts/check-api-fixtures.py` | API examples fit `api/openapi.yaml` (needs PyYAML and jsonschema) |
| `scripts/gen-route-matrix.sh --check` | 11 website routes and 7 Studio routes exist |
| `node scripts/contrast.mjs` | Color pairs reach the WCAG ratios |
| `python3 scripts/release-gate.py --report` | Counts requirements by status. Without `--report` it fails until every required one passes. |

`cargo run --release -p tinysql-engine --example bench` measures times ([benchmarks](benchmarks.md)).

Golden files come from independent Python programs in `scripts/fixtures`. Never change one to make a failing test pass; change the decision record first (ADR-12).

## Not tested

Real power loss, real failing disks, network file systems, screen readers with a person, browsers other than Chromium, and timing in the field.
