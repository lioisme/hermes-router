# AGENTS.md — Hermes Router engineering notes

> This file is the short instruction surface for contributors and coding agents.
> Public documentation starts at `docs/README.md`.

## Repository layout

Three repositories, side by side:

- `hermes-router/` — gateway host: application domains, HTTP API, WebUI,
  deployment assets.
- `hermes-core/` — reusable Rust infrastructure: routing, pricing, usage,
  protocol adapters and driver contracts.
- `hermes-driver/` — public provider drivers: vendor integrations behind one
  bundle crate.

Keep `hermes-core/` and `hermes-driver/` as sibling checkouts pinned to
`.github/hermes-core-revision` and `.github/hermes-driver-revision`. The host
`Cargo.toml` uses relative path dependencies, so the build fails without them.

The 5 first-party vendor drivers (`openai`, `anthropic`, `gemini`, `deepseek`,
`custom`) live in `rust/drivers/vendors/`. `rust/drivers/bundle` wires them, and
`rust/assembly/bootstrap` also links the public `hermes-driver-bundle`. Adding
or removing a first-party driver means changing the bundle dependency lines, its
`extern crate` lines, and the root workspace members/dependencies together;
other vendors are added in the `hermes-driver` repository only.

## Build and test

The frontend build is a compile-time dependency: `rust-embed` embeds
`webui/dist` into the binary. Build it first on a fresh clone.

```bash
git clone https://github.com/lioisme/hermes-core.git ../hermes-core
git clone https://github.com/lioisme/hermes-driver.git ../hermes-driver
git -C ../hermes-core checkout --detach "$(tr -d '\r\n' < .github/hermes-core-revision)"
git -C ../hermes-driver checkout --detach "$(tr -d '\r\n' < .github/hermes-driver-revision)"

(cd ../hermes-web && npm ci && npm run build) && node scripts/webui_sync.mjs

cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace -j 2
```

`-j 2` is a memory budget, not a habit: parallel linking can exhaust memory.

Public gates:

```bash
node scripts/validation/license_consistency.mjs .
node scripts/validation/doc_refs.mjs .
node scripts/validation/public_hygiene.mjs . --brand --baseline --forbidden
node scripts/validation/driver_set.mjs .
node scripts/validation/modelvendor_parity.mjs
node scripts/validation/icon_contrast.mjs .
node scripts/validation/secret_input_single_eye.mjs .
node scripts/validation/db_write_discipline.mjs .
node scripts/validation/section_toolbar.mjs .
node scripts/validation/filter_row_budget.mjs .
node scripts/validation/driver_genericity.mjs .
node scripts/validation/skeleton_standard.mjs .
node scripts/validation/http_responsibility_single_source.mjs .
node scripts/validation/spelling.mjs .
node scripts/validation/sqlite_boundary.mjs .
(cd ../hermes-web && node scripts/lobe_assets.mjs --check)
node tools/boundary/check.mjs
node tools/boundary/check_metadata.mjs
```

Frontend checks:

```bash
(cd ../hermes-web && npx vue-tsc -b --force && npm run lint && npx vitest run && npm run build)
```

A red gate is a finding, not an obstacle: identify whether it is a measurement
error, a moved carrier, or a real defect before changing it. Never lower a
threshold, delete a test, or invent a baseline to make a gate green.

## Configuration and runtime

- Default port: `2017`; default bind: `0.0.0.0`; default database:
  `hermes-router.db`. Ports are project facts — do not silently change them.
- Configuration precedence: CLI arguments > environment variables > config file
  > defaults. See `.env.example` and `docs/CONFIGURATION.md`.
- `hermes-router migrate` performs the one-shot schema migration for existing
  databases. Migrations run before serving traffic.
- SQLite runs in WAL mode: concurrent reads, serialized writes. **One process /
  one container per database.** A second writer will hit `database is locked`.
  Do not switch journal mode at runtime.
- The master key (`hermes-router.secret`) and JWT key
  (`hermes-router.jwt-secret`) live next to the database. Back them up; never
  commit them.
- Data directories and `hermes-router.db` are not caches. Do not delete them.

## Secrets and public hygiene

- Secrets belong in `.env` only (gitignored). Never put them in docs, source,
  commits, issue reports, or logs.
- `*.secret` and `*.jwt-secret` master-key files must never be committed.
- Public docs and source must not mention private sibling repositories or
  baseline-source projects. `public_hygiene.mjs` enforces this.
- Public documentation is English; the four README translations (Simplified
  Chinese, Japanese, Korean, Portuguese) mirror the English source.

## Git and commits

- Commit identity is the owner's and nobody else's: `user.name` must be
  `lioisme` and `user.email` `lioisme@users.noreply.github.com` (global Git
  config). Never pass `-c user.name`/`-c user.email` or `--author`, never set
  `GIT_AUTHOR_*`/`GIT_COMMITTER_*`, never write repository-level identity
  config. If `git config user.email` is not the owner's, stop and ask.
- Enable the hooks once per clone: `git config core.hooksPath .githooks`.
  `.githooks/commit-msg` rejects any commit whose author or committer is not
  the owner; the CI `identity` job rejects the same on every push.
- Work on `dev`. `main` is the release branch; it receives merges from `dev`
  only after the `dev` CI run is fully green and only when the owner asks for
  the merge. Nobody commits to or pushes `main` directly.
- `[workspace.package].version` equals the latest released version. It changes
  only in a release commit the owner asked for, with the subject
  `chore(release): vX.Y.Z`. Do not bump the version for any other reason.
  The owner pushes the annotated tag `vX.Y.Z`; no workflow creates tags.
  See `docs/DEVELOPMENT.md`.
- Stage files by name; do not use `git add -A`.
- Do not bypass hooks with `--no-verify`, rewrite pushed history with
  `--force`, or run `git reset --hard`.
- Pushing and tagging are outward-facing actions: push `dev` only when the
  task calls for it; never push `main` or a tag without the owner's explicit
  instruction.

## Documentation map

| Fact | Address |
|---|---|
| Documentation index | `docs/README.md` |
| Architecture and domain ownership | `docs/ARCHITECTURE.md` |
| Host / core boundary | `docs/CORE_BOUNDARY.md` |
| HTTP API and conventions | `docs/API.md` |
| Configuration keys | `docs/CONFIGURATION.md` + `.env.example` |
| Driver contract, first-party set and public bundle | `docs/DRIVERS.md` |
| Routing policies | `docs/ROUTING.md` |
| Wallet, pricing and ledger | `docs/BILLING.md` |
| Gifts, tasks, activities, gift codes | `docs/MARKETING.md` |
| Credential security and lifecycle | `docs/CREDENTIALS.md` |
| Protocol conversion and modalities | `docs/PROTOCOLS.md` |
| Deployment, backup, metrics | `docs/OPERATIONS.md` |
| Data lifecycle and archives | `docs/DATA.md` |
| Build, tests, gates | `docs/DEVELOPMENT.md` |
| Web console | paired `hermes-web` repository (its own docs) |
| Design tokens | paired `hermes-web` repository (its own docs) |
| Vendored UI | paired `hermes-web` repository (its own docs) |
| Terminology | `docs/TERMS.md` |

## Deployment

The single-machine Docker deployment entry point is
`powershell -File scripts/deploy.ps1` (see `deploy/README.md`). It builds the
frontend, cross-compiles the static binary, pushes it to the server, assembles a
`FROM scratch` image, and runs a health gate with automatic rollback. Do not
compile or pull images on the server as part of a release.

## Windows / PowerShell notes

- Keep `.ps1` files containing non-ASCII text as UTF-8 with BOM; losing the BOM
  causes silent mis-encoding on Windows.
- On Linux, run PowerShell scripts with an explicit `pwsh -NoProfile -File …`
  invocation.
