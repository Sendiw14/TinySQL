# Security

TINYSQL is a pre-release learning project. There is no supported version yet, and it is not meant for important or confidential data.

## Report a problem

Please do not open a public issue for a security problem. Use [private vulnerability reporting](https://github.com/Sendiw14/TinySQL/security/advisories/new) on GitHub. If that page is not available, open an issue that only asks for a private contact, without details.

Helpful: the commit, the command, the smallest file or request that shows the problem, and what an attacker gains. Never include a token or private data.

## What counts

- A web page, or another computer, that reads or changes a database through `tinysql serve`
- A database or log file that crashes the program, uses memory without limit, or returns wrong rows without an error
- A token or data in logs, addresses or browser storage
- Studio code or local API calls in the public website

Known and accepted: other programs that run under your own user account can read your files. The checksums find accidents, not forgeries. The [threat model](docs/security.md) has the full list.
