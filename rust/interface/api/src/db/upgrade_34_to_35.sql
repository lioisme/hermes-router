-- 34 -> 35: the GitHub binding token is now a full RFC 6749 §5.1 snapshot.
-- GitHub App / expiring OAuth App access tokens live 8 hours; refresh_token,
-- expires_at and granted scope must be persisted or every later reward claim
-- forces a new authorization.
--
-- The table is rebuilt (not ALTERed) so the migrated shape is byte-identical
-- to schema_baseline.sql generation 35 (schema_object_set parity).
PRAGMA foreign_keys = OFF;

CREATE TABLE _oauth_binding_tokens_old AS SELECT * FROM oauth_binding_tokens;
DROP TABLE oauth_binding_tokens;
CREATE TABLE oauth_binding_tokens (
    user_id              TEXT NOT NULL,
    provider             TEXT NOT NULL,
    token_cipher         BLOB NOT NULL,
    refresh_token_cipher BLOB,
    expires_at           INTEGER,
    scope                TEXT NOT NULL DEFAULT '',
    provider_account_id  TEXT NOT NULL DEFAULT '',
    updated_at           INTEGER NOT NULL,
    PRIMARY KEY (user_id, provider)
);
INSERT INTO oauth_binding_tokens
    (user_id, provider, token_cipher, updated_at)
SELECT user_id, provider, token_cipher, updated_at
FROM _oauth_binding_tokens_old;
DROP TABLE _oauth_binding_tokens_old;
