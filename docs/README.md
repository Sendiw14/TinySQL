# Documentation index

User documentation is the text of the website, in `apps/site/app`. Exact rules are in the decision records. Nothing is written twice: this table says where each subject lives.

| Subject | For users | Exact rules |
|---|---|---|
| Architecture | [architecture](../apps/site/app/architecture/page.tsx) | [ADR-01](decisions/ADR-01-scope-and-users.md), [ADR-09](decisions/ADR-09-public-local-separation.md) |
| First steps and backups | [getting started](../apps/site/app/docs/getting-started/page.tsx) | [ADR-06](decisions/ADR-06-locking-file-identity-platforms.md) |
| SQL dialect | [SQL dialect](../apps/site/app/docs/sql-dialect/page.tsx) | [ADR-02](decisions/ADR-02-sql-tokens-and-semantics.md), [golden cases](../crates/tinysql-engine/tests/fixtures/sql/) |
| File format | [file format](../apps/site/app/docs/file-format/page.tsx) | [ADR-03](decisions/ADR-03-page-catalog-row-formats.md), [ADR-04](decisions/ADR-04-btree-keys-locators-plans.md), [golden files](../crates/tinysql-engine/tests/fixtures/format/) |
| Transactions and recovery | [transactions](../apps/site/app/docs/transactions/page.tsx) | [ADR-05](decisions/ADR-05-transactions-wal-recovery.md), [failure table](wal-failpoint-matrix.csv) |
| HTTP API | [API](../apps/site/app/docs/api/page.tsx) | [ADR-07](decisions/ADR-07-json-openapi.md), [ADR-08](decisions/ADR-08-localhost-security-limits.md), [OpenAPI](api/openapi.yaml), [examples](api/fixtures/) |
| Studio | [local Studio](../apps/site/app/docs/local-studio/page.tsx) | [ADR-09](decisions/ADR-09-public-local-separation.md) |
| Problems and errors | [troubleshooting](../apps/site/app/docs/troubleshooting/page.tsx) | [error codes](error-codes.md) |
| Platforms and versions | [getting started](../apps/site/app/docs/getting-started/page.tsx) | [ADR-06](decisions/ADR-06-locking-file-identity-platforms.md), [ADR-10](decisions/ADR-10-toolchain-and-dependencies.md) |
| Design and motion | | [design system](design/design-system.md), [motion](design/motion.md), [wireframes](design/wireframes.md) |
| Security | [SECURITY.md](../SECURITY.md) | [threat model](security.md) |
| Evidence | | [status](status.md), [how to run every check](testing.md), [requirements](requirements-matrix.csv), [routes](route-matrix.csv), [benchmarks](benchmarks.md), [reviews](reviews/) |

[M0 status](m0-status.md) is the record of the design phase and is not updated.
