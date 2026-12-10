BEGIN IMMEDIATE;
-- 19 -> 20: wallet ledger append-only guards (TELLURIUM H1.5).
-- Financial columns are immutable; memo remains annotatable (withdraw psp ref).
CREATE TRIGGER wallet_tx_no_delete
BEFORE DELETE ON wallet_transactions
WHEN EXISTS (SELECT 1 FROM users WHERE id = OLD.user_id)
BEGIN
    SELECT RAISE(ABORT, 'wallet_transactions is append-only');
END;
CREATE TRIGGER wallet_tx_financial_immutable
BEFORE UPDATE ON wallet_transactions
WHEN NEW.user_id IS NOT OLD.user_id
  OR NEW.kind IS NOT OLD.kind
  OR NEW.amount_micros IS NOT OLD.amount_micros
  OR NEW.balance_after IS NOT OLD.balance_after
  OR NEW.ref_id IS NOT OLD.ref_id
  OR NEW.created_at IS NOT OLD.created_at
BEGIN
    SELECT RAISE(ABORT, 'wallet_transactions financial columns are append-only');
END;
-- 19 -> 20: retire the vendor→client flow rollup (TELLURIUM H4.1).
DROP TABLE IF EXISTS usage_call_rollup_flow_hourly;
COMMIT;
