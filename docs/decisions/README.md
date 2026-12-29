# Architecture decision records

The repository owner approved all 12 ADRs on 2026-12-29, including the seven flagged decisions as drafted.
ADR-05 and ADR-08 were then independently reviewed (`docs/reviews/`); the owner approved the resulting changes on 2026-12-30, except automatic removal of a leftover temporary name (ADR-06 keeps manual deletion). A later change to bytes or behavior needs a new owner approval.

On 2026-12-30 the owner decided that the project does not use a pre-release label. The version is `0.3.0`. This replaces the pre-release status that section 7A of the specification asks for. No tag or release exists.

**Waiting for the owner.** The code reviews of 2026-12-30 led to these rules, which are built and tested but not yet approved:
- ADR-05: the first commit of a session empties and syncs the WAL (one more sync per session); the database length is checked before a replay.
- ADR-06: a WAL with a second hard link is refused; the WAL is never easier to read than the database.
- ADR-08: a client that does not read is dropped after 10 s; stopping waits at most 15 s; refused requests and preflights close their connection; the HTTP library's own error answers lack the fixed headers.

| ADR | Title | Status | Blocks |
|---|---|---|---|
| [ADR-01](ADR-01-scope-and-users.md) | Scope and users | APPROVED | all |
| [ADR-02](ADR-02-sql-tokens-and-semantics.md) | SQL tokens and semantics | APPROVED | M1, M2 |
| [ADR-03](ADR-03-page-catalog-row-formats.md) | Page, catalog and row byte formats | APPROVED | M3 |
| [ADR-04](ADR-04-btree-keys-locators-plans.md) | B+ key encoding, locators, plan rules | APPROVED | M4 |
| [ADR-05](ADR-05-transactions-wal-recovery.md) | Transactions, WAL, checkpoint, recovery | APPROVED | M5 |
| [ADR-06](ADR-06-locking-file-identity-platforms.md) | OS locking, file identity, backup, platforms | APPROVED | M3, M5 |
| [ADR-07](ADR-07-json-openapi.md) | Versioned lossless JSON / OpenAPI | APPROVED | M7a, M7b |
| [ADR-08](ADR-08-localhost-security-limits.md) | Localhost Host/Origin/token, resource ceilings | APPROVED | M7a |
| [ADR-09](ADR-09-public-local-separation.md) | Public vs local runtime, build, cache separation | APPROVED | M7b, M7c |
| [ADR-10](ADR-10-toolchain-and-dependencies.md) | Toolchain and dependency pins | APPROVED | all builds |
| [ADR-11](ADR-11-brand-tokens-motion.md) | White-first brand, tokens, assets, motion | APPROVED | M7b, M7c |
| [ADR-12](ADR-12-evidence-ci-release-gates.md) | Test evidence, CI, release gates, change control | APPROVED | all gates |

Each ADR has: context, decision, alternatives, failure modes, acceptance test, rollback/migration, review.
"Acceptance test" names what must be tested. The tests that exist are in the [requirements table](../requirements-matrix.csv).
