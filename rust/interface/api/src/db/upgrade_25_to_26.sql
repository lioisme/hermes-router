-- 25 -> 26: retire the economy-conservation reconciliation baseline.
--
-- Every money movement is already written atomically inside one BEGIN IMMEDIATE
-- (wallet balance + statement row + double-entry legs), so a stored external
-- baseline is no longer read by any code path. The table only existed for the
-- removed periodic conservation patrol.
-- Existing v25 databases also need the resilience setting seeded by TELLURIUM.
INSERT OR IGNORE INTO system_settings (key, value, updated_at)
    VALUES ('resilience_max_cooldowns', '5', 1795337122);
DROP TABLE IF EXISTS economy_conservation;
