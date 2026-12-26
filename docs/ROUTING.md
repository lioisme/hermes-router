# Routing

Routing turns a client request for a platform model into one upstream call. The
chain is:

```
client model → virtual model → virtual model route(s) → channel → endpoint
             → credential(s) → upstream request
```

## Entities

| Entity | Table | Role |
|---|---|---|
| Platform model | `virtual_models` | Public model name, prices, modalities, tier, routing policy |
| Route | `virtual_model_routes` | Links a platform model to an upstream model with weight, priority and explicit position |
| Upstream model | `physical_models` | Upstream model id on a specific provider |
| Channel | `channels` | Upstream connection: protocol set, UA policy, credential policy |
| Endpoint | `channel_endpoints` | Base URL, priority, protocol subset, enabled flag |
| Credential | `channel_credentials` | Encrypted upstream key or OAuth material with scheduling facts |
| Account block | `upstream_account_blocks` | Upstream account disable window |

A platform model may have several routes. `ordered` uses each route's explicit
`position` (creation order within the model); `weighted` uses `priority`
(lower first) and `weight`.

## Routing policies

The policy for a platform model is a column on the model itself
(`virtual_models.routing_policy`). Two policies exist:

| Kind | Behavior |
|---|---|
| `ordered` | Default. Try routes by `position` (creation order; administrators can reorder), then id |
| `weighted` | Group by `priority` (lower first); within a band pick the first by smooth weighted round-robin and fall back through the band by weight |

An upstream model never reports whether it is busy or idle. The platform model
walks the policy order and tries the next candidate when the current one
refuses the attempt (rate limit, capacity, upstream error). `ordered` makes
that sequence explicit; `weighted` spreads load across a band.

An attempt can fail over to the next candidate within the retry budget. The
single decision is the core HTTP responsibility classifier:

| Responsibility | Examples | Rematch |
|---|---|---|
| User | Context length, max tokens, unsupported parameter/feature, unsupported reasoning effort, 413/415 | Never |
| Upstream | 401/402/403/408/429, 5xx, transport, parse, envelope, capacity/model-unavailable signals, model content-policy refusal (`model_refusal`) | Allowed |
| Gateway | Driver cannot build or represent the request; admission/configuration failures | Never |

A generic upstream 4xx without a recognized client signal remains upstream
responsibility and may rematch; it is never assumed to be the caller's fault.

### Known capacity before ordering

Before the policy order is applied, candidates are partitioned by known,
process-local availability: instance and credential slots
(`max_concurrency`, `max_concurrency_per_credential`), credential and route
health, the private/public visibility for the caller, and a short TTL busy
marker written after an upstream capacity failure. Known-available legs keep
policy order and are tried first; known-busy legs move behind them. If every
leg is known busy, ordering falls back to the policy order and the existing
capacity queue decides whether to wait. Upstream capacity failures never retire
a route association, and a route busy marker never becomes health state.

Capacity identity is the provider-instance id, not the channel id: instance
recreation or migration can leave the two id spaces different, and candidate
headroom must read the same counter that admission writes. A capacity failure
writes only the short TTL model/leg busy marker; it does not feed the channel
error-rate window or demote the channel. The shared model
queue limit only counts credentials every caller can use; `private` credentials
add capacity at the instance/credential admission layer, not to the shared
queue. Capacity failures are a model-level fact: they write the busy marker and
the channel error-rate window, but never open a channel-wide circuit, so one
saturated model does not take other models on the same channel down.

The busy marker lifetime is its own setting (`capacity_busy_ttl_secs`, default
30 s, `0` disables it). It is a local inference from an upstream capacity
failure, not an upstream-reported busy/idle state. Chat, images, embeddings and
media all use the same all-candidates-busy wait loop; the request remains
`queued` only while it is actually waiting.

## Endpoint and credential scheduling

Within a channel, the invoker plans an ordered list of `(credential, endpoint)`
attempts: credentials are ranked by `priority` (higher first), `position`
(lower first) and pool index; each credential is then paired with the channel's
active endpoints in `priority` order, truncated by the host attempt cap.

The provider's credential policy (`channels.credential_policy`) chooses the
first credential:

| Credential policy | Behavior |
|---|---|
| `rotate` | Default. Start each request one step further around the rank, so requests spread evenly across the pool |
| `ordered` | Always start at the highest-ranked credential (primary/backup) |
| `weighted` | Within the highest `priority` band, pick the starting credential by smooth weighted round-robin on `weight`; lower bands are only reached after the higher band is exhausted |

`rotate` and `weighted` advance their cursor only when a credential is actually
attempted; skipped candidates do not consume their turn. A provider with no
credential rows is an anonymous channel: each endpoint is tried once.

## Credential and upstream failover

There is no persisted credential or route health table. A failing attempt is
classified in the current request and advances to the next candidate when
responsibility allows; classified failures update the process-local runtime
cooldown state, which is cleared on restart and resettable by an administrator.
Administrators control durable availability with the `enabled` switch. Capacity
and in-flight counters are bounded per-process transient permits, not
historical routing memory.

## Failover and retries

- The attempt plan is ordered by the routing policy.
- Whether an attempt advances is decided by the semantic `FailureClass` and its
  `Responsibility`, not by a single status-code rule. Only upstream
  responsibility advances (401/402/403/408/429, 5xx, transport, parse, capacity
  and model-unavailable signals). A model content-policy refusal
  (`model_refusal`, including a non-streaming 200 `refusal`/`content_filter`
  response) also advances to the next candidate but does **not** cool down or
  penalize the candidate; if every candidate refuses, the client receives the
  gateway's `400 content_policy_violation` response. User responsibility
  (context length, max tokens, unsupported parameter/feature/reasoning effort)
  and gateway responsibility (driver build/unsupported) terminate. Unclassified
  failures stay conservative and do not rematch. A streaming 200 response that
  has already emitted its first semantic output is never retried, because the
  stream is committed.
- Disabled credentials are skipped. A channel whose credential rows exist but
  all are disabled fails closed with `credential_unavailable`; it is never
  treated as an anonymous channel.
- Retry, attempt and total-time budgets are bounded so a request cannot fan out
  indefinitely across the fleet.

## Decision log

Every routing decision is recorded in `routing_decisions` with the request id,
candidate list, selected route, failure classes and timings. Administrators can
inspect it at `/api/v1/admin/routing-decisions` and replay a specific request.
This is the primary tool for answering "why did this request go there?".

## What does not exist

- No subscription plans or plan-level multipliers.
- No cross-process or persistent concurrency reservation (capacity counters
  are process-local, matching the one-process-per-database deployment).
- No user/route “group” entity. `reserved_groups` is a username reservation
  table, not a routing group.

Billing and wallet details are in [BILLING.md](BILLING.md); credential security
is in [CREDENTIALS.md](CREDENTIALS.md).
