# Independent review of the storage and recovery code (M5)

Date: 2026-12-30. Reviewer: a separate model session that did not write the code. Reviewed commit: `db72aad`.
Method: 38 deliberate code mutations, a stronger model of a failing disk, and 47,093 damaged database files with valid checksums.

Verdict: **approve with changes**. The reviewer found no path that loses or invents a commit. All findings below are fixed. The reviewer then checked the fixes; see the second round.

What held: the order of syncs, uncertain versus not committed, degraded mode, in-memory state after errors, and locking. No damaged file caused a panic.

| # | Finding | Result |
|---|---|---|
| 1 | The crash tests missed critical steps: 22 of 38 mutations passed, among them "no WAL rewrite before replay". | The disk model now loses lengths and directory entries, tears inside sectors, lets the power fail after a restart, and lets a failed write take effect. |
| 2 | A 16 KiB file with a catalog loop used 965 MiB of memory at open. | Fixed: the table limit is checked while reading. Test `a_catalog_loop_is_refused_early`. |
| 3 | After a kill between emptying the WAL and its sync, and a power failure in the next commit, a healthy database did not open. No data was lost. | Fixed: the first commit of a session always empties and syncs the WAL. ADR-05 step 1 is updated. This costs one more sync per session. |
| 4 | No test required the quarantine after a failed sync. | The crash tests now require it. |
| 5 | Four recovery rules had no failing test: WAL content, 64 MiB limit, keeping the WAL until the catalog is valid, unknown version. | Tests added. |
| 6 | A database with mode 600 got a WAL with mode 644. | Fixed: the WAL gets the mode of the database. |
| 7 | A hard-linked WAL was accepted, and the other file emptied. | Fixed: refused. ADR-06 is updated. |
| 8 | A crafted WAL could overwrite the database before it was refused. | Fixed for a wrong page count: checked before the replay. Other damage inside pages still shows only after the replay, and the WAL is kept then. |
| 9 | A wrong WAL page size gave `FORMAT_VERSION`; reserved bytes were not checked. | Fixed: both are `CORRUPT_WAL`. |
| 10 | No test used two processes or a killed process. | Already added after the reviewed commit: `lock_between_processes` and `acknowledged_commits_survive_kill` in `crates/tinysql-cli/tests/cli.rs`. |

## Evidence
After the fixes, 18 mutations were run against `--test recovery --test files`, each with one safety rule removed. All 18 were caught. The unchanged code passed. The list of these 18 was not kept, so this count cannot be repeated exactly. The crash model draws random outcomes: a pass is evidence, not proof.

Mutations that still pass, by reasoning or because no test can see them: page 0 written first in a checkpoint (equivalent, because the WAL is kept until the sync), a constant salt (equivalent while emptying the WAL works), no device and inode comparison, no filesystem check, no sync while creating a database, and no sync after emptying the WAL at open (equivalent, because the first commit empties and syncs it again).

Not checked: Linux and ext4, real power loss, a real full disk, real sync failures, and the page cache beyond 4,096 pages.

## Second round, 2026-12-30
The same reviewer checked commit `64e559a` and repeated six mutations. Result: **sign off**. Findings 1 to 9 are fixed, and there is no new problem with the safety of data.

| # | Finding | Result |
|---|---|---|
| N1 | No test failed without the sync after emptying the WAL, which finding 3 needs. | Test `two_crashes_around_emptying_the_wal` added. It fails without that sync. |
| N2 | Four rules were added to approved decisions without the owner: the first commit empties the WAL, the length check before replay, the refused hard-linked WAL, and the mode of the WAL. | Listed in `docs/decisions/README.md` as waiting for the owner. |
| N3 | This record claimed too much in three places. | Corrected. |
| N4 | A WAL that already exists kept its mode when the database became private later. | Fixed: open removes the bits that the database lacks. |
| N5 | A comment in `pager.rs` was slightly wrong. | Corrected. |

The reviewer has not seen the changes for N1 and N4.
