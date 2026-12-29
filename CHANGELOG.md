# Changelog

You build TINYSQL from source; there are no downloads. Before version 1.0, a new version can change the file format and the API without a way to convert old files.

## 0.3.0

### Added
- SQL engine: `CREATE TABLE`, `CREATE INDEX`, `INSERT`, `SELECT`, `UPDATE`, `DELETE`, `EXPLAIN`, and explicit transactions
- Database files with a checksum on every page, B+ tree indexes, a write-ahead log, and recovery when a file is opened
- `tinysql shell`, `tinysql serve` and `tinysql doctor`
- Local HTTP API with a token that changes at every start
- Studio, a browser workbench that runs on your own computer
- Public website with documentation, built as static files

### Known limits
- Deleted and changed rows leave their old space unused. A database can grow to 1 GiB.
- One process at a time can use a database.
- Tested with killed programs and injected errors, not with real power loss.
- macOS with APFS and Linux with ext4 only.
