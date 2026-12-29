# Contributing

TINYSQL is a small database built to be read. Fixes, tests and clearer explanations are welcome. New SQL features are not planned for v0.3; the [specification](docs/implementation/master-prompt.md) lists what is in scope.

## Set up

You need Rust (rustup picks the version in `rust-toolchain.toml`), Python 3, Node.js 26 and pnpm 9.

```bash
cargo test --workspace
```

```bash
pnpm install && pnpm build && pnpm test:site
```

[docs/testing.md](docs/testing.md) lists every check with its command.

## Before you open a pull request

- Keep SQL behavior in `crates/tinysql-engine`. The command and the server only pass statements on.
- Read the decision record for the part you change, in [docs/decisions](docs/decisions/README.md). A change to file bytes, commit order, API shapes or limits needs a new or changed record first.
- Never change a golden file to make a failing test pass. They come from the independent programs in `scripts/fixtures`.
- Add a test that fails without your change.
- A new error code goes into [docs/error-codes.md](docs/error-codes.md).
- A new dependency needs a reason in the pull request, and an exact version.
- Say what you did not test.

## Report a problem

Use the issue forms. For a security problem, follow [SECURITY.md](SECURITY.md) instead.
