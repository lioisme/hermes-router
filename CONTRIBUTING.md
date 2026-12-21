# Contributing to Hermes Router

Thank you for considering contributing! This document explains how to build,
test, and submit changes.

## Development setup

Prerequisites:

- **Rust** 1.96+ (a `rust-toolchain.toml` pins the exact toolchain)
- **Node.js** 22+ and npm
- **ripgrep** (used by several checks)

> **Important build order**: the web console is embedded into the backend at
> compile time via `rust-embed`. `cargo build` **hard-fails** until
> `webui/dist` exists. Always build the frontend first on a fresh clone:

```bash
(cd ../hermes-web && npm ci && npm run build) && node scripts/webui_sync.mjs
```

### Sibling repository

The workspace path-depends on two sibling checkouts. Keep `hermes-core/` and
`hermes-driver/` next to `hermes-router/` and pin the exact revisions before
building:

```bash
git clone https://github.com/lioisme/hermes-core.git ../hermes-core
git clone https://github.com/lioisme/hermes-driver.git ../hermes-driver
git -C ../hermes-core checkout --detach "$(tr -d '\r\n' < .github/hermes-core-revision)"
git -C ../hermes-driver checkout --detach "$(tr -d '\r\n' < .github/hermes-driver-revision)"
```

`hermes-core` provides the protocol/driver contracts, routing and pricing
primitives, and the protocol adapters. The 5 first-party vendor drivers
(`openai`, `anthropic`, `gemini`, `deepseek`, `custom`) live in this repository
under `rust/drivers/vendors/`; other public vendors live in `hermes-driver`.

## Quality gates

All of the following must pass before a PR can be merged (CI enforces them):

```bash
(cd ../hermes-web && npx vue-tsc -b --force && npm run lint && npx vitest run && npm run build)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace -j 2
node scripts/validation/license_consistency.mjs .
node scripts/validation/doc_refs.mjs .
node scripts/validation/public_hygiene.mjs . --brand --baseline --forbidden
node scripts/validation/driver_set.mjs .
node scripts/validation/modelvendor_parity.mjs
node scripts/validation/icon_contrast.mjs .
node scripts/validation/secret_input_single_eye.mjs .
node tools/boundary/check.mjs
```

- `-j 2` is a memory budget, not a habit: parallel linking can exhaust memory.
- Do not weaken a gate to make it pass. If a check fails, find the root cause.

## Pull request process

1. Fork the repository and create a feature branch from `dev`.
2. Keep PRs focused; one logical change per PR, targeted at `dev`.
3. Ensure all quality gates pass locally before pushing.
4. Write clear commit messages (imperative mood, e.g. `fix: guard empty route
   list in invoker`).
5. Fill out the pull request template and link related issues.
6. `dev` is merged to `main` only after its CI run is green, and only when the
   repository owner asks for the merge.

## Commit identity and versions

- Every commit must be authored and committed by the owner (`lioisme`). Do not
  pass `-c user.name`, `--author` or `GIT_AUTHOR_*`/`GIT_COMMITTER_*`
  overrides; a `commit-msg` hook and a CI job reject other identities. Enable
  the hook once per clone with `git config core.hooksPath .githooks`.
- `[workspace.package].version` is the latest released version. It changes
  only in a release commit the owner asked for (`chore(release): vX.Y.Z`);
  the owner then pushes the `vX.Y.Z` tag. Never bump the version to make a
  check pass.

## Reporting bugs

Open a [bug report](https://github.com/lioisme/hermes-router/issues/new?template=bug_report.yml)
with reproduction steps, expected vs actual behavior, and your environment
(OS, deployment mode, relevant logs — **redact secrets and API keys**).

## Security vulnerabilities

Please do **not** open public issues for security vulnerabilities. Use
[GitHub private vulnerability reporting](https://github.com/lioisme/hermes-router/security/advisories/new)
— see [SECURITY.md](SECURITY.md).

## License

By contributing, you agree that your contributions will be licensed under the
[GNU Affero General Public License v3.0 only](LICENSE) (AGPL-3.0-only).
