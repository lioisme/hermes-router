# Terminology

This glossary fixes the public vocabulary used by the API, the console and the
documentation. Internal identifiers may keep historical spellings, but they must
not leak into user-facing text in a different form.

## Core objects

| Identifier | Display term | Meaning |
|---|---|---|
| `virtual_model` | Platform model | The model a caller requests; carries prices, modalities and routing policy |
| `physical_model` | Upstream model | A vendor model id on a specific provider |
| `channel` | Execution leg (internal) | The persistence row behind one provider; never a user-facing label |
| `channel_endpoint` | Endpoint | A base URL within a provider |
| `channel_credential` | Credential | An upstream key or OAuth material used by a provider |
| `provider_instance` | Provider | The upstream service configured by an operator; the only user-facing identity |
| `provider_credential` | Credential | A user-submitted upstream credential for a provider; same display term as `channel_credential` |
| `virtual_model_route` | Route | A weighted link from a platform model to an upstream model |
| `routing_policy` | Routing policy | The strategy used to choose a route |
| `user` | User | A person or service account |
| `api_key` | API key | A caller key with an `sk-…` prefix |

## Commercial objects

| Identifier | Display term | Meaning |
|---|---|---|
| `wallet` | Wallet | The user's micro-USD balance |
| `wallet_transaction` | Transaction | An append-only wallet movement |
| `wallet_hold` | Hold | A temporary freeze for an in-flight call |
| `wallet_topup` | Top-up | A payment intent that credits the wallet |
| `payment_provider` | Payment provider | A configured PSP |
| `gift_code` | Gift code / 兑换码 | A marketing code that grants one gift; one use per user by default |
| `withdrawal_order` | Withdrawal | A user request to withdraw funds |
| `platform_receivable` | Receivable | An amount owed by a user to the platform |
| `ledger_transaction` | Ledger entry | A double-entry money movement |
| `quota_card` | Quota card | A non-cash allowance consumed by usage |

## Growth and messaging

| Identifier | Display term | Meaning |
|---|---|---|
| `invite_code` | Invite | A user's invite code |
| `invite_relation` | Invite relation | Who invited whom |
| `gift` | Gift | The payload an activity or gift code issues: balance, tokens or subscription (reserved) |
| `task` | Task | One reusable, verifiable condition; formerly called a gate |
| `activity` | Activity | Many tasks plus exactly one gift, a window, limits and a popup flag |
| `activity_claim` / `gift_code_claim` | Claim | A user's claim record for an activity or a gift code |
| `gift_issue` | Gift issue | The fulfillment ledger row for a claim (`pending`, `issued`, `failed`) |
| `announcement` | Announcement | An operator message shown in the console |
| `mail_sender` | Mail sender | An SMTP account in the sender pool |
| `mail_outbox` | Outbox | Queued outbound mail |
| `mail_template` | Mail template | A localized message template |

## Authentication and administration

| Identifier | Display term | Meaning |
|---|---|---|
| `admin_role` | Admin role | `super_admin`, `finance_admin` or `finance_operator` |
| `auth_event` | Auth event | A login, logout, password or OAuth event |
| `user_session` | Session | One login: user agent, IP, creation, last-seen and expiry; access/refresh JWTs carry its `sid` |
| `admin_event` | Admin event | An audited admin mutation |
| `oauth_provider` | OAuth provider | An identity provider configuration |
| `upstream_oauth_flow` | Upstream OAuth | An in-flight authorization flow for an upstream credential |
| `credential_health` | Credential health | `active`, `cooling` (TTL), `open` (TTL) or `retired` |
| `virtual_model_route_health` | Route health | Same four states for a platform-model association |
| `account_block` | Account block | A disable window for an upstream account |

## Routing and usage

| Identifier | Display term | Meaning |
|---|---|---|
| `routing_decision` | Routing decision | A recorded candidate list and selected route |
| `inflight_state` | Call state | `requesting`, `queued`, `responding` or `completed`; `queued` only while waiting for capacity |
| `direction=called` | Call | A call made with the caller's own credential; no consumption or production leg |
| `call_log` | Call log | One inference fact |
| `call_match` | Match | The attribution of a call to a platform/upstream model |
| `usage_rollup` | Usage rollup | Pre-aggregated hourly or dimensional usage |
| `error_registry` | Error registry | Stable error codes and their metadata |
| `error_rule` | Attribution rule | Maps an upstream signal to an error class |

## Protocol and driver vocabulary

| Term | Meaning |
|---|---|
| Driver | A provider adapter with a static manifest |
| Protocol leg | One of the four canonical protocols |
| Ingress | The protocol the client used |
| Egress | The protocol used to call upstream |
| Native call | Ingress and egress protocol are the same; no conversion |
| Converted call | Ingress and egress differ; the request/response is translated |
| Catalog | A live upstream model list |
| Capability | A declared boolean such as `list_models` or `query_balance` |

## Naming rules

One object has one user-facing name. The following are not synonyms and must not
be interchanged:

| Object | Canonical name | Not |
|---|---|---|
| Configured upstream service | Provider / 提供商 | vendor, supplier, 厂商, 供应商, 服务商, 渠道, 通道 |
| One configured provider row | Provider / 提供商（technical qualifier only in identifiers） | 实例（standalone user-facing object name） |
| Model publisher (training/release author) | Model vendor / 厂商 | provider |
| Upstream secret | Credential / 凭证 | API key (reserved for caller keys) |
| Caller key | API key / API 密钥 | credential |
| Payment service configuration | Payment provider / 支付提供商 | payment channel, 支付通道, 支付渠道, 收款通道 |
| Internal provider persistence row | Execution leg (internal only) | provider (user-facing) |
| Marketing payload | Gift / 礼品 | reward item, reward, 奖励项 |
| Verifiable marketing condition | Task / 任务（要求位可写「任务条件」） | gate, condition item, 门槛（as an object name） |
| Marketing campaign | Activity / 活动 | drop, reward task, 投放 |
| Redemption code issued by marketing | Gift code / 兑换码（en: Gift code） | 礼品码, redeem code（as an object name） |

## Retired terms

The following concepts are not part of the current model. Documentation must not
present them as features:

- Subscription, plan, plan multiplier, renewal, product, order (as a sales
  object).
- Platform wallet, platform account: only user wallets carry spendable
  balances; platform-side ledger accounts are internal accounting categories.
- Quota window, per-minute rate limit settings. (A platform-model capacity
  queue is live: it is the shared admission limit derived from instance and
  credential concurrency, not a subscription-style model quota.)
- Routing group, user group multiplier.
- Reward item, gate, drop and 礼品码 as domain objects: the live names are
  gift, task, activity and gift code（zh 显示名 = 兑换码）. “Redeem” survives
  only as a verb and in stored field names such as `max_uses` and `redeemed_at`.
  Internal identifiers (`reward_drop_*`, `gate` module, `task_kind`) keep their
  historical spellings but must not surface as user-facing labels.
- “Channel” as a user-facing label; the user-facing term is **Provider**.
- “供应商”, “服务商”, “厂商” (for a provider), “支付通道”, “支付渠道”,
  “收款通道”, “上游通道” as user-facing labels. Use **提供商** /
  **支付提供商** / **上游路由**. (Model publisher “厂商” remains valid and is a
  different object.)
- “API Key” for an upstream credential; use **凭证**. “API Key” is reserved for
  caller `sk-…` keys.

If a legacy database still contains a retired table or setting, it exists for
upgrade compatibility only and has no live behavior.
