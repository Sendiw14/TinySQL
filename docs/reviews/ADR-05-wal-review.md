# Independent review of ADR-05 (WAL, checkpoint, recovery)

Date: 2026-12-30. Reviewer: a separate model session that did not write the ADR and saw only the documents, matrix and fixtures. This is a design review. The M5 code needs its own review (R-058).

Outcome: the owner approved changes 1 to 11 on 2026-12-30. Change 12 was declined; the leftover is deleted by hand (ADR-06).

Verdict: **approve with changes**. The commit, checkpoint and retire order is sound and the file format does not change, but the text as first approved had three data-safety gaps.

| # | Severity | Finding | Fix |
|---|---|---|---|
| 1 | blocker | One WAL sync covers images and COMMIT. If that sync fails and only the COMMIT block survives, reopen reports mid-log corruption on a healthy database. | Sync after the images, before writing COMMIT. If this sync fails: not committed, quarantined. |
| 2 | blocker | Replay may overwrite the database from WAL bytes that exist only in the OS cache after a failed sync. A second crash can then lose both states. | Before replay, write the validated WAL bytes back in place and sync. On error, refuse to open and leave the database untouched. |
| 3 | blocker | An older WAL of the same database (restored by a backup or sync tool) is replayed and undoes newer commits. | If the WAL has a complete transaction and its highest txid is below the superblock's: `CORRUPT_WAL`. |
| 4 | should fix | After a failed header sync the engine stays usable but never rewrites the header; a damaged 64-byte header blocks opening. | Quarantine on header or directory sync error. A WAL of exactly 64 bytes with a bad checksum holds no frames and is retired. |
| 5 | should fix | "Truncate to its last valid length" can be read as keeping a stale BEGIN. | `set_len(0)`, sync, then write a new header. |
| 6 | should fix | A torn superblock skips the UUID check, so a foreign WAL could overwrite the database. | Compare the raw UUID bytes even when the superblock checksum fails. |
| 7 | should fix | ADR-05 names statuses that differ from the registry. | The registry wins: `CORRUPT_WAL`, `NOT_FOUND`, `QUARANTINED`. |
| 8 | should fix | No defined result for replay write errors, failed retire during recovery, or directory sync failure. | Refuse to open and keep both files. The file length check also runs after recovery. |
| 9 | should fix | WAL content is not checked beyond frame checksums. | Require one page 0 image, last, with matching txid and UUID; valid inner checksums and page IDs. Otherwise `CORRUPT_WAL`. |
| 10 | should fix | No WAL fixture has a database it can replay onto, and one transaction has zero images. | Add a matching database fixture and correct that transaction. |
| 11 | should fix | State after a failed COMMIT in an explicit transaction is unclear. | ADR-02 applies: aborted until `ROLLBACK`. |
| 12 | should fix | A crash between `hard_link` and removing the temporary name leaves a valid database that will not open. | Remove the sibling automatically if it matches the exact pattern and is the same inode. |

The reviewer judged the disk-full split in ADR-05 safe, given fixes 1 and 5.

## Evidence
A simulation of three commits with up to two injected faults at any file operation (small pages, different checksum, so it tests protocol logic and not bytes).

| Variant | Runs | Violations |
|---|---|---|
| As written, cache survives a failed sync | 36,660 | 0 |
| As written, unsynced blocks may be lost after a failed sync | 109,980 | 1,260 |
| With fixes 1 to 6 | 146,640 | 0 |

Fixes 7 to 12 rest on reasoning only. Real APFS and ext4 behavior after a failed sync, and power loss, are UNVERIFIED.
