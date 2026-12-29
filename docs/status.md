# Status

Date: 2026-12-30. Version: `0.3.0`. It has no tag and no downloads yet.

M1 to M7 of the [specification](implementation/master-prompt.md) are built: engine, storage, indexes, recovery, command, local server, Studio and website. The [requirements table](requirements-matrix.csv) names the test for each requirement. 52 of 56 required ones pass; `python3 scripts/release-gate.py` lists the rest and fails until all pass.

## Checked on 2026-12-30
Apple M4, macOS 27.3, APFS, Rust 1.100.0, Node.js 26.13.1, Chromium from Playwright 1.66.1. [testing.md](testing.md) has the commands.

| Check | Result |
|---|---|
| Format, clippy, all Rust tests | pass |
| 47,000 damaged database files, 38 code mutations, 30 hostile request shapes | done by the reviewers, see [reviews](reviews/) |
| Golden files, 35 API examples against OpenAPI, 18 routes, color contrast | pass |
| Lint, types and build of both apps | pass |
| Studio in a browser against the real server | 20 of 20 tests pass |
| Website in a browser | 20 of 20 tests pass |
| Scan of the built website for local API code | pass, and the scan finds planted code |
| Advisories and licenses, Rust and npm | none found, all accepted |
| README commands in a fresh clone | pass |

## Open before a tag
1. The owner approves the rules listed as waiting in the [decision index](decisions/README.md).
2. CI passes on Linux and macOS for this version. The Rust tests passed on Linux on 2026-12-30 (commit `db61eae`). The website test failed there and one timing test failed on macOS; both are fixed after that commit.
3. A person uses Studio and the website with a screen reader (R-051).
4. Someone other than the author reads the README and the documentation (R-059).
5. The owner decides about the tag and release files (R-060). The version is decided: `0.3.0`, without a pre-release label.
6. The owner sets the address of the website at build time (`SITE_URL`) and publishes it, if wanted.

## Not tested
Real power loss, a really full or failing disk, network file systems, Windows (not supported), browsers other than Chromium, and the limit of 1,000,000 examined rows. Two small findings of the server review are open; they are N5 and N6 in the [record](reviews/ADR-08-code-review.md).
