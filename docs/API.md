# HTTP API

The gateway exposes an OpenAI-compatible inference surface at the root, a
versioned user/admin API under `/api/v1`, and a small public surface for health,
metrics and runtime configuration.

## Authentication

| Credential | Header / parameter | Applies to |
|---|---|---|
| User JWT | `Authorization: Bearer <jwt>` | `/api/v1/*`, `/v1/*` |
| API key | `Authorization: Bearer sk-…` | `/v1/*` inference, usage and catalog |
| Anthropic SDK key | `x-api-key: sk-…` | `/v1/messages` |
| Gemini SDK key | `x-goog-api-key: …` or `?key=…` | `/v1beta/*` |
| Admin JWT | `Authorization: Bearer <jwt>` | `/api/v1/admin/*` |
| Metrics token | `Authorization: Bearer …` or `x-metrics-token` | `/metrics` |

JWT validation checks the signature, user existence, `is_active`,
`token_version` and the session row named by the `sid` claim. Access and refresh
tokens carry `sid`; a revoked or expired `user_sessions` row rejects the token
immediately, and refresh rotation replaces the stored `jti`. `POST /auth/logout`
revokes the current session. API keys are hashed and looked up; they are accepted
on the gateway `/v1` surface and on usage/catalog routes that use `GatewayAuth`.
Admin routes require an admin role (`super_admin`, `finance_admin` or
`finance_operator`).

The first registered account becomes the initial administrator
(`is_admin=1`, `is_initial_admin=1`, `admin_role='super_admin'`). There is no
other admin-creation path.

## Inference surface

Registered in `rust/interface/api/src/lib.rs` (`INGRESS_LEGS`).

| Method | Path | Protocol / purpose |
|---|---|---|
| POST | `/v1/chat/completions` | OpenAI Chat Completions |
| POST | `/v1/responses` | OpenAI Responses |
| POST | `/v1/messages` | Anthropic Messages |
| POST | `/v1beta/models/{model}:generateContent` | Gemini |
| POST | `/v1beta/models/{model}:streamGenerateContent?alt=sse` | Gemini streaming |
| POST | `/v1/images/generations` | Image generation |
| POST | `/v1/images/edits` | Image editing |
| POST | `/v1/embeddings` | Embeddings |
| POST | `/v1/audio/speech` | Text to speech |
| POST | `/v1/audio/transcriptions` | Speech to text |
| POST | `/v1/audio/translations` | Speech translation |
| POST | `/v1/rerank` | Reranking |
| POST | `/v1/videos` | Create a video task |
| GET | `/v1/videos/{id}` | Query a video task |
| GET | `/v1/videos/{id}/content` | Fetch video content |
| GET | `/v1/models` | Model list (public when `models_public`) |
| POST | `/v1/messages/count_tokens` | Token counting, zero billing |
| GET | `/v1/balance` | Anthropic-shaped balance |
| GET | `/v1/dashboard/billing/subscription` | OpenAI dashboard compatibility |
| GET | `/v1/dashboard/billing/credit_grants` | OpenAI dashboard compatibility |
| GET | `/v1beta/dashboard/billing/subscription` | Gemini-facing compatibility |
| GET | `/v1beta/dashboard/billing/credit_grants` | Gemini-facing compatibility |

Unknown `/v1/*` paths return HTTP 404 with an OpenAI-shaped
`Unrecognized request URL` error. They do not fall back to the SPA.

Protocol switches live in settings (`protocol_enabled_<wire>`); a missing row
means enabled. Only the ingress-only protocols (`openai-images`, `openai-speech`,
`openai-videos`) have standalone switches. A disabled protocol returns 404
`protocol_disabled`.

Request bodies are capped at 8 MB on the inference surface regardless of the
configured default. The API surface defaults to 8 MB.

## User API (`/api/v1`)

Registered on the business router; most routes require a user JWT, usage and
catalog routes also accept API keys.

| Group | Routes |
|---|---|
| Usage | `GET /usage/logs`, `/usage/summary`, `/usage/timeseries`, `/usage/daily` (match traces are admin-only) |
| Rankings | `GET /analytics/rankings` (anonymous when `rankings_public` and `usage_analytics_public`) |
| API keys | `POST/GET /keys`, `POST /keys/batch`, `DELETE/PATCH /keys/{id}`, `GET /keys/{id}/reveal` |
| Provider instances | `GET /provider-instances`, `GET /provider-instances/{id}` (read-only; administration lives under `/admin/provider-instances`) |
| Provider credentials | `GET/POST /provider-instances/{id}/credentials`, `/provider-credentials`, batch, validate, reveal, metrics, balance, claim, captcha config; `/admin/provider-credentials/{id}` supports `PATCH` (including `priority`, `weight`, `position` scheduling fields) and `DELETE`; responses include `health` and scheduling fields; SMS credential acquisition accepts an optional `password` when the provider declares it |
| Upstream OAuth | `/provider-instances/{id}/oauth-providers`, `oauth/start`, `start-qr`, `start-sms`, `complete`; public callback at `/upstream-oauth/callback` and `/auth/callback` |
| Announcements | `GET /announcements`, `POST /read-all`, `POST /{uid}/view`, `POST /{uid}/read` |
| Marketing | `GET /rewards/activities`, `POST /rewards/activities/{id}/claim`, `GET /rewards/cards`, `GET /rewards/cards/{id}`, `GET /rewards/issues`, `POST /rewards/codes/redeem`, `POST /rewards/binding-token/reveal`; activity rows include the gift payload, task progress, limits, `popup` and `verification_required`; a claim rejection returns `failed_tasks` |
| Wallet | `GET /wallet`, `GET /wallet/transactions`, `GET/POST /wallet/withdrawals`, `GET /wallet/withdrawals/{id}` |
| Payments | `GET /payment/providers`, `GET/POST /payment/orders`, `GET /payment/orders/{topup_no}`, `POST /payment/orders/{topup_no}/cancel` |
| Invites | `GET /invites` |
| Catalog | `GET /catalog/models`, `GET /catalog/tags` (public when `models_public`) |
| Legal | `GET /public/legal/{kind}` (404 when not configured) |
| Identity extras | `GET /auth/me`, `GET /auth/me/auth-events` |
| List events | `GET /events/{calls,wallet,credentials}` (authenticated SSE invalidation stream) |

## Identity API (`/api/v1/auth`)

Public: `POST /register`, `/login`, `/refresh`; `GET /verify` (legacy stub);
`POST /email/verify`, `/resend-verification`, `/password/reset`,
`/password/reset/confirm`; `POST /email-otp/request`, `/email-otp/verify`
(passwordless email OTP); OAuth start/callback/directory.

Authenticated: `POST /logout` (revokes the current session, 204);
`POST /email/change`, `/email/change/confirm`; `PATCH /username`, `/password`;
OAuth link start, identity list, profile refresh and unlink; `GET /sessions`
lists the caller's sessions newest first with user agent, IP, timestamps,
`current`, `active` and `revoked_reason`; `POST /sessions/batch` revokes or
deletes up to 100 owned session ids with per-item results;
`POST /sessions/revoke-all` bumps `token_version`, revokes every row and returns
the new version and revoked count. A user keeps at most 100 session rows; the
oldest are dropped on login.

## Admin API (`/api/v1/admin`)

Admin routes are grouped by domain; every non-GET admin request is written to
`admin_events`, including failures (the response status is part of the detail).

| Domain | Representative routes |
|---|---|
| Channels | `/channels`, batch, `{id}` (including `credential_policy`), endpoints CRUD/batch, credentials CRUD/batch/reveal/balance (including `priority`/`weight`/`position`), test, models, cascade, probe, account-window reset |
| Upstream models | `/physical-models` CRUD/batch/cascade; `/instance-models` CRUD/batch; `POST /provider-instances/{id}/catalog/cleanup` removes every local model absent upstream (referenced rows included; routes cascade, platform models remain) |
| Platform models | `/virtual-models` CRUD/batch (`routing_policy`), `{id}/routes` CRUD/batch, `{id}/routes/reorder` (full ordered `route_ids`), route health reset |
| Routing | `/routing-decisions`, `{request_id}`, `/error-rules` CRUD/reorder, `/error-registry`, `/account-blocks`, `/channels/{id}/account-window/reset` |
| Identification | `/client-whitelist`, `/model-vendor-rules`, `/email-domain-rules`, `/model-tags` |
| Catalog | `/model-sync/status`, metadata runs, task runs, catalog models/sources/import/snapshots/overrides |
| Usage | `/usage/logs`, speed, sources, summary, timeseries, daily; match traces are admin-only |
| Debug | `/debug/status`, `/settings`, `/captures`, `/captures/{request_id}`, cleanup |
| Economy | `/archive`, `/archive/run`, `/archive/runs` (paged manifest), `/archive/runs/{id}/download`, `/archive/runs/batch` (`op:"delete"`) |
| Users | `/users` CRUD/batch/analytics/by-username/password/auth-events/status/revoke-sessions; list accepts `sort=username|balance` and `order=asc|desc` |
| Settings | `GET/PATCH /settings` |
| Mail | sender pool CRUD/batch/test, outbox, template sets/templates/bindings/subjects/preview |
| Commerce | user wallets and adjustments, wallet ledger, withdrawal payout/reject, mint approvals |
| Marketing | `/admin/marketing/gifts`, `/tasks`, `/activities`, `/codes` CRUD plus `/batch` for gifts/tasks/activities; `/codes/{id}/items`, `/code-items/{id}/reveal`, `/code-items/{id}/claims`; `condition-drivers`, `model-options`, `claims`, `cards` ledgers |
| Invites | `GET /invite-relations` |
| OAuth | `/oauth-providers` CRUD/reveal/bindings |
| Payments | `/payment-drivers`, `/payment-providers` CRUD/reveal/probe, `/payment-orders` reconcile/settle-manual/cancel, `/payment-notify-attempts` |
| Operations | `POST /backup`, `POST /restore`, `POST /rotate-secret` (initial admin), `GET /audit-events` |
| Reserved names | `/reserved-groups`, `/reserved-names` |
| Provider instances | `/provider-instances` and credential/OAuth administration; `GET /provider-drivers` returns the runtime driver catalog plus `unlinked_drivers` (instance rows whose driver is not linked in this binary); writes accept `config.proxy_url` (sealed, see CONFIGURATION), `config.security_fence` (boolean, default off; per-instance opt-in; see DRIVERS), `credential_policy` (`rotate` | `ordered` | `weighted`) and `GET /provider-instances/{id}/proxy-url/reveal` returns the plaintext with an audit event |
| Guardrails | `/guardrail-policies` CRUD, duplicate; provider instances bind `guardrail_policy_ids` |
| Announcements | `/announcements` CRUD |
| List events | `GET /admin/events/{calls,wallet,credentials}` (SSE invalidation stream; `credentials` accepts `instance_uid`) |

### Deletion and ownership semantics

Provider instances, upstream models, route associations and credentials are
deleted freely. There is no `last_routable_leg` conflict: disabling or deleting
the final routable leg succeeds, and the platform model simply leaves
`/v1/models` until a leg is active again. Deleting an upstream model removes its
route associations and leaves the platform model intact; `call_logs` keeps the
historical rows with null snapshots. `POST .../catalog/cleanup` deletes every
local model that no longer exists upstream, referenced or not.

Credentials belong to a provider instance. `provider_credentials.instance_id`
must own the channel of `channel_credentials.channel_id`; the database trigger
rejects mismatches. Deleting a user retires that user's private credentials and
leaves public credentials in place with a null submitter.

## List events (SSE)

The user and admin API each expose `calls`, `wallet` and `credentials` list
streams. They require a user JWT (admin streams also require an admin role)
and accept an optional `instance_uid` only on the admin credentials stream.
The stream emits `event: ready` once after subscribing, followed by
`event: change` invalidations with an empty JSON object; data is never sent on
the stream and clients re-read their current filtered page. Heartbeat comments
keep idle connections alive. A revoked session, expired token, account change
or server shutdown closes the stream. Streams are passive notifications: no
event history or replay is retained. The admin credential instance filter
rejects unknown instance ids.

## Public surface

| Method | Path | Behavior |
|---|---|---|
| GET | `/health` | Static liveness plus version, embedded WebUI marker and active instance count |
| GET | `/ready` | Real database round-trip within 5 s; 503 on failure |
| GET | `/metrics` | Prometheus text; loopback allowed, otherwise token-protected |
| GET | `/metrics/heap` | Only with the `heap_profiling` feature |
| GET | `/manifest.webmanifest` | Generated at runtime from the brand settings |
| GET | `/robots.txt` | Runtime-generated |
| GET | `/sitemap.xml` | Runtime-generated |
| GET | `/api/v1/public/config` | Brand, switches, validation policy, ingress self-description |
| GET | `/api/v1/public/repo/stats` | Cached GitHub star proxy (60 s, fail-open) |
| GET/POST | `/payments/notify/{provider_id}` | Payment callback; signature verified before any write |

## Request conventions

- **Pagination**: `page` and `page_size` for offset pagination; some usage
  endpoints use time ranges and cursors. Responses include the current page and
  total where applicable. List endpoints that support ordering use a whitelisted
  `sort` plus `order=asc|desc`; unknown values are rejected with 400.
- **Batching**: admin and key routes accept `batch` bodies with `action` and
  `ids`; results are reported per item rather than failing the whole batch.
- **Idempotency**: payment order creation accepts `idempotency-key`; repeated
  keys return the existing order. Gift code redemption is one claim per user per
  code, wallet gift credit is keyed by the gift issue, and withdrawal requests
  are idempotent by their own identifiers.
- **Money**: ledger arithmetic and stored balances are integer micro-USD; wallet
  and amount API responses are USD decimal numbers converted at the boundary.
  Display formatting remains a frontend concern.
- **Time**: UTC seconds unless a field name says otherwise; usage queries accept
  timezone offsets for bucketing.
- **Errors**: a JSON envelope with a stable `code`, an HTTP status, a message
  and optional details. Upstream errors are attributed through the error
  registry before reaching the client.
- **Failure responsibility**: every upstream failure resolves to exactly one of
  `user`, `upstream` or `gateway`. User responsibility (context length, max
  tokens, content policy, unsupported parameter/feature, unsupported reasoning
  effort, 413/415) terminates without rematch and is never billed. Upstream
  responsibility (401/402/403/408/429, 5xx, transport, parse, envelope,
  capacity/model-unavailable) may rematch; failed attempts are never billed.
  Gateway responsibility (driver build/unsupported, admission/configuration)
  terminates. A successful response bills; a client abort after the upstream
  response is established bills the delivered usage. The core classifier is the
  only place that interprets status codes.
- **Request IDs**: every request gets an `x-request-id` response header; usage
  logs and admin decision views can be joined on it.
- **Call state**: usage rows expose a four-state `phase`: `requesting`,
  `queued`, `responding` or `completed`. `queued` appears only while the request
  is actually waiting for capacity; `completed` replaces the former `null` phase,
  and `status` still distinguishes success from error.

## Common error codes

| Code | Typical status | Meaning |
|---|---|---|
| `invalid_request` | 400 | Malformed body or unknown field |
| `invalid_api_key` | 401 | Missing or invalid API key |
| `model_not_found` | 404 | Model does not exist or is not visible |
| `insufficient_balance` | 402 | Wallet balance below the estimated cost |
| `protocol_disabled` | 404 | Protocol switch is off |
| `invalid_protocol` | 400 | Unknown protocol string |
| `protocol_not_supported_by_model` | 503 | The model has no usable leg for the protocol |
| `modality_unsupported` | 422 | The driver cannot represent the modality |
| `catalog_unsupported` | 409 | Driver has no live catalog endpoint |
| `credential_unavailable` | 503 | No usable upstream credential |
| `driver_unsupported` | 502 | The driver cannot represent the request |
| `idempotency_key_conflict` | 409 | Same key with a different request fingerprint |
| `upstream_*` | varies | Upstream failure attributed to the driver or upstream |
| `oauth_binding_reauth_required` | 409 | The bound third-party token is missing/invalid; sign in again |
| `reward_star_check_failed` | 502 | GitHub star check is temporarily unavailable (rate limit/network); retry later |
| `reward_task_not_met` | 422 | One or more activity tasks did not pass; `failed_tasks` lists progress |
| `gift_kind_unsupported` | 422 | Subscription gifts are reserved and not implemented |
| `redeem_invalid` / `redeem_inactive` / `redeem_expired` / `redeem_used` | 404 / 409 / 409 / 409 | Gift code is unknown, inactive, expired or used up |
| `db_busy` | 503 | SQLite write lock contention or database unavailable |

Some HTTP-level failures (for example 403 and 404) carry no stable `code`; treat
the HTTP status as authoritative when `code` is null. The full registry is
compiled from
`rust/interface/api/src/db/error_registry_seed.sql` and exposed to
administrators through `/api/v1/admin/error-registry`.
