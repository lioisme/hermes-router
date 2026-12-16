# Drivers

A driver adapts one upstream provider API to the gateway's canonical request and
response types. Drivers are stateless: they declare a manifest, build a client
once at boot, and receive credentials per call.

## Ownership and wiring

- Driver crates live in `rust/drivers/vendors/<name>` and are workspace members.
- `rust/drivers/bundle` depends on every driver crate and `extern crate`s it, so
  the inventory registrations are visible when the host reads
  `hermes_core_drivers::registrations()`.
- `hermes-router-bootstrap` calls `bundle::link()` once before building the
  driver fleet. The bundle is the only wiring point; business code never names a
  driver crate.

The driver trait and manifest types come from the sibling `hermes-core`
repository (`hermes-core-drivers`). Protocol adapters live in
`hermes-core-protocol-*`.

## The 12 first-party drivers

The 12 crates register 14 names: `agnes` and `opencode` are bases with two
facades each. The base names are not registered.

| Registered name | Crate | Protocols | `list_models` | `query_balance` | Built-in endpoint(s) |
|---|---|---|---|---|---|
| `agnes-intl` | `agnes` | `openai-completions` | yes | no | `https://apihub.agnes-ai.com/v1` |
| `agnes-cn` | `agnes` | `openai-completions` | yes | no | `https://api.agnes-ai.cn/v1` |
| `anthropic` | `anthropic` | `anthropic-messages` | yes | no | `https://api.anthropic.com` |
| `custom` | `custom` | all four | yes | no | none (manual) |
| `deepseek` | `deepseek` | `openai-completions`, `anthropic-messages` | yes | yes | `https://api.deepseek.com`; Anthropic leg uses `/anthropic` |
| `gemini` | `gemini` | `gemini` | yes | no | `https://generativelanguage.googleapis.com` |
| `minimaxi` | `minimaxi` | `openai-completions`, `anthropic-messages` | yes | no | `https://api.minimax.io` (enabled), `https://api.minimax.cn` (disabled) |
| `moonshot` | `moonshot` | `openai-completions`, `openai-responses`, `anthropic-messages` | yes | no | `https://api.moonshot.ai` (enabled), `https://api.moonshot.cn` (disabled) |
| `ollama` | `ollama` | `openai-completions` | yes | no | none (manual, e.g. `http://127.0.0.1:11434/v1`) |
| `openai` | `openai` | `openai-completions`, `openai-responses` | yes | no | `https://api.openai.com/v1` |
| `opencode-zen` | `opencode` | `openai-completions`, `anthropic-messages` | yes | no | `https://opencode.ai/inference/openai/v1` and `https://opencode.ai/inference` |
| `opencode-go` | `opencode` | `openai-completions`, `anthropic-messages` | yes | no | `https://opencode.ai/inference/go/openai/v1` and `https://opencode.ai/inference/go` |
| `openrouter` | `openrouter` | `openai-completions` | yes | yes | `https://openrouter.ai/api/v1` |
| `zai` | `zai` | `openai-completions`, `anthropic-messages` | no | no | `https://api.z.ai` (enabled), `https://open.bigmodel.cn` (disabled) |

The `custom` driver is the escape hatch for any other OpenAI-compatible,
Anthropic Messages or Gemini endpoint. It has no built-in base URL; the instance
must supply one.

## Manifest

`DriverManifest` is static and serializable. The fields that matter for
operations:

| Field | Meaning |
|---|---|
| `name` | Registered identifier, equal to the directory name for facade drivers |
| `driver_type` | `OpenApi` for every driver in this repository |
| `protocols` | Egress protocol legs the driver implements |
| `account_kinds` | `key`, `anonymous` or `account_password` |
| `credential_acquisition` | How credentials arrive: pasted key or an authorization flow |
| `built_in` | Built-in endpoints, UA and anonymous credentials; `None` means fully manual |
| `form_schema` | Instance-level driver parameters, in display order |
| `credential_schema` | Fields that travel with each user credential |
| `egress_proxy_allowed` | Whether a credential-level egress proxy may be used |
| `user_agent_policy` | `Driver`, `Locked` or `Passthrough` (see User-Agent) |
| `transport` | Optional transport profile; `None` uses the shared clients |
| `client_envelope` / `response_envelope` | Envelope rewrites; `None` means none |

The optional live catalog declaration is returned by the `Driver::catalog()`
trait method, not stored in `DriverManifest`; `list_models` remains a separate
capability declaration.

## User-Agent

Provider instances choose one of four strategies; the driver declares which are
valid:

| Strategy | Meaning |
|---|---|
| `gateway_default` | Hermes-Core gateway UA (openapi default) |
| `built_in` | The driver's own declared UA; offered only when the driver declares one |
| `custom` | The instance's `user_agent` value |
| `passthrough` | The caller's inbound UA, only on drivers that declare `Passthrough` |

`Driver` policy uses channel custom UA > built-in UA > gateway UA. `Locked`
means the driver accepts only its locked UA; the instance selector is disabled
and the write path rejects every other strategy. An empty `Locked` value locks
to the gateway UA rather than silently falling back.

The single resolver is `DriverManifest::resolve_instance_user_agent`. Both
credential validation (catalog `/models`) and inference use it; a validation
path that writes `user_agent: ""` is a defect (see issue #15). The driver's
`catalog_user_agent`, when declared, applies only to the catalog leg.

Capabilities are a separate declaration: `list_models` and `query_balance`. A
driver without a live catalog endpoint must declare `list_models=false` and
return `catalog_unsupported`; it must not fake a static list. A driver that does
not implement balance must declare `query_balance=false`.

## Protocols

The canonical protocol set is closed:

- `openai-completions`
- `openai-responses`
- `anthropic-messages`
- `gemini`

A driver implements a subset. The host computes the effective protocol set as
`driver.protocols ∩ channel.protocols`; an out-of-set call returns
`protocol_not_supported_by_model` (503). When the ingress protocol is in the
effective set, the request is relayed natively with no conversion. Otherwise, if
protocol conversion is enabled, the request is converted to the first protocol
in the effective set. See [PROTOCOLS.md](PROTOCOLS.md).

## Catalog and balance

A catalog declaration contains the endpoint, parser, method, pagination, auth
style and free/paid visibility. Supported parsers include OpenAI `data[]`, bare
arrays, object maps, category maps and Gemini `models[]`. Cursor pagination
supports `cursor_field`, `next_field`, `more_field` and `max_pages`.

Only `deepseek` and `openrouter` implement live balance in this repository.
Other drivers return `balance_unsupported`.

## Adding a driver

1. Create `rust/drivers/vendors/<name>` with a `DriverManifest` and an
   `inventory::submit! { DriverRegistration { … } }`.
2. Add `build.rs` with
   `include!("../../../../tools/boundary/edge_guard.rs");` so the dependency
   guard runs.
3. Add a five-language `i18n.json` (`zh`, `en`, `ja`, `ko`, `pt`) with at least
   a `description`.
4. Register the crate in the root `Cargo.toml` workspace members and
   `[workspace.dependencies]`.
5. Add the dependency and `extern crate` line to `rust/drivers/bundle`.
6. Add contract tests under `rust/drivers/vendors/<name>/tests/contract.rs`.
7. Run `node scripts/validation/driver_set.mjs .` and the workspace tests.

The set gate enforces the exact 12-driver set, bundle wiring, five-language
resources, inventory registration and the absence of non-standard driver
vocabulary.

## Runtime catalog and hot-plugged bundles

The console driver list is the **runtime registry**, not a source-tree constant:
`GET /admin/provider-drivers` returns every manifest linked into the running
binary. A deployment that composes an additional bundle (a downstream
composition root that calls its own `link()` before `build_drivers`) sees those
drivers in the same list, the same create grid and the same instance filters.
The public repository always links the 12 first-party drivers above.

If the database already contains provider instances whose `driver_name` is not
linked in the running binary (wrong build, or a driver renamed without a data
migration), the endpoint returns them in `unlinked_drivers` and the console
shows an explicit warning instead of silently hiding them. `driver_genericity.mjs`
additionally rejects host-side dispatch on a concrete driver name; capabilities
must come from the manifest. The only allowed literal is the `custom` escape
hatch used by legacy rows.

Upstream OAuth uses one callback path plus a compatibility alias
(`/auth/callback`) for authorization pages that whitelist that exact path. The
alias shares the same handler and fail-closed state semantics; it is registered
here as a framework-level compatibility exemption, and new aliases require the
same registration.
