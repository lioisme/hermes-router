# Rewards

The rewards domain issues non-cash service credits (quota cards) to users who
meet conditions. It is deliberately generic: the domain knows tasks, gates,
reward items, drops and claims, but not AI vendors, credentials or call usage.
Those facts are supplied by condition drivers.

## Entities

| Entity | Table | Role |
|---|---|---|
| Reward item | `reward_items` | What is issued: a quota card with tokens, validity and optional stock |
| Gate | `reward_gates` | One reusable condition, with a user-facing title and description |
| Task | `reward_tasks` | A claimable channel: gates + reward items + time window + limits |
| Drop | `reward_drops` | A directly claimable grant: gates (optional) + reward items + window + limits |
| Grant | `reward_task_grants` / `reward_drop_grants` | Many-to-many link from a task/drop to reward items |
| Gate link | `reward_task_gates` / `reward_drop_gates` | Many-to-many link from a task/drop to gates |
| Claim | `reward_claims` | One claim event, linked to exactly one task or drop |
| Quota card | `quota_cards` | One issued card per reward item per claim |

A gate is **one** atomic condition (`gate_kind` + scalar `params`). A task or
drop combines multiple gates with logical AND: every gate must pass before a
claim is accepted. Multi-value choices are expressed as **multiple gates** (one
per value), not as an array inside one gate. The only set-valued parameter is
`invite_count.providers`, which is declared as `multi_select` and carries an
array of providers inside that single condition. Tasks and reward items are
decoupled; one task can grant several reward items and one item can be
referenced by several tasks.

## Conditions

Condition drivers are registered from `drivers/marketing`; each driver declares
its fields, validates parameters and evaluates a user-specific fact. Built-in
kinds include account age, activity, email binding, provider binding, token
usage, client usage, invitee count, credential verification, GitHub star and
`invited`.

`invited` has no parameters and passes when the current user is the invitee in
an `invite_relations` row. It answers "was this user invited?", not "how many
people did this user invite?" (that is `invite_count`).

Every gate has a `description` written for the user: it explains how to reach
the condition, not just what the condition is. The user-facing task/drop
response includes the gate title, description, parameters, current/target
progress and a `passed` flag.

## Limits

Tasks and drops support three independent limits:

| Column | Scope | Meaning |
|---|---|---|
| `total_limit` | All users | Maximum total claims for this task/drop; `NULL` = unlimited |
| `per_user_limit` | One user, lifetime | Maximum claims by one user; `NULL` = unlimited |
| `daily_limit` | One user, per business day | Existing daily cap; `NULL`/`0` keeps the legacy "once" semantics for tasks and "daily once" for drops |

Claim checks run inside one `BEGIN IMMEDIATE` transaction in this order:
global total, per-user lifetime, daily, item stock. The transaction then inserts
the claim and issues one card per reward item. A failure rolls the whole claim
back; there is no partial issuance.

Stable errors: `reward_total_limit_reached`, `reward_per_user_limit_reached`,
`reward_daily_limit_reached`, `reward_already_claimed`, `reward_out_of_stock`.

## Claim flow

1. The task/drop must exist, be enabled and be inside its time window.
2. Every linked gate must be enabled and must pass for the current user.
3. At least one enabled reward item must be linked.
4. The four limit checks and stock checks run in one transaction.
5. One quota card is issued per reward item; the response contains the full
   `cards` array.

When a gate fails, the response code is `reward_not_achieved` (task) or
`reward_gate_not_met` (drop) and the message includes the failed gates with
their id, code, title, kind, params, progress and `known` flag. Clients should
render the specific unmet condition rather than a generic "not eligible".

Some facts can only be checked against an external service at claim time (for
example GitHub Star). Such a gate is marked `verification_required: true` and
stays **clickable** in the task/drop list regardless of whether a binding token
is currently usable; the claim endpoint performs the authoritative check. A
missing or unreadable token returns the actionable 409
`oauth_binding_reauth_required`, and the client offers
`action: "binding_token"` ("re-authorize with the provider"). Only a known
failed gate, a disabled/unknown gate, or an invalid configuration blocks
`claimable`.

GitHub API status is interpreted conservatively: 401 invalidates the stored
token (clear it and re-authorize); 403/429 are rate-limit/risk/permission
responses and leave the token intact, returning the retryable 502
`reward_star_check_failed`; 404 means "not starred"; 204 means "starred". The
claim response never surfaces a raw token/decryption error.

## Validation

Every successful OAuth login refreshes the stored provider profile snapshot
(username, email, provider creation time, raw profile, `synced_at`) and the
binding token. Re-authorizing the same provider account updates the existing
identity instead of failing with `oauth_already_linked`.

Admin create/update validates the configuration before storing it:

- A task needs a non-empty title, at least one enabled gate and at least one
  enabled reward item.
- A drop needs a non-empty title and at least one enabled reward item; gates are
  optional.
- Referenced gates and items must not be soft-deleted or disabled.
- Gate descriptions are required on create/update.
- `total_limit` and `per_user_limit`, when set, must be positive.
- Driver parameters are parsed and reference-checked by the driver
  (`provider_bound` needs a configured provider, `credential_verified` needs an  existing instance, `token_usage` needs a known model, and so on).

Configuration errors use `invalid_reward_config` with a `param` pointing at the
offending field and a message naming the concrete problem. The admin UI should
show that message next to the field/gate instead of collapsing it into a
generic "invalid reward task configuration".

## Admin surface

The admin routes live under `/api/v1/admin/marketing`:

- `tasks`, `items`, `gates`, `drops`: CRUD plus `/batch` enable/disable/delete;
  list endpoints accept `page`, `page_size` and `q` (title/code/description).
- `condition-drivers`: driver manifests for the generic condition editor.
- `model-options`: platform models available to `token_usage`.
- `claims`, `cards`: paginated ledgers.

The console tables show identity first, compact gate/reward/limit chips, a
status switch and row actions; full descriptions and evidence live in the row
detail dialog. Each table owns its search/filter toolbar inside its card.

Row-level enable/disable uses the same batch operation with a single id. The
status column in the console is a switch, not a read-only badge.
