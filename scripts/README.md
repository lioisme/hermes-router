# `scripts/` — build, gate and verification entry points

Top-level scripts are cross-cutting entry points. Structured checks and
executors live under `scripts/validation/`. One-off maintenance scripts are
local-only and are not shipped in the public tree.

## Build and release

| Script | Purpose |
|---|---|
| `build.ps1` | Full backend rebuild (the frontend dist is built separately) |
| `deploy.ps1` | Single-machine Docker update (`-Init`, `-TestLeg`, `-Both`, `-Migrate`; see `../deploy/README.md`) |
| `make_icons.mjs` | Rasterize the site icon |
| `webui_favicon.mjs` | favicon/site-icon pipeline and `--check` ledger |
| `webui_sprite.mjs` | Brand sprite pipeline and `--check` (the colour track needs the local React package under `.local/lobe-react`) |
| `webui_prerender.mjs` | Pre-render public pages |
| `lobe_assets.mjs` | Verify the Lobe icon pool against `lock.json` (`--check`) |

Binary releases and GitHub Releases are produced by
`.github/workflows/release.yml`, not by a local release script.

## Public gates (CI runs the same commands)

| Script | Purpose |
|---|---|
| `validation/license_consistency.mjs` | AGPL-3.0-only across Cargo, package.json, project.ts, five READMEs and LICENSE |
| `validation/doc_refs.mjs` | No dead `docs/...` links in the injection surface |
| `validation/public_hygiene.mjs` | No private paths, secrets, legacy brand, baseline-source names or removed repositories in the public tree |
| `validation/driver_set.mjs` | Exact 5-driver first-party set, bundle wiring, five-language descriptions, inventory registration |
| `validation/modelvendor_parity.mjs` | TypeScript and Rust consume the same model-vendor corpus |
| `validation/icon_contrast.mjs` | Icon/body contrast in light and dark themes |
| `validation/secret_input_single_eye.mjs` | One secret-input implementation and one reveal affordance |
| `validation/copy_discipline.mjs` | User copy stays on the user's object; no infrastructure narration |
| `validation/theme_contract.mjs` | Token pairs, overlay tokens, no raw colours in business surfaces |
| `validation/ui_discipline.mjs` | No native controls, bare 46rem, duplicate CardTitle sizing or hand-built busy buttons |
| `validation/seo_contract.mjs` | SEO route registry, document head injection, Vary/Content-Language, robots/sitemap |
| `i18n_error_codes.mjs` | Every emitted stable error code has a user-facing translation |
| `validation/marketing_driver_i18n.mjs` | Marketing driver labels exist in all five locales |
| `validation/chunk_budget.mjs` | Entry chunk budget |
| `validation/banned_words.mjs` | Retired vocabulary does not return |
| `validation/term_drift.mjs` | Terminology stays aligned with the UI dictionaries |
| `validation/project_version.mjs` | Version source is consistent |
| `tools/boundary/check.mjs` | Dependency edges match `tools/boundary/edges.toml` |
| `tools/boundary/check_metadata.mjs` | Resolved Cargo graph matches the edge ledger |

Common commands:

```bash
node scripts/validation/license_consistency.mjs .
node scripts/validation/doc_refs.mjs .
node scripts/validation/public_hygiene.mjs . --brand --baseline --forbidden
node scripts/validation/driver_set.mjs .
node tools/boundary/check.mjs
node scripts/lobe_assets.mjs --check
```

## Smoke and live tests

| Script | Purpose |
|---|---|
| `probe_upstream.ps1` | Read-only upstream protocol probe; reads `.env`, never prints secrets |

These need a running gateway and/or external credentials. They are not part of
the default CI path.

## Performance and capacity

| Script | Purpose |
|---|---|
| `bench_usage.ps1` | Million-row usage fixture → query P95 thresholds |
| `validation/perf_layered.mjs` | Layered measurement: idle RSS/CPU, fixed-concurrency RPS, nginx comparison |
| `validation/memory_gate.mjs` | Idle RSS gate |
| `validation/cpu_gate.mjs` | CPU budget gate |

Performance readings are only meaningful on the target single-machine shape. A
loaded shared host produces environment noise; record it, do not change the
threshold.

## Test entry points

| Script | Purpose |
|---|---|
| `validation/phase_a.mjs` / `phase_a.ps1` | Functional matrix executor (T0–T7, THZ, load lane separate) |
| `validation/invariants.mjs` | Invariant verifier entry point |
| `validation/e2e_run.mjs` | Playwright e2e: start gateway and mock upstream, seed, run, tear down |
| `validation/e2e_boot.mjs` | Long-lived e2e bootstrap used by the Playwright global setup |
| `validation/mock_upstream.mjs` | Programmable mock upstream |
| `validation/mock_sim_axes.mjs` | Upstream behavior simulation (weak network, failover, weights, replay) |
| `validation/journey_coverage.mjs` | Journey coverage gate |

## Subdirectories

| Directory | Contents |
|---|---|
| `validation/` | Structured gates, parity checks and test executors |
| `validation/lib/` | Shared fixtures: loading, seeding, isolation, load, SMTP, error codes |
| `validation/tasks/` | Functional cases; `phase_a.mjs` imports them dynamically |
| `validation/gen/` | Seed generators for gate fixtures |
| `private/` | Local-only QA/audit scripts; not part of the public tree |

## Adding a script

- A new top-level script must fit one of: build/release, public gates, smoke/live,
  performance, or test entry points.
- One-off forensics and private operational scripts go under `scripts/private/`
  and are not committed.
- When adding or renaming a script, update this file and every caller (CI,
  `deploy.ps1`, docs).
