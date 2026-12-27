<div align="center">

<img src="icon.svg" alt="Hermes Router" width="96" />

# Hermes Router

**A self-hosted, OpenAI-compatible multi-provider AI gateway — one Rust binary.**

[![GitHub](https://img.shields.io/badge/GitHub-lioisme%2Fhermes--router-181717?style=flat&logo=github&logoColor=white)](https://github.com/lioisme/hermes-router)
[![Release](https://img.shields.io/badge/release-v0.0.4-2ea44f?style=flat)](https://github.com/lioisme/hermes-router/releases)
[![Docker](https://img.shields.io/badge/docker-ghcr.io-2496ed?style=flat&logo=docker&logoColor=white)](https://github.com/lioisme/hermes-router/pkgs/container/hermes-router)
[![License: AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-2ea44f?style=flat&logo=opensourceinitiative&logoColor=white)](#license)
[![Website](https://img.shields.io/badge/website-hermesrouter.org-0b7285?style=flat)](https://hermesrouter.org)

[![QQ Group](https://img.shields.io/badge/QQ-469178665-12B7F5?style=flat&logo=tencentqq&logoColor=white)](https://qm.qq.com/q/4nVsqngg1y)
[![Telegram](https://img.shields.io/badge/Telegram-Join-26A5E4?style=flat&logo=telegram&logoColor=white)](https://t.me/+yLS1NDNlAbVmMThl)

[English](README.md) | [简体中文](README.zh-CN.md) | [日本語](README.ja.md) | [한국어](README.ko.md) | [Português](README.pt.md)

</div>

> **Name notice** — Hermes Router is an independent self-hosted AI gateway. It is
> **not affiliated with, endorsed by, or connected to Hermes Agent** or any other
> product or project that uses the name “Hermes”. The shared name is coincidental.

## Why Hermes Router

AI providers ship incompatible APIs, quotas and billing models. Hermes Router puts
**one OpenAI-compatible endpoint** in front of them — with metered wallet billing,
per-user keys, routing policies and a web console — while shipping as a **single
Rust binary** with the console embedded.

- **One binary** — Rust + rustls + bundled SQLite. Linux builds are static musl;
  Android builds ship `libc++_shared.so`. Runs on Linux, Windows, macOS and
  Android, including a Magisk module.
- **Transparent proxying** — unknown request parameters (reasoning controls,
  provider-private options, `top_k`, …) pass through; same-protocol bodies are
  relayed without re-encoding.
- **Request-final billing** — every inference call checks balance, routes to an
  upstream, meters the response, and commits the call fact, wallet movement and
  quota consumption in one short transaction. In-flight exposure uses a
  request-scoped in-memory reservation (released with the request); there is no
  persisted hold table, outbox or background settlement worker.
- **Built for operators** — `/metrics`, structured logs with request IDs,
  runtime settings, SQLite single-writer safety and an offline schema migration
  command for existing installations.

## Screenshots

| Usage overview | Billing |
|---|---|
| ![Usage overview](docs/assets/usage.png) | ![Billing](docs/assets/billing.png) |

| Market observation |
|---|
| ![Market observation](docs/assets/rankings.png) |

## Features

- **5 first-party drivers** — anthropic, custom, deepseek, gemini and openai.
  Four ingress protocol adapters: OpenAI Chat Completions, OpenAI Responses,
  Anthropic Messages and Gemini. The `custom` driver connects any other
  OpenAI-compatible or Anthropic/Gemini endpoint. The public `hermes-driver`
  bundle adds 17 vendor drivers (AgentRouter, Agnes, AMD, B.AI,
  Index-Translate, Cloudflare Workers AI, MiniMax, ModelScope,
  Moonshot, MOSS, NVIDIA NIM, Ollama, OpenCode, OpenRouter, SenseNova, Xiaomi
  and Z.AI), so one binary still serves every provider.
- **Models & routing** — platform models route to upstream models across
  providers with two routing policies (`ordered`, `weighted`); providers choose
  a credential policy (`rotate`, `ordered`, `weighted`) with priority, weight
  and position scheduling.
- **Provider egress** — HTTP(S), SOCKS5/SOCKS5H or `vless://` (TCP destinations,
  RAW/TCP or WebSocket). REALITY needs `sni` and `pbk`; no `pqv`. Vision requires
  RAW/TCP with TLS 1.3 or REALITY. Proxy URLs are sealed; lists show a masked hint.
- **Guardrail policies** — reusable risk-category policies with severity
  levels, built-in policies and per-provider policy selection; input checks
  before any upstream call. Requests route only by explicit platform-model
  route order, with request-scoped failover.
- **Request-scoped failover** — a failed attempt advances to the next candidate
  within the same request when the failure responsibility allows; classified
  failures feed bounded process-local cooldown state (cleared on restart and
  resettable by an administrator). Administrators control durable availability
  with the credential enabled switch.
- **Per-user API keys** — `sk-…` keys with enable/disable/delete, self-service
  reveal and a configurable key-count limit.
- **Usage & billing analytics** — call logs, summaries, daily and timeseries
  reports, timezone-aware, per-key attribution, cached-token accounting.
- **Wallet economy** — micro-USD balance, top-ups through payment providers,
  gift codes, withdrawals, invites and activities.
- **Revocable sessions** — JWT access + refresh tokens validated against the database
  on every request without a cross-request cache; sessions are revocable rows and
  force-logout bumps `token_version` (all sessions revoked).
- **Web console** — Vue 3 + shadcn-vue, light/dark, five locales, embedded in the
  binary. Admin surfaces cover providers, models, routing, usage, payments,
  mail, announcements, OAuth and identification rules.

## Install

### Docker (recommended)

```bash
docker volume create hermes-router-data
# One-time database creation (the server never auto-migrates):
docker run --rm -v hermes-router-data:/data ghcr.io/lioisme/hermes-router:latest migrate
docker run -d --name hermes-router \
  -p 127.0.0.1:2017:2017 -v hermes-router-data:/data \
  ghcr.io/lioisme/hermes-router:latest
```

No environment variables are required. The master key and JWT key are generated
automatically inside the data volume; the database must be created once with the
`migrate` command before the first start. Multi-arch: `linux/amd64` and
`linux/arm64`.

### Release binaries

Download the archive for your platform from
[Releases](https://github.com/lioisme/hermes-router/releases). Eight targets are
published: Linux / Windows / macOS / Android × amd64 / arm64. Linux builds are
static musl binaries.

```bash
tar xzf hermes-router-server-linux-amd64.tar.gz
cd hermes-router-server-linux-amd64
./hermes-router migrate
./hermes-router --bind 127.0.0.1 --port 2017
```

Android archives ship `libc++_shared.so`; run
`LD_LIBRARY_PATH=. ./hermes-router migrate && LD_LIBRARY_PATH=. ./hermes-router --port 2017` there.

### Magisk module (Android)

Flash `hermes-router-magisk-arm64-v8a.zip` (or `x86_64`) in the Magisk app and
reboot. The gateway starts on boot and logs to
`/data/adb/hermes-router/server.log`; optional settings live in
`/data/adb/hermes-router/config.env` (created on first boot with working
defaults). Run `/data/adb/modules/hermes-router/verify.sh` after boot to check
`/ready` and print the log tail.

### Build from source

> Build the frontend **before** any Cargo command: the console is embedded at
> compile time and the build fails without it.
>
> Keep `hermes-router`, `hermes-core`, `hermes-driver` and `hermes-web` as
> sibling directories. All three cross-repo revisions are pinned in `.github/`.

```bash
git clone https://github.com/lioisme/hermes-router.git hermes-router
git clone https://github.com/lioisme/hermes-core.git hermes-core
git clone https://github.com/lioisme/hermes-driver.git hermes-driver
git clone https://github.com/lioisme/hermes-web.git hermes-web
cd hermes-router
git -C ../hermes-core checkout --detach "$(tr -d '\r\n' < .github/hermes-core-revision)"
git -C ../hermes-driver checkout --detach "$(tr -d '\r\n' < .github/hermes-driver-revision)"
git -C ../hermes-web checkout --detach "$(tr -d '\r\n' < .github/hermes-web-revision)"
(cd ../hermes-web && npm ci && npm run build) && node scripts/webui_sync.mjs
cargo build --release -p hermes-router-server
# binary: target/release/hermes-router
```

## Quick start

```bash
./hermes-router migrate --db hermes-router.db   # one-time database creation
./hermes-router --db hermes-router.db --bind 127.0.0.1  # http://127.0.0.1:2017
```

Use `/health` for liveness. Before accepting traffic, require HTTP success and JSON `ready: true` from `/ready`. Inference uses `/v1` and `/v1beta`; account and admin APIs use `/api/v1` and `/api/v1/admin`.

The server never creates or migrates the database at runtime; run `migrate`
once (and after schema upgrades). Register the first account in the browser —
the first registered user becomes the administrator. Everything else (ports,
keys, sessions) has a working default; see `.env.example` only when you need to
override something.

Then open the console and create a **provider** (driver + base URL + credential), an
**upstream model**, a **platform model** with pricing, and credit the account
(wallet adjustment or a gift code). Create an `sk-…` key for the caller, then
call:

```bash
curl http://127.0.0.1:2017/v1/chat/completions \
  -H "Authorization: Bearer sk-…" \
  -H "Content-Type: application/json" \
  -d '{
    "model": "my-model",
    "messages": [{ "role": "user", "content": "Hello!" }]
  }'
```

## Configuration

Every key the server reads is documented in [`.env.example`](.env.example).
Precedence: CLI arguments > environment variables > config file > defaults.
The standalone binary accepts `--db`, `--config`, `--bind`, `--port`,
`--public-base-url`, `--console-base-url` and `--trusted-proxy`; `hermes-router migrate` performs the
one-shot schema migration for existing databases. See
[docs/CONFIGURATION.md](docs/CONFIGURATION.md) for the full reference.

Leave `VITE_API_BASE_URL` unset when embedding `hermes-web`. For a separate
0.0.4 build set one gateway origin. `HERMES_ROUTER_CORS_ALLOWED_ORIGINS` accepts
comma-separated exact console origins (600 s preflight); `HERMES_ROUTER_CONSOLE_BASE_URL`
controls OAuth and payment returns, not CORS.

**Development only:** ordered, comma-separated trusted origins of the same
deployment are probed anonymously via `/ready`. Users cannot change the address;
only safe reads may retry on failure, never writes. The development console adds
JWT-protected SSE list notifications, six routing governance tabs and a manual
card/table switch on `/models`.

## Project family

| Repository | Role |
|---|---|
| [hermes-router](https://github.com/lioisme/hermes-router) | Gateway host: application domains, API, console embedding, deployment. |
| [hermes-core](https://github.com/lioisme/hermes-core) | Reusable Rust infrastructure: routing, pricing, usage, protocol adapters and driver contracts. |
| [hermes-driver](https://github.com/lioisme/hermes-driver) | Public provider drivers: vendor integrations behind one bundle. |
| [hermes-web](https://github.com/lioisme/hermes-web) | Web console: Vue 3 application embedded by the gateway or hosted statically. |

## Documentation

- [Documentation index](docs/README.md)
- [Architecture](docs/ARCHITECTURE.md) · [Core boundary](docs/CORE_BOUNDARY.md)
- [API](docs/API.md) · [Configuration](docs/CONFIGURATION.md)
- [Drivers](docs/DRIVERS.md) · [Routing](docs/ROUTING.md) · [Billing](docs/BILLING.md)
- [Marketing](docs/MARKETING.md) · [Data](docs/DATA.md)
- [Credentials](docs/CREDENTIALS.md) · [Protocols](docs/PROTOCOLS.md)
- [Operations](docs/OPERATIONS.md) · [Development](docs/DEVELOPMENT.md)
- [Terminology](docs/TERMS.md)

Console UI and design docs live in the paired `hermes-web` repository.
- [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md) · [Security policy](SECURITY.md)

## Community

[![Website](https://img.shields.io/badge/website-hermesrouter.org-0b7285?style=flat)](https://hermesrouter.org)
[![Issues](https://img.shields.io/badge/issues-GitHub-181717?style=flat&logo=github&logoColor=white)](https://github.com/lioisme/hermes-router/issues)

## License

Licensed under the [GNU Affero General Public License v3.0 only](LICENSE)
(AGPL-3.0-only). Network users can obtain the corresponding source in the
[hermes-router](https://github.com/lioisme/hermes-router),
[hermes-core](https://github.com/lioisme/hermes-core) and
[hermes-driver](https://github.com/lioisme/hermes-driver) repositories.
