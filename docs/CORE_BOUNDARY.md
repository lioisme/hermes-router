# Host / core boundary

Hermes Router is split into three public repositories:

- `hermes-router` — the host: HTTP surfaces, business domains, persistence,
  drivers, bootstrap and deployment.
- `hermes-core` — reusable Rust infrastructure: routing, pricing, usage,
  protocol adapters and driver contracts.
- `hermes-driver` — public provider drivers linked through one bundle.

`hermes-core` does not depend on the host. The host consumes 14 core crates
through relative path dependencies pinned by
`.github/hermes-core-revision`.

## Core crates

| Crate | Responsibility |
|---|---|
| `primitives` | Time, money, crypto, network, rate limiting and message-template primitives; `RateGovernor` |
| `ai-lexicon` | AI vocabulary: client user agents, model identity, vendor lexicon, OpenAI error envelope |
| `data` | Pagination, filtering, count+page query primitives and `TimeStamp`; the only core crate allowed to carry `sqlx` |
| `pricing` | Pure integer pricing arithmetic (micro-USD per million tokens, per-request, half-up saturation) |
| `routing` | Candidate ordering, circuit breaking, cooling, capacity admission, attempt planning and retry budgets; zero SQL/axum |
| `usage` | Schemaless usage sampling and summaries; zero dependencies |
| `modelcatalog` | Normalization and parsing of external model facts; storage projections stay in the host |
| `drivers` | `Driver` trait, `DriverManifest`, `Protocol`, unified request/response, wire types, error classes and the inventory registry |
| `protocol-openai-completions` | Chat Completions codecs, SSE translation and egress scaffolding |
| `protocol-openai-responses` | Responses codecs and stream translation |
| `protocol-anthropic-messages` | Anthropic Messages codecs, stream translation and `count_tokens` |
| `protocol-gemini` | Gemini public `generateContent` contract; does not register a provider |
| `driver-support` | Shared vendor driver base (`VendorDriver`/`VendorSpec`); does not submit a driver registration |
| `kit` | Single import facade re-exporting the other core crates |

The core has no HTTP server, no billing policy, no permissions, no host schema
and no knowledge of host table names. `usage` has no dependencies; `routing`,
`usage`, `modelcatalog` and `drivers` forbid `sqlx`/`axum`.

## Host responsibilities

The host owns:

- All HTTP presentation: protocol ingress, `/api/v1` self-service, `/admin`,
  SPA hosting and public endpoints.
- All business domains: identity, sessions, accounts, economy, ledger, invites,
  promotion (gifts, tasks, activities, gift codes, claims and quota cards),
  OAuth, mail and payment adapters.
- All persistence: the schema baseline, migrations, SQL execution, usage
  rollups and the archived call-log lifecycle.
- The 5 first-party drivers (`openai`, `anthropic`, `gemini`, `deepseek`,
  `custom`) and the local bundle wiring point.
- Process assembly: lease, startup sequence, maintenance scheduler and
  background workers.

## Contracts

| Contract | Provider | Consumer |
|---|---|---|
| `Driver` trait, `DriverManifest`, `Protocol`, credential and outbound types | core `drivers` | host drivers and invoker |
| `UnifiedRequest` / `UnifiedResponse` / `StreamHandle` | core `drivers` | protocol handlers and invoker |
| Four protocol codecs and SSE translators | core `protocol-*` | host gateway handlers |
| `VendorDriver` / `VendorSpec` base | core `driver-support` | host drivers and public vendor drivers |
| Routing policies, circuit breaking, capacity and retries | core `routing` | host invoker and route planning |
| Pricing arithmetic | core `pricing` | host commerce and invoker |
| Money/time/crypto/pagination primitives | core `primitives` / `data` | host crates |
| Schemaless usage statistics | core `usage` | host reporters and dashboards |

Business vocabulary stays out of the core. A driver manifest names its provider
and endpoints; the core only defines the field types and mechanical behavior.

The same line applies to provider fingerprints and private wire formats: the
framework owns generic contracts, while fingerprint headers, private envelopes
and self-managed transports live in driver crates. A driver that builds its own
TLS or listener declares `TransportProfile.custom_egress = true`; the
driver-repository boundary gate allows the transport symbols only after that
declaration and still rejects host dependencies and unmarked global listeners.
Core protocol crates therefore carry no vendor-specific internal wire.

## Dependency direction

Allowed:

```
host crates → core crates
core crates → core crates (only edges registered in core edges.toml)
```

Forbidden:

```
core → host
core → a host table name or host settlement term
host → a second SQL engine or a second protocol codec
```

The core repository has its own boundary checker (`tools/boundary/check.mjs`)
and per-crate `build.rs` guards. It rejects host names in core source, host
dependencies, unregistered edges and symlinked source files.

The host has its own `tools/boundary/edges.toml` and `check.mjs`, which enforce
the internal dependency graph and forbidden external crates.

## Build and revision

- The host build requires `webui/dist` because of `rust-embed`.
- The core build does not require the host or the WebUI.
- The host resolves core and public driver crates with path dependencies pinned
  to `.github/hermes-core-revision` and `.github/hermes-driver-revision`.
- CI checks out both sibling repositories at those revisions before building the
  host.
- Version tracks are independent: core and public driver are `0.1.0`; the host
  version is `[workspace.package].version` in the root `Cargo.toml` (do not
  restate it here; `scripts/release/bump_version.mjs --check` owns it).

## Failure modes

- A core member missing from `edges.toml`, an unregistered edge, a path escape
  or a missing build guard fails the core boundary check.
- A host crate missing from the host `edges.toml` or using a forbidden external
  crate fails the host boundary check.
- A missing `../hermes-core` checkout or a revision mismatch fails the host build
  or release.
- Deleting a core dependency without updating the host manifest and edge ledger
  fails the boundary comparison.
- Pushing business policy (prices, settlement, subscriptions) down into the core
  violates the boundary and must be reverted to the host.
