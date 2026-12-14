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
| Route | `virtual_model_routes` | Links a platform model to an upstream model with weight and priority |
| Upstream model | `physical_models` | Upstream model id on a specific provider |
| Channel | `channels` | Upstream connection: protocol set, UA policy, attempt policy |
| Endpoint | `channel_endpoints` | Base URL, priority, protocol subset, enabled flag |
| Credential | `channel_credentials` | Encrypted upstream key or OAuth material |
| Account block | `upstream_account_blocks` | Upstream account disable window |

A platform model may have several routes. Each route contributes a weight and a
priority; lower priority values are preferred, and weights break ties within a
priority band.

## Routing policies

The policy for a platform model is stored in `routing_policies` and selected by
`kind`:

| Kind | Behavior |
|---|---|
| `priority_weight` | Default. Order by priority, then weighted choice within the band |
| `weighted_round_robin` | Smooth weighted round-robin across eligible routes |
| `failover` | Try routes in priority order until one succeeds |
| `random` | Uniform random choice among eligible routes |
| `least_inflight` | Prefer the route with the fewest in-flight requests |
| `least_cost` | Prefer the route with the lowest current cost |

An attempt can fail over to the next candidate within the retry budget. The
single decision is the core HTTP responsibility classifier:

| Responsibility | Examples | Rematch |
|---|---|---|
| User | Context length, max tokens, content policy, unsupported parameter/feature, unsupported reasoning effort, 413/415 | Never |
| Upstream | 401/402/403/408/429, 5xx, transport, parse, envelope, capacity/model-unavailable signals | Allowed |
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

Within a channel, the invoker plans an ordered list of `(endpoint, credential)`
attempts:

| Credential strategy | Behavior |
|---|---|
| `credential_major` | Default. Iterate credentials first, endpoints second |
| `round_robin_endpoint_major` | Rotate endpoints first, credentials second |
| `weighted_random` | Weighted random credential choice per endpoint |
| `fill_first` | Drain the first healthy credential before moving on |

A channel can carry an `attempt_policy` that overrides retry and timeout
parameters for its routes.

## Credential and upstream-model health

Health is persisted per entity, not inferred from a binary success flag:

- `channel_credentials` / `provider_credentials` have `active`, `cooling`
  (TTL), `open` (TTL) and `retired` states in `provider_credential_health`.
- Platform-model routes have `virtual_model_route_health` with the same four
  states. A model that is missing or unsupported on one upstream leg cools or
  opens **that association only**; another platform model referencing the same
  upstream model is unaffected. Provider-instance models have no health state.
- Channels and endpoints keep a process-local transport circuit
  (`closed` / `open` / `half-open`) for 5xx, timeouts, parse failures and
  unreadable envelopes. That circuit does not mutate credential or route state.
- Manual disable means `retired`; manual enable validates first and resets the
  row to `active` on success. `cooling`/`open` are skipped until their deadline;
  `retired` is skipped permanently until an operator resets it.

The failure matrix is documented in [CREDENTIALS.md](CREDENTIALS.md). In short:
401/403 retire the credential; 402/insufficient quota opens the account or
credential; 429 cools the credential; a missing model cools the route
association; 5xx/transport degrade the endpoint/channel; client errors write no
health at all.

Persisted credential and route health cools linearly by default
(`N, 2N, 3N, …`) and escalates to `open` after `resilience_max_cooldowns`
consecutive episodes; repeated opens retire the entity. The process-local leg
circuit uses the configurable exponential backoff (`resilience_backoff_*`).
Both are configurable; see [CONFIGURATION.md](CONFIGURATION.md).

## Balance gate and holds

Before a request leaves the gateway:

1. The invoker resolves the platform model's standard price.
2. It estimates an upper bound: 8192 prompt tokens and `max_tokens` or 4096
   completion tokens.
3. If the wallet balance is below the estimate and no quota card covers the
   call, it returns HTTP 402 `insufficient_balance` without contacting upstream.

For ordinary user-funded calls, the gateway places a wallet hold after a route
is selected and before the upstream call. Own-credential legs and
platform-funded (`free`/`test`) legs skip the hold; a matched reward quota card
also skips the balance gate and is charged at settlement.

The hold TTL is 900 seconds. Settlement charges the actual usage; unused hold
amounts are released. An under-estimated call records the difference as
`unbilled_micros` instead of failing the response.

## Failover and retries

- The attempt plan is ordered by the routing policy.
- Whether an attempt advances is decided by the semantic `FailureClass` and its
  `Responsibility`, not by a single status-code rule. Only upstream
  responsibility advances (401/402/403/408/429, 5xx, transport, parse, capacity
  and model-unavailable signals). User responsibility (context length, max
  tokens, content policy, unsupported parameter/feature/reasoning effort) and
  gateway responsibility (driver build/unsupported) terminate. Unclassified
  failures stay conservative and do not rematch.
- Cooling credentials and cooling/open route associations are skipped. A
  channel whose credential rows exist but are all retired fails closed with
  `credential_unavailable`; it is never treated as an anonymous channel.
- A channel/endpoint transport circuit opens after repeated failures and
  half-opens after the cooldown (probe count is configurable). This circuit is
  process-local and separate from persisted credential/model health.
- The retry budget is bounded so a request cannot fan out indefinitely across
  the whole fleet.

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
