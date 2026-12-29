# Independent review of ADR-08 (localhost security and limits)

Date: 2026-12-29. Reviewer: a separate model session that did not write the ADR. This is a design review. The M7a code needs its own review (R-058).

Outcome: the owner approved all changes on 2026-12-30, with limits of 5 s for headers, 10 s for the body and 32 connections.

Verdict: **approve with changes**. No blocker: the reviewer found no way for a web page, a DNS-rebinding attacker or another local user to get past the token.

| # | Finding | Fix |
|---|---|---|
| 1 | CORS is defined only for the preflight of `/v1/query`, so Studio could not call `/v1/health` or read any error. | Preflight on all three routes. Exact allowed origin and `Vary: Origin` on every response to an allowed origin. Expose `Retry-After`. |
| 2 | Check order after Host is undefined and connections are unlimited. | Order: Host, Origin, preflight, token, route and method, content type, body, queue. Header timeout, body timeout, connection cap. |
| 3 | A queued write that timed out with `not_committed` could still run later. | Worker start and cancellation compete for one atomic claim. A cancelled job never runs. |
| 4 | A lost response leaves no usable outcome. | Log `commit_outcome`. Document that a transport failure after sending a write means unknown. |
| 5 | `COMMIT_OUTCOME_UNCERTAIN` says `retry: after_restart`, which invites a repeated write. | `retry: never`. |
| 6 | Token and logs both go to stderr, so redirecting logs saves the token to disk. | Token to stdout, logs to stderr. |
| 7 | `/v1/schema` can return 429 and 500 but does not declare them. | Declare both. Serve health from cached state, outside the queue. |
| 8 | The public-site scan rejects the documentation that must describe the API. | Scan scripts for these strings, exempt documentation text, keep the network test. |

Text-only notes, adopted: HTTP/1.1 only; exactly one `Host`; at most one `Origin` and `Authorization`; reject `Origin: null`; `Bearer` in any case; accept `application/json` with or without `charset=utf-8`; enforce the response cap while serializing; never echo unknown field names; log route templates only.

Not specified by ADR-08: worker panic, and a write in progress at shutdown.

All attack sequences are reasoned, not tested: no server existed at review time.
