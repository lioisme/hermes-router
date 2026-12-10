# Security Policy

## Supported versions

| Version | Supported |
|---------|-----------|
| 0.0.x   | ✅        |

## Reporting a vulnerability

**Do not open a public issue for security vulnerabilities.**

Use [GitHub private vulnerability reporting](https://github.com/lioisme/hermes-router/security/advisories/new)
to submit a report. Please include:

- A description of the vulnerability and its impact
- Step-by-step reproduction (or a proof of concept)
- Affected versions / deployment modes

You can expect an initial response within 72 hours. We will credit reporters
in the release notes unless anonymity is requested.

## Security model notes

- Provider credentials, upstream OAuth flows, payment provider secrets, mail
  outbox payloads and redeem-code ciphertexts are stored encrypted
  (AES-256-GCM); the master key lives in `hermes-router.secret` next to the
  database — **back it up and never commit it**.
- Secrets must never be placed in code, docs, or issue reports. The repository
  runs an automated secret scan (gitleaks) in CI.
- `/admin/*` endpoints require an admin JWT; user API keys only grant access to
  `/v1/*` inference and usage endpoints.
- The gateway is designed for a single writer against one SQLite database.
  Running two processes or two containers against the same database is not
  supported and can corrupt state.
