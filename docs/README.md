# Documentation

Project home: https://hermesrouter.org

This directory contains the public documentation shipped with the project.
Internal task ledgers and audit artifacts are not part of the public tree.

## Architecture

| Document | Contents |
|---|---|
| [ARCHITECTURE.md](ARCHITECTURE.md) | Process model, crate map, domain ownership, persistence and startup sequence |
| [CORE_BOUNDARY.md](CORE_BOUNDARY.md) | Host / core split, contracts and dependency direction |
| [API.md](API.md) | HTTP surfaces, authentication, request conventions and error envelope |
| [PROTOCOLS.md](PROTOCOLS.md) | The four ingress protocols, conversion rules and modality coverage |

## Operating the gateway

| Document | Contents |
|---|---|
| [CONFIGURATION.md](CONFIGURATION.md) | CLI flags, environment keys, config file, defaults and key files |
| [DRIVERS.md](DRIVERS.md) | Driver contract, the 5 first-party drivers, the public bundle and how to add one |
| [ROUTING.md](ROUTING.md) | Platform models, routes, routing policies and credential scheduling |
| [BILLING.md](BILLING.md) | Pricing arithmetic, wallet, request-final settlement, top-ups and statements |
| [MARKETING.md](MARKETING.md) | Gifts, tasks, activities, gift codes, claims, fulfillment and quota cards |
| [CREDENTIALS.md](CREDENTIALS.md) | Credential classes, encryption, lifecycle, permissions and redaction |
| [OPERATIONS.md](OPERATIONS.md) | Deployment, migration, backup/restore, health, logs, metrics and performance |
| [DATA.md](DATA.md) | Long-lived, count-archived and TTL-released data; archive files and retention keys |

## Contributing

| Document | Contents |
|---|---|
| [DEVELOPMENT.md](DEVELOPMENT.md) | Toolchain, build order, test layers and public gates |
| [WEBUI.md](WEBUI.md) | Vue application structure, routes, i18n, build and embedding |
| [DESIGN.md](DESIGN.md) | Design tokens, themes, accessibility and component conventions |
| [VENDORED_UI.md](VENDORED_UI.md) | Locally modified shadcn-vue primitives and their anchors |
| [TERMS.md](TERMS.md) | Identifier ↔ display-term mapping and forbidden legacy terms |

## Maintenance

- Add or rename a public document: update this index in the same change.
- Every `docs/...` path token in `AGENTS.md`, `README.md`,
  `deploy/README.md` and this file is checked by
  `node scripts/validation/doc_refs.mjs .`. Private archive paths are checked
  only when a private checkout is present; they are not public targets.
- API and behavior statements must be traceable to current code. If a document
  and the code disagree, the code wins; fix the document.
