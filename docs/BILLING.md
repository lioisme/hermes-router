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
Arithmetic is half-up integer rounding; no floating point enters the ledger.

## Multipliers

Prices can be scaled with parts-per-million multipliers (`1_000_000 = 1.0×`):

- Consumer charge = `round(base × sale_multiplier_ppm / 1e6)`.
- Producer credit = `round(base × purchase_multiplier_ppm / 1e6)`.

The database and admin write paths enforce `purchase ≤ sale`. A model cannot pay
its producer more than it charges its consumer.

## Wallet and holds

- `wallets` stores the user balance in micro-USD.
- `wallet_transactions` is append-only; each row has one of six kinds:
  `topup`, `adjust`, `usage`, `producer_income`, `withdraw`, `redeem`.
- `wallet_holds` freezes an estimated amount for the duration of a call.
- The request transaction writes the call record and one durable
  `settlement_outbox` intent; it never writes a wallet or ledger row. A single
  settlement worker claims intents in order and posts the wallet transaction,
  the double-entry ledger entries and the hold settlement in its own
  transaction. The call record receives the settlement projection afterwards.
- Intents retry with backoff and are parked as `dead` after ten attempts for
  operator replay. Settlement is therefore eventually consistent within
  seconds; the hold plus the pending-intent reservation keep the balance gate
  conservative in the meantime.
- If the final cost exceeds the hold, the difference is recorded as
  `unbilled_micros`; the response is not failed after the fact.

A call is rejected with HTTP 402 before upstream contact when the balance gate
fails and no quota card covers it. See [ROUTING.md](ROUTING.md).

## Payer and payee

| Model tier | Payer | Payee |
|---|---|---|
| `free` / `test` | Platform subsidy (ledger expense category) | Producer wallet, or no payee if there is no producer |
| Normal | User wallet | Producer wallet if the credential belongs to another user; otherwise platform |

A producer is the user who submitted the upstream credential and does not own the
calling instance. Producer earnings are credited to that user's wallet.

A call made with the caller's own credential is a plain **call** record, not a
consumption or production trade: it writes no settlement intent, no wallet
transaction and no ledger entry. The row keeps `credential_ownership=own`,
`settlement_status=zero_value`, `payer_kind=none` and `payee_kind=none`; the
usage API exposes it as `direction=called`. The caller's wallet balance is never
consulted for an own-credential leg, so a zero balance does not block it.

## Billing disposition

Billing follows the same responsibility decision as retry:

- **Success**: charge the sale quote and credit the producer.
- **Failure** (user, upstream or gateway responsibility): zero charge and zero
  producer income. Failed attempts are never billed.
- **Client abort after the upstream response is established**: the usage already
  delivered to the client is billed and credited, even though the call row keeps
  `status=0` and `error_code=client_disconnected`. Prompt and completion come
  from the upstream usage slot when available; otherwise the gateway estimates
  them from the request body and forwarded bytes and sets `usage_estimated=1`.
  The row moves to `settlement_status=unsettled` and emits a normal
  `usage_charge` intent. Own-credential calls stay zero; a bare cancel or a
  gateway shutdown has no delivered usage and stays zero.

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
- Balance gifts behind a code batch freeze `amount_micros × quantity` as
  `PLATFORM_REDEEM_ESCROW` when the batch is created. Redemption credits the
  wallet against that escrow; deactivating or deleting a batch releases the
  outstanding unredeemed amount, and reactivating freezes it again. Token gifts
  issue quota cards and never touch escrow.
- Legacy `wallet_redeem_codes`/`wallet_redeem_code_claims` rows were migrated
  into gift batches by the 30→31 schema upgrade; `max_uses` was preserved.
- `withdrawal_orders` records user withdrawal requests; admins pay or reject
  them. Withdrawals debit the user wallet and post the matching
  `PLATFORM_WITHDRAW_PAYABLE` ledger leg.
- `platform_receivables` tracks amounts owed by users to the platform. It is a
  user-debt record, not a platform wallet.
- There is no platform wallet or platform account. Only `wallets` carries a
  spendable balance. Platform-side `ledger_*` accounts are internal accounting
  categories (equity, revenue, cost, receivable, payable, escrow), not a
  top-up/overdraft/balance-management feature.
- There is no stored conservation baseline and no periodic reconciliation.
  Every wallet mutation writes the balance, the statement row and its
  double-entry legs inside one `BEGIN IMMEDIATE` transaction; gift escrow is
  frozen/released through `PLATFORM_REDEEM_ESCROW` in the same transaction.

Platform minting is admin-only and audited. Requests at or above 1000 USD require
a second approval; the daily cumulative limit is 10000 USD; insufficient reserves
return HTTP 422.

## Marketing gifts and quota cards

A gift is the payload a marketing activity or gift code issues. Two kinds are
live:

- **Balance gift** (`kind='balance'`): credited to the user wallet as a
  `wallet_transactions` row with `kind='redeem'` and `ref_id=gift:<issue_id>`.
  Activity claims credit against `PLATFORM_EQUITY`; gift-code claims credit
  against the `PLATFORM_REDEEM_ESCROW` frozen when the batch was created. The
  issue id makes the credit idempotent.
- **Token gift** (`kind='tokens'`): creates a `quota_cards` row with
  `quota_card_models` (name snapshot) and `quota_card_usage`; it never enters
  the wallet or the ledger. A card is non-cash and covers eligible model calls
  before the balance gate. Settlement consumes the card by actual token usage
  and records the consumption idempotently by `request_id`.

`kind='subscription'` is reserved and unsupported. A gift issue
(`gift_issues`) records the fulfillment state (`pending`, `issued`, `failed`)
and links to exactly one source claim. Cards snapshot tokens, expiry and model
names, so later gift edits never change an issued card.

## Ledger

`ledger_accounts`, `ledger_balances`, `ledger_entries` and
`ledger_transactions` form the double-entry book. `hermes-router-ledger` is the
only writer of money movements. Business code asks the ledger to post a
transaction; it does not update balances directly. There is no periodic
integrity or reconciliation patrol: the invariants are enforced by the write
transactions and database constraints, not repaired after the fact.

Retired table `ledger_holds` has been removed. `settlement_outbox` is now the
live asynchronous settlement queue, not a retired shell.

## What does not exist

There are no subscription plans, plan multipliers, quota windows or model-level
concurrency limits. `resolve_billing` only reads the standard price and the
balance gate; a previous subscription engine has been removed. There is no
platform wallet or platform account, no stored economy-conservation baseline,
no usage rollup rebuild endpoint and no wallet/ledger reconciliation endpoint.
