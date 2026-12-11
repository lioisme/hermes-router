-- 26 -> 27: retire the platform wallet / platform account feature.
--
-- Only user wallets may carry a spendable balance. The double-entry ledger
-- (`ledger_*`) remains the single accounting journal; platform-side ledger
-- accounts are internal categories, not a platform account with top-up,
-- overdraft or balance-management operations.
DROP TABLE IF EXISTS platform_wallet_transactions;
DROP TABLE IF EXISTS platform_wallet;
