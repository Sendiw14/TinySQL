# Independent review of the HTTP server code (M7a)

Date: 2026-12-30. Reviewer: a separate model session that did not write the code. Reviewed commit: `dc289a3`.
Method: about 30 hostile request shapes over raw sockets, races at the queue timeout and at disconnect, a dying engine thread, and 24 deliberate code mutations.

Verdict: **sign off after fixes 1, 2 and 3**. All three are fixed, each with a test. The reviewer then checked the fixes; see the second round.

What held: no way for a web page to pass the Host, Origin or token checks. In 540 requests at the 5 s limit and 1,200 queued writes with disconnects, no write ran after the client was told that it did not, and stored rows always matched the logged commits.

| # | Severity | Finding | Result |
|---|---|---|---|
| 1 | high | A client that never reads blocked other clients and Ctrl-C forever. No token needed. | Fixed: 10 s write timeout, 15 s limit at shutdown. Test `clients_that_do_not_read_are_dropped`. |
| 2 | medium | A closed log pipe crashed the server, also after a commit and before its answer. | Fixed: log errors are ignored. Test `serve_survives_a_closed_log`. |
| 3 | medium | Seven mutations of security and outcome rules passed the tests. | Tests added: token prefix, worker panic, I/O error before COMMIT, minimum queue wait, full CSP value, preflight of an unknown path. |
| 4 | low to medium | `.mode json` printed C1 control characters raw. | Fixed. Test `text_cannot_control_the_terminal`. |
| 5 | low | `EXPLAIN` printed control characters raw; bidirectional overrides passed everywhere. | Fixed, same test. |
| 6 | low | A statement cancelled by a disconnect left no log line. | Fixed: `status=499 code=CANCELLED commit_outcome=not_committed`. |
| 7 | low | The fallback 500, and the 400 and 431 of the HTTP library, lacked the fixed headers. | Fixed for the 500. The library's own answers are an exception in ADR-08: they have no body. |
| 8 | low, not tested | Another local user could listen on `[::1]:8787` and receive a token sent to `localhost`. | Studio, written after this review, always connects to `127.0.0.1`. |
| 9 | note | Statements refused before they run report `not_applicable` for type errors and `not_committed` for constraint errors. | Kept: both mean that nothing was saved, and the API fixtures fix these values. |
| 10 | note | `openapi.yaml` did not declare 400 for health and schema. | Declared. 405 is not listed, because it answers methods that the file does not describe. |

One mutation was equivalent: without waiting for connections at shutdown, waiting for the engine thread gave the same result.

Not checked: real browsers and terminals, Linux, IPv6, timing of the token comparison, fuzzing.

## Second round, 2026-12-30
The same reviewer checked commit `368c36b`: findings 1 to 7 are fixed, and 9 is accepted. Result: **sign off after N1**.

| # | Severity | Finding | Result |
|---|---|---|---|
| N1 | medium | 32 connections without a token that each send a request every 3 s kept the owner out. | Fixed: 401, 403 and preflight answers close the connection. Test `refused_clients_lose_their_connection`. |
| N2 | low | The comment on the 15 s stop limit was wrong. The behavior was right. | Corrected. |
| N3 | low | This record had gaps. | Completed. |
| N4 | low | More direction marks reach the terminal. | Fixed: U+061C, U+200E and U+200F are escaped too. |
| N5 | low | A line break inside a text in `EXPLAIN` starts a new line in the shell and can look like a plan step. | Open. The text comes from the user's own statement. |
| N6 | low | If the engine panics after its client left, no log line reports the uncertain result. The panic message appears, and the server refuses all later statements. | Open. |

Also known: an HTTP/1.0 preflight gets 204, and a client that closes its sending side early gets no answer.

Not checked in either round: the limits on examined rows, sorting and changed pages over HTTP, the exact byte of the 32 MiB limit, and storage beyond the commit path. The limits of 10 s for writing, 15 s for stopping, and closing refused connections were added after the owner approved ADR-08.
