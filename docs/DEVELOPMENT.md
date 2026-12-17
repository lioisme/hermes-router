# Development

## Toolchain

- Rust `1.96.0` (pinned by `rust-toolchain.toml`)
- Node.js `22+` and npm
- ripgrep

Keep `hermes-core/` and `hermes-driver/` as sibling checkouts pinned to
`.github/hermes-core-revision` and `.github/hermes-driver-revision`. The host
workspace resolves both through relative path dependencies.

## Build order

The web console is embedded at compile time with `rust-embed`. `webui/dist` must
exist before any Cargo command:

```bash
cd webui && npm ci && npm run build && cd ..
cargo build --release -p hermes-router-server
```

Skipping the frontend build makes Cargo fail; it is not an optional asset step.

## Checks

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace -j 2

cd webui && npx vue-tsc -b --force && npm run lint && npx vitest run && npm run build && cd ..

node scripts/validation/license_consistency.mjs .
node scripts/validation/doc_refs.mjs .
node scripts/validation/public_hygiene.mjs . --brand --baseline --forbidden
node scripts/validation/driver_set.mjs .
node scripts/validation/modelvendor_parity.mjs
node scripts/validation/icon_contrast.mjs .
node scripts/validation/secret_input_single_eye.mjs .
node scripts/validation/theme_contract.mjs .
node scripts/validation/copy_discipline.mjs .
node scripts/validation/banned_words.mjs .
node scripts/validation/term_drift.mjs .
node scripts/validation/marketing_driver_i18n.mjs
node scripts/i18n_error_codes.mjs .
node scripts/validation/project_version.mjs .
node scripts/validation/ui_discipline.mjs .
node scripts/validation/skeleton_standard.mjs .
node scripts/validation/http_responsibility_single_source.mjs .
node scripts/validation/db_write_discipline.mjs .
node scripts/validation/section_toolbar.mjs .
node scripts/validation/filter_row_budget.mjs .
node scripts/validation/driver_genericity.mjs .
node scripts/validation/seo_contract.mjs .
node scripts/validation/chunk_budget.mjs .
node scripts/lobe_assets.mjs --check
node tools/boundary/check.mjs
node tools/boundary/check_metadata.mjs
```

`-j 2` is a memory budget. Parallel linking on a small machine can exhaust memory
and produce misleading failures.

## Database schema

- The only schema source is `rust/db/schema_baseline.sql`; `SCHEMA_GENERATION`
  in `rust/interface/api/src/db_init.rs` is `34`.
- An empty database is created from the baseline. An existing database is
  upgraded with `hermes-router migrate`, which applies generation upgrades in
  order: 30→31 (promotion tables: gifts, tasks, activities, gift codes, gift
  issues), 31→32 (`user_sessions`, replacing `used_refresh_jti`), 32→33
  (archive run `checksum` / `companion_path` metadata) and 33→34 (activities and
  code batches link many gifts; one issue per claim and gift).
- `schema_migrations` is the migration ledger: one baseline fingerprint row plus
  one checksum row per generation step (and its idempotent repair segment). The
  startup guard verifies the recorded checksums when the ledger exists; a
  database without a ledger is a pre-ledger install, adopted by the next
  `hermes-router migrate`.
- The server refuses to start when `PRAGMA user_version` differs from
  `SCHEMA_GENERATION`. Runtime migrations do not exist.

## Test layers

| Layer | Entry point | Scope |
|---|---|---|
| Rust unit/integration | `cargo test --workspace -j 2` | Domain logic, HTTP handlers, migrations, driver contracts |
| Frontend unit | `npx vitest run` in `webui/` | Stores, components, i18n, API clients |
| Browser e2e | `node scripts/validation/e2e_run.mjs` | Real gateway + mock upstream + Playwright journeys |
| Functional matrix | `node scripts/validation/phase_a.mjs --task all` | Task-based API scenarios across domains |
| Smoke | CI smoke job (`phase_a.mjs` boot path) | Start, migrate, register, key, inference |
| Load/performance | `perf_layered.mjs`, `memory_gate.mjs`, `cpu_gate.mjs`, `bench_usage.ps1` | RSS, CPU, throughput, query latency |

E2E and load tests start real processes. Run them with a free port and a
temporary data directory; do not point them at a production database.

## Boundary guards

Every workspace member has a `build.rs` that includes
`tools/boundary/edge_guard.rs`. The guard reads `tools/boundary/edges.toml` and
rejects unregistered internal edges or forbidden external crates at compile
time. `check.mjs` performs the same comparison without Cargo;
`check_metadata.mjs` verifies the resolved dependency graph.

Adding a workspace member or an internal dependency requires updating
`edges.toml` in the same change.

## Driver changes

- The exact first-party driver set is 5 crates in `rust/drivers/vendors/`; the
  bundle `extern crate` set and Cargo dependencies must match.
- Other public vendors live in the sibling `hermes-driver` repository; that
  repository owns their contract tests and boundary gates.
- Each driver needs `build.rs`, a five-language `i18n.json`, an
  `inventory::submit!` registration and contract tests.
- `driver_set.mjs` fails on drift, missing descriptions, missing guards or
  non-standard driver vocabulary.

## Documentation changes

- Public docs are English; README translations mirror the English source.
- `docs/README.md` is the index. Update it when adding, renaming or removing a
  public document.
- `doc_refs.mjs` checks every `docs/...` path cited from `AGENTS.md`,
  `README.md`, `deploy/README.md` and `docs/README.md`.
- State behavior that current code implements. Do not document roadmap items as
  facts.

## CI and release

CI runs frontend checks, Rust checks, memory, library-kit build, e2e,
functional matrix, smoke, public gates and Docker. It runs on pushes to `dev`
and `main`, and on pull requests.

`dev` is the integration branch; `main` is release-only. A pull request to
`main` is guarded by `version-guard.yml`: the head
`[workspace.package].version` must exceed the base version and `v<head>` must
not already exist. After the `main` CI run succeeds, `tag-on-main.yml` tags that
commit as `v<version>` (skipping when the tag already exists), which triggers the
release workflow.

Release tags `v*` build the eight binary targets (Linux, macOS, Windows and
Android, x86_64/arm64), two Magisk modules and multi-arch images. A `kit-v*` tag
builds a source bundle of the host, core and public driver repositories.

The version has one source: `[workspace.package].version` in the root
`Cargo.toml`. Run `node scripts/release/bump_version.mjs` (patch by default, or
`--to x.y.z`) to update it together with the internal dependency pins,
`Cargo.lock`, README release badges and `CHANGELOG.md`. `--check` verifies the
carriers without writing. A release tag must match the version.
