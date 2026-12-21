-- 37 -> 38: provider egress proxy moves to an encrypted column.
--
-- * proxy_url used to live inside provider_instances.config (plaintext JSON,
--   could contain user:pass@). It is now sealed into proxy_url_cipher with an
--   AAD bound to the instance row id; proxy_url_hint keeps only
--   scheme://host:port for display. Legacy rows are sealed by the migration
--   runner (hermes-router migrate) right after this step executes.
ALTER TABLE provider_instances ADD COLUMN proxy_url_cipher BLOB;
ALTER TABLE provider_instances ADD COLUMN proxy_url_hint TEXT NOT NULL DEFAULT '';
