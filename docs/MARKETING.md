# Marketing and promotion

The promotion domain decides who receives what: gifts (payloads), tasks
(verifiable conditions), activities (a window combining tasks with one or more
gifts) and gift codes (batch-generated codes). The domain is generic: it knows
conditions, limits, claims and quota cards, not specific upstream services or
call usage. Those facts are supplied by condition drivers.

## Abstractions

| Entity | Tables | Role |
|---|---|---|
| Gift | `gifts`, `gift_models` | The payload to issue: balance, tokens (quota card) or subscription (reserved) |
| Task | `tasks` | One reusable, verifiable condition (`kind` + `params`); formerly called a gate |
| Activity | `activities`, `activity_tasks`, `activity_gifts` | Many tasks plus one or more gifts, a time window, limits and a popup flag |
| Gift code batch | `gift_code_batches`, `gift_code_batch_gifts` | One issuance run of codes bound to one or more gifts |
| Gift code | `gift_codes` | One single-use code inside a batch, stored as a hash plus ciphertext |
| Claim | `activity_claims`, `gift_code_claims` | One claim event; a code claim is unique per user and code |
| Gift issue | `gift_issues` | The fulfillment ledger row for a claim: `pending`, `issued` or `failed` |
| Quota card | `quota_cards`, `quota_card_models`, `quota_card_usage` | A non-cash token allowance issued by a token gift |

There is no separate reward item, gate or drop entity. A task is one atomic
condition: multi-value choices are expressed as multiple tasks, not as an array
inside one task. An activity combines its tasks with logical AND.

## Gift kinds

| `kind` | Payload | Issuance |
|---|---|---|
| `balance` | `amount_micros > 0`; `tokens` and `plan_code` must be null | Wallet credit (`wallet_transactions.kind='redeem'`) in the claim transaction |
| `tokens` | `tokens > 0` and at least one model in `gift_models` (every referenced model must exist); no amount or plan code | One quota card, valid for `valid_days` (0 = no expiry) |
| `subscription` | `plan_code` | Reserved; not implemented |

`subscription` is accepted by the schema but rejected by every write path with
HTTP 422 `gift_kind_unsupported`. A subscription gift cannot be created, claimed
or used to create a code batch.

A gift also carries a generated `code` (`gift_<uuid>`), title, description,
`is_enabled` and its model list. Editing a gift changes future issuance only;
issued cards snapshot their token amount, expiry and model names. Deleting a
gift is always allowed: in one transaction the gift is soft-deleted, linked
activities are disabled and unlinked, and linked code batches are disabled;
claims, gift issues, quota cards and wallet history are preserved. There is no
reference deadlock or `gift_in_use` block.

## Tasks (conditions)

A task stores one condition driver `kind` and a JSON `params` object. On create
and update the server parses the parameters with the driver and verifies
referenced objects before storing the row. The built-in drivers are:

| Kind | Condition |
|---|---|
| `account_age` | Account age in days |
| `activity` | Number of calls in a trailing window |
| `client_call` | The user has called with a named client |
| `credential_verified` | The user submitted a credential for the instance that has passed validation (any successful call counts) |
| `email_bound` | An email is bound, optionally verified |
| `github_star` | The user starred an `owner/name` repository |
| `invite_count` | Invitee count, optionally across named providers |
| `invited` | The current user was invited (an `invite_relations` row exists) |
| `provider_bound` | The user bound a named OAuth provider |
| `token_usage` | Token volume, optionally scoped to a model and window |

`github_star` is verified against GitHub at claim time. The user list marks such
a task `verification_required` and exposes `action: "binding_token"`; the claim
endpoint performs the authoritative check. The binding stores the complete
RFC 6749 token snapshot (access token, refresh token, expiry, granted scope and
provider account id), all encrypted. Before checking, an expired access token is
refreshed transparently; a GitHub 401 triggers one refresh attempt and only then
returns 409 `oauth_binding_reauth_required`. A stored token is **never deleted
automatically** — 401, decryption failure and refresh rejection keep the row so
an operator can restore the master key or the user can re-authorize explicitly.
GitHub 403/429 responses return the retryable 502 `reward_star_check_failed`.

Unknown or invalid stored drivers never crash the user list: the task is shown
as unknown and blocks claiming until an administrator fixes it.

## Activities and limits

An activity references one or more gifts and at least one enabled task. It has
an optional `starts_at`/`ends_at` window (epoch seconds, `ends_at` must be
greater than `starts_at`), three independent limits and a `popup` flag. The flag
selects the bottom-left dock reminder only; activity cards themselves are
standard cards, show progress inline, and open the full task list from a
"view tasks" button and dialog.

| Column | Scope | `NULL` meaning |
|---|---|---|
| `daily_limit` | One user, one business day | No daily cap; the user response then reports `claim_period: "once"`. `0` behaves like `NULL` |
| `per_user_limit` | One user, lifetime | Unlimited. Set `1` for a one-time activity |
| `total_limit` | All users | Unlimited |

The business day is UTC+8 (`BUSINESS_TZ_OFFSET_MINUTES = 480`); the user
response includes `next_reset_at` at the next UTC+8 midnight. The `claimed` flag
becomes true when a set limit is exhausted; with no limits it stays false. Limit
checks run inside one `BEGIN IMMEDIATE` transaction in this order: total,
per-user, daily. The claim and one `gift_issues` row per gift are inserted in
the same transaction, then every gift is fulfilled; any error rolls the whole
claim back, so no claim survives a failed delivery.

The user activity list is newest first and includes the gift, `gift_models`,
`claimed`/`claimable`, `verification_required`, per-scope claimed/remaining
counts, `claim_period`, `next_reset_at`, the task list with progress, and the
activity's passed/target task count. A pending or failed issue from an earlier
attempt is reused when the limits still allow the claim, instead of creating a
second claim for the same activity.

## Gift codes

A code batch binds one or more gifts to `quantity` generated codes, an optional
`expires_at`, a title and a memo. Codes are 20-character Crockford strings;
the database stores a SHA-256 hash, an encrypted copy for administrator reveal
and a display hint. Plaintext codes are returned in the create response;
individual codes can later be decrypted through the audited reveal endpoint.
The gift set is immutable after creation so escrow and issued codes stay
reconcilable.

| Property | Behavior |
|---|---|
| Quantity | Positive; cannot exceed the configured batch limit |
| Use count | New batches issue single-use codes (`max_uses=1`); migrated codes keep their original `max_uses`. One claim per user per code is enforced by `UNIQUE (code_id, user_id)` |
| Expiry | Batch and code rows carry `expires_at`; an expired code returns 409 `redeem_expired` |
| Active | A batch can be deactivated and reactivated; an inactive code or batch returns 409 `redeem_inactive` |
| Reveal | `GET /admin/marketing/code-items/{id}/reveal` decrypts one code, is audited and is `no-store` |
| Escrow | Balance gifts freeze `Σ(amount_micros) × quantity` at batch creation; tokens gifts have no escrow |
| Delete | Archives the batch (disables it and releases escrow); codes, claims and gift issues are preserved |

Deactivating or deleting a balance batch releases the outstanding unredeemed
escrow; reactivating freezes it again. Outstanding escrow is recomputed from
active codes and every balance gift in the batch as
`Σ((max_uses - claims) × amount_micros)`. Legacy
`wallet_redeem_codes` rows were migrated into gift batches by the 30→31 upgrade;
their `max_uses` value is preserved.

## Fulfillment

| Gift kind | Fulfillment |
|---|---|
| `balance` (activity) | `wallet::grant_gift_tx` credits the wallet against `PLATFORM_EQUITY` |
| `balance` (gift code) | The same credit against `PLATFORM_REDEEM_ESCROW`, the escrow frozen at batch creation |
| `tokens` | `issue_token_card_tx` creates a quota card and marks the issue `issued` with `issued_ref = card:<id>` |
| `subscription` | Not implemented; fails closed |

A balance credit writes one `wallet_transactions` row with `kind='redeem'` and
`ref_id = gift:<issue_id>` in the same transaction as the claim and issue. A
unique index on that reference is the idempotency anchor: calling it twice
returns the same reference and never credits twice. Token cards are non-cash:
they never enter the wallet, and their consumption is recorded in
`quota_card_usage`.

## Claim and redemption order

Activity claim (`POST /rewards/activities/{id}/claim`):

1. The activity exists, is enabled and not deleted; otherwise 404 or 409.
2. The current time is inside the window (`reward_activity_not_started` /
   `reward_activity_ended`).
3. Every linked gift exists, is enabled and not deleted, and none is
   `subscription`.
4. Every linked task is enabled and its driver evaluates to a pass. Failures
   return 422 `reward_task_not_met` with a `failed_tasks` array of progress rows.
5. Every token gift must reference at least one model, and every referenced model
   must exist.
6. The transaction checks total, per-user and daily limits, reuses pending
   issues when present, inserts the claim and one pending issue per gift.
7. Fulfillment runs for every gift and each issue is marked `issued`; the
   transaction commits.

Code redemption (`POST /rewards/codes/redeem`) with `{ "code": "…" }`:

1. Normalize the code (Crockford, 20 characters); anything else is 404
   `redeem_invalid`.
2. Look up the hash; unknown codes are 404 `redeem_invalid`.
3. An inactive code or batch returns 409 `redeem_inactive`; an expired code
   returns 409 `redeem_expired`.
4. The same user redeeming the same code again returns 409
   `reward_already_claimed`; a code that reached `max_uses` returns 409
   `redeem_used`.
5. Insert the code claim and pending issue, fulfill, mark issued, commit.

Activity claim success returns the claim receipt, the gifts and every delivery
(`cards` or `balance_micros` per gift, plus the summed compatibility fields).
Code redemption returns the gifts and the same delivery fields.

## API

| Surface | Method and path | Purpose |
|---|---|---|
| User | `GET /rewards/activities` | Visible activities with tasks, gift, limits and progress |
| User | `POST /rewards/activities/{id}/claim` | Claim one activity |
| User | `GET /rewards/cards` | The caller's quota cards |
| User | `GET /rewards/cards/{id}` | One card plus its recent usage |
| User | `GET /rewards/issues` | The caller's gift issues (`source`: `activity` or `code`) |
| User | `POST /rewards/codes/redeem` | Redeem a gift code |
| User | `POST /rewards/binding-token/reveal` | Reveal the caller's GitHub binding token (`no-store`, audited) |
| Admin | `/admin/marketing/gifts` | List/create gifts; `PATCH`/`DELETE /gifts/{id}`; `POST /gifts/batch` |
| Admin | `/admin/marketing/tasks` | List/create tasks; `PATCH`/`DELETE /tasks/{id}`; `POST /tasks/batch` |
| Admin | `/admin/marketing/activities` | List/create activities; `PATCH`/`DELETE /activities/{id}`; `POST /activities/batch` |
| Admin | `/admin/marketing/codes` | List/create code batches; `PATCH`/`DELETE /codes/{id}` |
| Admin | `/admin/marketing/codes/{id}/items` | Codes in one batch with hint, uses and expiry |
| Admin | `/admin/marketing/code-items/{id}/reveal` | Decrypt one code |
| Admin | `/admin/marketing/code-items/{id}/claims` | Claims of one code |
| Admin | `/admin/marketing/condition-drivers` | Driver manifests for the condition editor |
| Admin | `/admin/marketing/model-options` | Platform models available to token gifts |
| Admin | `/admin/marketing/claims` | Activity claim ledger |
| Admin | `/admin/marketing/cards` | Issued quota cards |

Admin list endpoints accept `page`, `page_size`, `q` (code/title, and for
batches also memo and `batch_uid`), plus `kind` for gifts/tasks, `gift_id` for
activities and `is_active` for code batches. Gifts, tasks and activities support
partial-success batch `enable`, `disable` and `delete`. Batch delete reports
`gift_in_use`/`task_in_use` per item.

Activity and code-batch write bodies take `gift_ids`; the legacy single `gift_id`
is accepted when `gift_ids` is absent. Responses expose `gift_ids` and `gifts`,
with `gift` retained as the first item for compatibility.

## Error codes

| Code | Status | Meaning |
|---|---|---|
| `invalid_config` | 400 | Gift payload, limit, window or driver parameters are invalid |
| `invalid_condition` | 400 | A condition driver rejected its references or evaluation |
| `invalid_model` | 400 | A referenced model does not exist |
| `marketing_code_conflict` | 409 | A generated code collided; retry |
| `marketing_not_found` | 404 | A storage lookup failed |
| `reward_activity_not_found` | 404 | Activity does not exist |
| `reward_activity_disabled` | 409 | Activity is disabled or deleted |
| `reward_activity_not_started` | 409 | The window has not started |
| `reward_activity_ended` | 409 | The window has ended |
| `gift_not_found` | 404 | Gift does not exist |
| `gift_disabled` | 409 | Gift is disabled or deleted |
| `gift_in_use` | 409 | Gift is referenced by a live activity or a code batch |
| `task_in_use` | 409 | Task is referenced by an activity |
| `gift_kind_unsupported` | 422 | Subscription gifts are not implemented |
| `reward_task_not_met` | 422 | One or more tasks did not pass; `failed_tasks` lists them |
| `reward_already_claimed` | 409 | The user already claimed this activity/code |
| `reward_daily_limit_reached` | 409 | Daily claim limit reached |
| `reward_per_user_limit_reached` | 409 | Lifetime per-user limit reached |
| `reward_total_limit_reached` | 409 | Global claim limit reached |
| `redeem_invalid` | 404 | Unknown or malformed gift code |
| `redeem_inactive` | 409 | Code or batch is inactive |
| `redeem_expired` | 409 | Code has expired |
| `redeem_used` | 409 | Code reached its use count |
| `binding_token_missing` | 404 | No GitHub binding token is stored |
| `binding_token_unreadable` | 500 | The stored token cannot be decrypted |
| `quota_card_not_found` | 404 | Card does not exist or belongs to another user |
| `oauth_binding_reauth_required` | 409 | The bound third-party token is missing, revoked or unreadable after a refresh attempt; re-authorize |
| `reward_star_check_failed` | 502 | GitHub star check is temporarily unavailable; retry |

## Validation and idempotency

Admin validation runs before any write:

- A gift must match its kind's payload exactly; `valid_days` must be `>= 0`; a
  token gift needs at least one model and every referenced model must exist.
- An activity needs a non-empty title, a valid window, `daily_limit >= 0` or
  null, positive-or-null `per_user_limit`/`total_limit`, one or more live enabled
  gifts and at least one live enabled task.
- A task's driver must exist, parse the parameters and pass reference checks
  (`provider_bound` needs a configured provider, `credential_verified` needs an
  existing instance, `token_usage` needs a known model, and so on).

The claim, issue and fulfillment share one `BEGIN IMMEDIATE` transaction. The
gift issue has exactly one source (`activity_claim_id` XOR `code_claim_id`,
enforced by a CHECK and unique columns). Balance crediting is idempotent by
`gift:<issue_id>`; card issuance is idempotent because the issue row is claimed
once. Card consumption is idempotent by `request_id`, clamps the consumed tokens
to the remaining balance, and a conditional update prevents over-consumption.
