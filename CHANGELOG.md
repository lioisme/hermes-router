# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

- Candidate refusals are now a typed two-kind contract (`Busy` and
  `Requirements`) at the upstream-model boundary. Both advance to the next
  route candidate without waiting, cooldown, health memory or repeated attempts;
  all-refused plans return `503 no_available_upstream`. Passive routing no
  longer waits on per-model capacity queues or reprocesses cooled-down legs.
- Guardrails are strictly provider-instance scoped and evaluated per candidate
  at the input and buffered-output stages. A hit is a `Requirements` refusal by
  that upstream model, not a pre-route rejection of the caller. Legacy global
  security-fence settings, migration re-binding and the pre-route refusal
  response are removed.
- Added schema 40 `guardrail_events` append-only audit metadata and admin list,
  detail and request-replay APIs with a console replay view. Logs never store
  prompt/response text, tool arguments or secrets.
- Pirten explicitly refuses image/file attachments across ingress protocols
  while retaining the 20-round floor, real tool evidence, 100-round/100-call
  outbound ceilings and always-on context compression.
- List pages share a single pager state/refetch wiring, show skeletons until
  first load settles, and consume SSE refreshes silently without loading
  overlays or error toasts. Model catalog cards place copy beside the model name
  and status in the former action slot.

## [0.0.4] - 2026-12-23

- The console supports account-password credential material (username/email plus password) for drivers that declare `account_password`: the user and admin credential forms submit the JSON material with `account_key`.
- The 35→36 migration now enforces uniqueness of `wallet_transactions.ref_id`
  only for new `gift:{issue_id}` redeem anchors. Historical redeem rows used
  the shared gift-code id as their anchor (multiple users can redeem the same
  code), so those append-only rows are preserved and no longer block upgrades.
- Provider egress proxies now accept standard VLESS links: in-process loopback
  SOCKS5 bridge, `security=none|tls`, `type=tcp|raw|ws`, REALITY (X25519
  hybrid X25519MLKEM768 ephemeral key, HKDF AuthKey, HMAC-signed temporary
  certificate) and
  `flow=xtls-rprx-vision` with Vision padding plus the TLS 1.3 splice (`Direct`)
  switch. Unsupported flows, security/transport combinations and `pqv` fail
  closed with `proxy_unsupported`; malformed links fail with
  `proxy_misconfigured`. Proxy URLs stay sealed in
  `provider_instances.proxy_url_cipher`.
- Provider egress proxies are sealed into `provider_instances.proxy_url_cipher`
  (AAD bound to the instance row) with a masked `proxy_url_hint`; `config` no
  longer stores `proxy_url` and `migrate` seals legacy values during 37→38
  (schema 37 → 38).
- Routing policies are now columns of the rows that use them: platform models
  carry `routing_policy` (`ordered` | `weighted`) and providers carry
  `credential_policy` (`rotate` | `ordered` | `weighted`). The mixed
  `routing_policies` registry and its binding endpoints are retired; legacy kinds
  fold onto the nearest surviving policy during the one-time upgrade. Routes gain
  an explicit `position`, credentials gain `priority`/`weight`/`position`, and
  `migrate` upgrades 35→36→37 in one transaction (schema 36 → 37).
- GitHub binding tokens now persist the complete token snapshot (access,
  refresh, expiry, granted scope and provider account). Expired access tokens
  are refreshed transparently; a 401 or decryption failure no longer deletes the
  only stored row (schema 34 → 35).
- Usage trend charts bind series to model keys on both the portal and console,
  reject unsupported `group_by` values instead of silently falling back to the
  single-series view, and mark unattributed/empty model buckets as “other”.
- Provider drivers own fingerprint/private wire and self-managed transports;
  core protocol crates carry only public dialects, and driver dependency gates
  require `TransportProfile.custom_egress` before allowing self-built TLS or
  listeners.
- SQLite execution helpers moved from `hermes-core-data` into the host
  `hermes-router-db` adapter; the core crate is dialect-neutral and the boundary
  gate is a ratchet that forbids new SQLite coupling. PostgreSQL is recognized as
  a DSN but the backend is not enabled in this build.
- **Breaking:** task verification errors are no longer flattened. Claiming a
  `github_star` task now returns `409 oauth_binding_reauth_required` when the
  GitHub authorization is missing/expired and `502 reward_star_check_failed`
  when GitHub is unreachable; an unstarred repo returns
  `422 reward_task_not_met`. The console offers the OAuth binding flow (with the
  current password when the account has one) instead of starting a login.
- **Breaking:** archive triggers compare pending row counts, not
  `COUNT(*) - max_id`; the automatic worker and the manual run share the same
  `system_settings` low-water/batch values, and all seven archive keys are
  writable through `PATCH /admin/settings`. `archive_runs` now persists the
  SHA-256 checksum, the `call_matches` companion path and failed runs (schema
  32 → 33). New endpoints list, download and batch-delete cold files.
- The rewards center uses standard cards: activity requirements are rendered
  inline and the "popup" badge and requirement dialog are retired.
- Sessions use the standard table plus batch selection (revoke/delete).
- The user analytics tab shows its skeleton during chunk load, prefetches the
  mail-domain distribution in parallel and left-aligns the time filter.
- The provider driver catalog is a shared, short-lived cache; the console warns
  when existing instances reference drivers that the running binary does not
  link. New bundles appear without a hard refresh.
- Terminology: gift code displays as 兑换码 (Gift code), activities use 活动,
  task conditions use 任务条件, gifts use 礼品; provider-side "厂商" and
  standalone "实例" are retired from user-facing strings.
- **Breaking:** marketing and redemption are now one surface with four
  abstractions: gifts (balance / tokens / subscription-reserved), tasks,
  activities and gift-code batches. Reward items, gates, drops and the separate
  redeem-code page are retired; existing reward and code rows are migrated by
  `hermes-router migrate` (schema 30 → 31). Gifts are fulfilled as wallet credit
  or quota cards, code batches carry gift, quantity and expiry.
- **Breaking:** every login now creates a `user_sessions` row (schema 31 → 32).
  Access and refresh JWTs carry `sid`; refresh rotates its `jti`; logout revokes
  the current session; users can list, batch-revoke and delete sessions at
  `/sessions`. Tokens issued before the upgrade are rejected; users sign in once
  again.
- A successful upstream response now counts as a validation pass: the credential
  validation time is the last successful call (second granularity), including
  explicit validation and enable paths.
- The debug console no longer sends a 1024-token output cap by default; it
  surfaces `finish_reason=length` with a continue action, shows explicit empty
  responses instead of `…`, edits messages back in the composer and fills the
  viewport height.
- All data filters use the provider-style searchable single-select
  (`FilterSelect`); `filter_uniformity.mjs` enforces the rule.
- The `blian_` model prefix is classified as its underlying vendor.

- HTTP responsibility is now one core decision (`user` / `upstream` / `gateway`):
  user errors such as context length, max tokens, unsupported reasoning effort
  or parameters terminate without rematch and are never billed; upstream errors
  may rematch; a client abort after the upstream response is established bills
  the delivered usage and credits the producer. Status-code interpretation is
  banned outside the core classifier.
- Provider instances accept `gateway_default`, driver `built_in`, `custom` and
  `passthrough` UA strategies, with a single resolver used by both credential
  validation and inference; the new-instance default is Hermes-Core UA, and a
  `Locked` driver disables the selector. Fixes the credential-validation 401
  reported in issue #15.
- Rewards: claim-time gates (GitHub Star) stay clickable without a usable
  binding token and return an actionable 409 at claim; GitHub 403/429 no longer
  destroy the binding token (only 401 re-authorizes). Drop cards expose the same
  re-authorization action as task cards.
- One list skeleton (`TablePanelSkeleton`) with explicit `gap`, `divide-y` rows,
  `h-9`/`h-12` row heights, `h-10` header and `mt-4` pager; `StackTable` no
  longer owns a second skeleton. Enforced by `skeleton_standard.mjs`.
- Credential management filters by username, email or UUID with the same input
  and placeholder as user management.
- One user-facing name per object: provider / 提供商, payment provider /
  支付提供商, credential / 凭证; source comments and public docs no longer use
  “供应商”, “服务商”, “支付通道” or “上游通道”. Enforced by `term_drift.mjs`.
- Unified credential and upstream-model lifecycle: one persisted
  `active/cooling/disabled` state per credential and per physical model, linear
  `N/2N/3N` cooling that escalates to a breaker, `Retry-After` awareness, and a
  model-level breaker that no longer cools the whole channel for one missing
  model. Enabling a credential validates it first; all-disabled pools fail
  closed instead of issuing an anonymous upstream call. Health is visible and
  resettable from the console.
- Marketing: task/drop-wide and per-user lifetime claim limits, gate
  descriptions that explain how to qualify, an `invited` gate kind, all
  rewards rendered (not just the first), and row-level status switches.
- Admin user list sorts by username or balance in both directions.
- Schema 25 adds the unified health state and marketing limit/gate-note
  columns.
- Settlement is decoupled from call writes: the request writes one durable
  `settlement_outbox` intent, and an economy worker posts wallet/ledger rows in
  its own transaction (retry, dead-letter, admin replay).
- Schema 24 adds cold-archive manifest/watermarks. Settled call logs are
  exported to NDJSON.gz and trimmed by hot row count; rollups keep history.
- Configurable TTL release for audit, marketing and operational data.
- Invite-only registration: `invite_required` (default off) blocks password
  signup without a code and refuses third-party auto-signup.
- Peak daily requests KPI; the theoretical GZIP savings metric was removed.
- Log destination modes (stdout/file/both), configurable rotation retention,
  and semantic security audit for password, email, API key, session and invite
  operations.

## [0.0.3] - 2026-12-17

- **Repository layout:** the public vendor drivers moved to the new
  `hermes-driver` repository. This repository keeps `openai`, `anthropic`,
  `gemini`, `deepseek` and the generic `custom` driver, and links the public
  bundle through `hermes-driver-bundle`. Reverse-engineered private drivers are
  no longer part of the public tree.
- **Driver protocol:** the content driver now terminates its stream with
  `data: [DONE]`, keeps deltas carried by the terminal frame, maps upstream
  finish reasons, emits reasoning and content from the same frame, honours
  `tool_choice: "none"`, reports `finish_reason: "tool_calls"`, exposes
  `reasoning_content` on non-stream responses, echoes the client model name and
  emits the `include_usage` chunk.
- **Console:** overlong values use the shared truncation component and expose
  the full value; switch columns are labelled "status" and sit last; gift issues
  show the gift name instead of an internal number, and claim/withdrawal rows
  show usernames instead of internal user ids.
- **CI:** `Tag on main` tags the exact commit whose CI run succeeded; GHCR
  publishing authenticates with the release PAT so the package linked to the old
  private repository can be updated; the p01 perf seed tolerates rows created by
  a previous retry.

## [0.0.2] - 2026-12-13

See GitHub release notes.

## [0.0.1] - 2026-12-07

Initial public release.

- Self-hosted, OpenAI-compatible multi-provider AI gateway shipped as a single
  Rust binary with the web console embedded.
- 12 first-party drivers (14 registered names): agnes, anthropic, custom,
  deepseek, gemini, minimaxi, moonshot, ollama, openai, opencode, openrouter and
  zai; four ingress protocols (OpenAI Chat Completions, OpenAI Responses,
  Anthropic Messages, Gemini).
- Wallet billing in micro-USD, top-ups, redeem codes, withdrawals, invites and
  reward campaigns; routing policies, credential health and per-user API keys.
- Eight binary release targets (Linux / Windows / macOS / Android × amd64 /
  arm64), two Magisk modules, and multi-arch Docker images.
- AGPL-3.0-only licensing with corresponding source at the project repository.
