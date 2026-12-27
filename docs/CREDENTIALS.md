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

## Per-credential limits

Each credential owned by a provider instance may set `max_concurrency`, `rpm`
and `tpm` (0 = unlimited). They are enforced inside the provider instance:
concurrency uses a request-scoped permit released when the upstream response
stream ends or the request is cancelled; RPM uses a 60-second sliding window;
TPM counts actual usage reported by completed upstream calls in a 60-second
window. Limits are scheduling details of the provider instance and are never
exposed to platform models or used to reorder platform routes.

## Lifecycle

Credentials have one durable switch: `is_active`. Disabling is immediate and
manual; enabling validates the credential first. There is no persisted
`cooling`/`open` health state, no automatic retirement and no cooldown sweep.

On an upstream failure, the current request classifies the failure and fails
over to the next candidate when the responsibility rule allows it. A success
resets nothing across requests. Administrators can inspect recent failures by
querying immutable call records and validation evidence; a credential is never
auto-retired from a transient failure. Account blocks are explicit rows with an
optional deadline, checked on read.

Credential order is an explicit per-provider policy
(`channels.credential_policy`: `rotate`, `ordered` or `weighted`) over the
`channel_credentials.priority` / `weight` / `position` columns. Update the policy
via `PATCH /admin/provider-instances/{id}` and the three scheduling fields via
`PATCH /admin/provider-credentials/{id}`. The ordering rules and retired-kind
folding are defined in `ROUTING.md`.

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
