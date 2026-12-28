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
| Upstream | 401/402/403/408/429, 5xx, transport, parse, envelope, capacity/model-unavailable signals, model content-policy refusal (`model_refusal`), candidate-instance refusal (`route_refused`) | Allowed |
| Gateway | Driver cannot build or represent the request; admission/configuration failures | Never |

A generic upstream 4xx without a recognized client signal remains upstream
responsibility and may rematch; it is never assumed to be the caller's fault.

### No known-capacity preselection

Platform routing never pre-sorts candidates by capacity, credentials, health or
a busy marker. Candidates are tried strictly in the platform model's explicit
route policy order. A saturated provider or unavailable credential is a
request-scoped attempt failure; the same request advances to the next
candidate. If every candidate is unavailable, the request fails immediately
with a capacity-exhausted error; it never waits in a model queue. There is no
process-local route health, busy TTL or cooldown memory across requests.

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

There is no persisted or process-local credential/route health cooldown state.
A failing attempt is classified in the current request and advances to the next
candidate when responsibility allows; success or failure is not remembered for
later requests. Administrators control durable availability with the `enabled`
switch. Per-credential concurrency/RPM/TPM counters are bounded process-local
scheduling state and are not visible to platform models.

## Failover and retries

- The attempt plan is ordered by the routing policy.
- Whether an attempt advances is decided by the semantic `FailureClass` and its
  `Responsibility`, not by a single status-code rule. Only upstream
  responsibility advances (401/402/403/408/429, 5xx, transport, parse, capacity
  and model-unavailable signals). Candidate refusal is a two-kind contract at
  the upstream-model boundary: `Busy` (capacity/rate/concurrency/unavailable)
  and `Requirements` (driver admission or an instance guardrail hit) are
  sibling kinds. Both mean "this upstream model refuses the platform model's
  route", never "the user's Agent is rejected". Both advance immediately to
  the next candidate, never retry the same rejected upstream model in the same
  request, never wait or reorder the policy queue, and never cool down or
  persist health. `Requirements` also skips the rest of that provider
  instance's credentials, endpoints and upstream models for the current
  request.
  Instance guardrails are evaluated per candidate; an input or buffered-output
  hit is a `Requirements` refusal, not a pre-route caller response (see
  [GUARDRAILS.md](GUARDRAILS.md)). If every candidate refuses or is busy, the
  client receives only `503 no_available_upstream`, never
  `content_policy_violation`. A real upstream model content-policy refusal
  (`model_refusal`) remains distinct and may fail over. User responsibility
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
- No platform-model capacity queue, busy marker, route health preselection or
  cross-request cooldown. Per-credential limits live inside the provider instance
  and are process-local, matching the one-process-per-database deployment.
- No user/route “group” entity. `reserved_groups` is a username reservation
  table, not a routing group.

Billing and wallet details are in [BILLING.md](BILLING.md); credential security
is in [CREDENTIALS.md](CREDENTIALS.md).
