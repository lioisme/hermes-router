# Billing and the wallet economy

All monetary arithmetic uses integer micro-USD. One US dollar is `1_000_000`
micro-USD; token prices are converted with `TOKENS_PER_M = 1_000_000`.

## Pricing

A platform model carries five prices:

| Price | Meaning |
|---|---|
| Input | Prompt tokens that are not cache reads |
| Output | Completion tokens |
| Cache read | Prompt tokens served from the upstream cache |
| Cache write | Prompt tokens written to the upstream cache |
| Per request | Flat price when the model uses `per_request` mode |

`per_token` models combine the first four; `per_request` models use the flat
price. Cache-write pricing for a one-hour cache is five-minute price × 1.6.
Arithmetic is half-up integer rounding; no floating point enters stored money.

## Multipliers

Prices can be scaled with parts-per-million multipliers (`1_000_000 = 1.0×`):

- Consumer charge = `round(base × sale_multiplier_ppm / 1e6)`.
- Producer credit = `round(base × purchase_multiplier_ppm / 1e6)`.

The database and admin write paths enforce `purchase ≤ sale`. A model cannot pay
its producer more than it charges its consumer.

## Wallet and request-final settlement

- `wallets` stores the only spendable balance in micro-USD; `wallet_transactions`
  is the immutable statement (top-up, adjust, usage, producer income, withdraw,
  redeem). There is no second balance, persisted hold table, outbox or
  double-entry book. When enabled in settings, an in-memory reservation tracks
  request-scoped in-flight exposure; it is released automatically on completion
  or TTL expiry and is never a ledger row.
- An inference request checks the balance read-only before dispatch. At the
  terminal event it commits one short transaction: the immutable call fact, a
  conditional wallet debit (`WHERE balance >= cost`), one usage entry, quota card
  consumption and optional producer credit. If the balance changed while the
  request was in flight, the uncovered part is recorded as an explicit
  `platform_receivables` row and future calls are gated; the wallet never goes
  negative.
- Failed calls and non-billable estimated calls settle at zero. Client disconnect
  after response establishment bills the delivered usage and sets
  `usage_estimated=1` when the upstream usage slot was unavailable.
- Own-credential calls carry no consumer charge, no producer income and no wallet
  entry.

## Payer and payee

| Model tier | Payer | Payee |
|---|---|---|
| `free` / `test` | Platform subsidy | Producer wallet, or no payee if there is no producer |
| Normal | User wallet | Producer wallet if the credential belongs to another user; otherwise platform |

A producer is the user who submitted the upstream credential and does not own the
calling instance.

## Top-ups and payment providers

- `wallet_topups` records a top-up intent with `topup_no`, USD amount, provider
  amount, status and checkout carrier.
- `payment_providers` stores provider configuration and encrypted secrets.
- `payment_notify_attempts` records callback attempts for diagnostics.
- A callback is signature-verified before any write. Settlement is idempotent:
  replaying a valid callback does not credit twice.
- Admin routes can query the PSP for an order, settle it manually or cancel it.

The built-in adapter families are GMPay (HMAC-SHA256, form-urlencoded outbound,
GET or JSON callback), EPay (MD5-key-append signature), WeChat Pay APIv3 and
Alipay OpenAPI. Additional payment adapters follow the same provider-neutral
interface.

## Gift codes and withdrawals

- Gift codes are marketing objects (`gift_code_batches`, `gift_codes`,
  `gift_code_claims`); they live under `/api/v1/rewards/codes/redeem`, not the
  wallet. New batches issue single-use codes (`max_uses=1`) and allow one claim
  per user per code. Codes are stored as a SHA-256 hash plus an encrypted copy
  for administrator reveal.
- Balance gifts behind a code batch are budget-limited by the batch quantity
  and amount; redemption credits the wallet in one transaction. Token gifts
  issue quota cards and never enter the wallet.
- Legacy `wallet_redeem_codes`/`wallet_redeem_code_claims` rows were migrated
  into gift batches by the 30→31 schema upgrade; `max_uses` was preserved.
- `withdrawal_orders` records user withdrawal requests; admins pay or reject
  them. Withdrawals debit the user wallet and record one statement entry.
- `platform_receivables` tracks amounts owed by users to the platform. It is a
  user-debt record, not a platform wallet.
- Only `wallets` carries spendable balance; `wallet_transactions` is the
  append-only statement. Every mutation writes the balance and its statement
  row in one transaction with non-negative/conditional-update guards.
- There is no double-entry ledger, escrow account, conservation baseline or
  periodic reconciliation.

Platform minting is admin-only and audited. Requests at or above 1000 USD require
a second approval; the daily cumulative limit is 10000 USD; insufficient reserves
return HTTP 422.

## Marketing gifts and quota cards

A gift is the payload a marketing activity or gift code issues. Two kinds are
live:

- **Balance gift** (`kind='balance'`): credited to the user wallet as one
  `wallet_transactions` row with `kind='redeem'` and `ref_id=gift:<issue_id>`.
  The issue id has a unique index and makes the credit idempotent.
- **Token gift** (`kind='tokens'`): creates a `quota_cards` row with
  `quota_card_models` (name snapshot) and `quota_card_usage`; it never enters
  the wallet or the ledger. A card is non-cash and covers eligible model calls
  before the balance gate. Settlement consumes the card by actual token usage
  and records the consumption idempotently by `request_id`.

`kind='subscription'` is reserved and unsupported. A gift issue
(`gift_issues`) is an immutable receipt linked to exactly one source claim;
claim and fulfillment commit in one transaction. Cards snapshot tokens, expiry and model
names, so later gift edits never change an issued card.

## Statements

There is no double-entry ledger, trial balance, escrow account or periodic
reconciliation. Admin and user statements are queries over `wallet_transactions`
and `platform_receivables`; correctness is enforced by the request transaction
and database constraints (`UNIQUE` business refs, conditional balance updates,
non-negative checks).

## What does not exist

There are no subscription plans, plan multipliers, quota windows or model-level
concurrency limits. `resolve_billing` only reads the standard price and the
balance gate; a previous subscription engine has been removed. There is no
platform wallet or platform account, no stored economy-conservation baseline,
no usage rollup rebuild endpoint and no wallet/ledger reconciliation endpoint.
