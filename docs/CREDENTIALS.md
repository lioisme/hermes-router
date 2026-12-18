# Credentials

Credentials are the most sensitive data the gateway stores. This document
describes the classes, encryption rules, lifecycle and permissions.

## Credential classes

| Class | Stored in | Examples |
|---|---|---|
| Channel credential | `channel_credentials` | Upstream credential material: OAuth access/refresh tokens, account identifiers, pasted keys or cookies |
| Provider credential | `provider_credentials` | User-submitted upstream credential for a provider instance |
| Payment secret | `payment_providers` | PSP key, PID, callback secret |
| Mail secret | `mail_senders` | SMTP password or token |
| Identity OAuth secret | `oauth_providers` | Client id/secret for GitHub, GitLab, Google, Telegram or generic OIDC |
| User binding token | `oauth_binding_tokens` | Reversible user-delegated GitHub access/refresh token, expiry and granted scope; evidence for star rewards |
| Gift code ciphertext | `gift_codes` | Encrypted code payload for administrator reveal |
| Master key | `hermes-router.secret` | AES-256-GCM key |
| JWT key | `hermes-router.jwt-secret` | HS256 signing key |

## Encryption

- Ciphertexts use AES-256-GCM with a random nonce.
- The master key is 32 bytes, stored as hex in `hermes-router.secret` with mode
  `0600`, next to the database. It can also be supplied through
  `HERMES_ROUTER_CHANNEL_SECRET`.
- Each ciphertext is bound to an associated-data domain (for example
  `hermes-router:credential:{id}`), so a ciphertext moved to another row does not
  decrypt.
- The master key is never returned by an API and never written to logs.
- `POST /api/v1/admin/rotate-secret` re-encrypts ciphertexts under a new master
  key. It is restricted to the initial administrator. Keep a backup of the old
  key until rotation completes. The rotation covers both ciphertext columns of
  `oauth_binding_tokens` (access and refresh); missing the refresh column would
  silently turn a working binding into a forced re-authorization at expiry.
- A binding token is never deleted automatically when a provider returns 401 or
  when decryption fails. Only an explicit unbind (or account deletion) removes
  the row; keeping it lets an operator restore the correct master key or backup.
- JWT rotation accepts `JWT_SECRET_OLD` so existing tokens verify until they
  expire.

## Field-level policy

`DriverManifest.credential_schema` declares which fields belong to a credential.
Fields are treated as secret by default unless the manifest marks them as
non-secret metadata.

- Secret values are write-only on normal read paths.
- A dedicated `reveal` endpoint returns a secret to an authorized caller and
  records the access.
- List and detail responses return a hint (last characters) or a masked value,
  never the full secret.
- Logs, error messages and debug captures redact credential fields. Do not add
  a code path that formats a credential struct with `Debug` into a log line.
- The frontend uses a single secret-input component with a controlled reveal
  affordance; it does not copy secrets into local storage.

## Lifecycle

Provider and channel credentials have one persisted health state:

| State | Meaning |
|---|---|
| `active` | Serving |
| `cooling` | Temporarily skipped until `cooldown_until` (TTL); auto-recovers |
| `open` | Circuit open (TTL), after repeated 429s or billing exhaustion; auto-recovers |
| `retired` | Permanently skipped until an operator resets/re-validates it |

The health row is the single effective state. Manual disable means `retired`;
manual enable performs a real validation and resets the row to `active` on
success. `channel_credentials.is_active` is kept as a compatibility mirror and
must not create a fifth state.

Batch disable and batch enable use the same state machine as the single-row
PATCH: disable writes `retired(manual)`, enable validates each credential and
resets health on success. A batch path must never leave `is_active=0` while the
health row still says `active` or `cooling`.

### Failure matrix

The classification is semantic, not a binary success/failure flag. The same
HTTP status can produce different actions depending on the `FailureClass`.

| Upstream signal | Class | Responsible entity | Action |
|---|---|---|---|
| 401 / 403 / `invalid_api_key` | Credential | Credential | `retired` (`auth_rejected`) |
| 402 / `insufficient_quota` / balance exhausted | Billing | Account or credential | `open` (`billing_exhausted`); repeated opens retire |
| 429 rate limit | Quota | Credential / account | `cooling`; `Retry-After` is honored; repeated cooling escalates to `open` |
| 404 / 400 model missing or unsupported | ModelUnavailable | Route (platform model ↔ upstream model) | `virtual_model_route_health` cooling; the credential and channel are untouched |
| 408 / 504 / 524 / transport | Transport | Endpoint | Endpoint-level circuit (process-local) |
| 500 / 502 / 503 / 529 / overloaded | UpstreamServerError / Capacity | Channel or endpoint | Channel/endpoint-level circuit; the credential is untouched |
| 400 / 413 / 415 / 422 / unsupported parameter | InvalidPayload / UnsupportedParam | Client request | No health write; the error is returned to the caller |
| 2xx empty body | — | — | Rematch; no health write |
| 3xx / unreadable envelope / parse | Parse / EnvelopeUnrecognized | Endpoint | Endpoint-level circuit |

A successful call is also a health check: it resets `failure_streak`,
`cooldown_count` and `state` to `active` for the credential/model. Steady-state
successes are throttled so the hot path does not write the health table on every
call. The same success writes `provider_credentials.validated_at` (second
granularity, monotonic), so `validated_at` means **the last successful call**,
not merely the last manual test. Explicit validation and enable-through-validate
also count. The marketing `credential_verified` task passes for a submitted
credential once `validated_at` is set.

### Cooling and escalation

- Cooling growth is linear by default: `N`, `2N`, `3N`, … until the configured
  `resilience_max_cooldowns` (default 5) is reached. The next episode becomes
  `open` instead of another cooling.
- Repeated `open` episodes retire the entity. A success or explicit reset
  clears both counters.
- `resilience_backoff_growth = exponential` keeps the legacy `N, 2N, 4N, …`
  behavior.
- Duration = `max(cooldown_floor_secs, Retry-After) × count`, capped by
  `resilience_backoff_cap_secs`; `open` uses the same ladder at the
  `max_cooldowns` step.
- Cooling/open expiry is evaluated on read; a maintenance sweep also
  normalizes expired rows to `active` while preserving the counters.
- `retired` is never auto-recovered. An operator must validate and re-enable
  the credential (or reset the route) explicitly.

### Validation on submit and enable

- Submitting a provider credential performs a real `driver.validate` call before
  the row is stored.
- Enabling a credential (`PATCH is_active=true`) also performs a real
  `driver.validate`; a failure returns 422 `credential_validation_failed` and
  the credential stays disabled.
- The validation endpoint (`POST .../validate`) resets the health counters on
  success. This is one of the explicit recovery paths for a disabled
  credential.
- Any successful upstream call also records `validated_at`; a manual test is not
  required for the marketing `credential_verified` task to pass.
- Batch enable validates each target with bounded concurrency and reports
  per-item results; failed items stay disabled.

### Fail-closed rule

When a channel has credential rows but every row is disabled, the gateway
returns 503 `credential_unavailable`. It never treats the empty candidate set as
an anonymous channel. If every remaining candidate is merely cooling, the
gateway keeps the documented fail-open behavior and attempts one of them.

Upstream account blocks (`upstream_account_blocks`) add an account-level
disable window for shared upstream accounts. They are persisted separately and
survive restarts.


## Permissions

| Role | Capabilities |
|---|---|
| User | Create and manage own provider instances, submit own credentials, reveal own credentials, view own usage |
| `super_admin` | Full admin surface, including credentials; master-key rotation still requires the initial admin |
| `finance_admin` / `finance_operator` | Accepted by `AdminContext` for all `/api/v1/admin/*` routes; financial write points additionally require `FinanceContext` |
| Initial admin | The first registered user; may rotate the master key |

Admin routes require an admin JWT. User API keys grant access only to `/v1/*`
inference and usage routes, never to `/api/v1/admin/*`.

Ownership rules:

- A provider credential belongs to its submitter. Another user cannot list,
  reveal, modify or delete it.
- A provider instance is owned by its creator. Admin routes can inspect
  instances, but user-facing responses never expose the platform-side config or
  another user's credential fields.
- URL, website and TLS fields are validated before storage; an unsupported
  proxy or TLS-verify setting is rejected explicitly.

## What never to do

- Do not commit `hermes-router.secret`, `hermes-router.jwt-secret`, `.env`,
  `*.secret`, database files or certificate private keys.
- Do not put credentials in issue reports, screenshots, logs or documentation.
- Do not copy ciphertext between rows; the associated-data domain will reject
  it.
- Do not restore a database without its matching master key.
