-- 28 -> 29: free deletion and credential ownership.
--
-- 业主令（2026-12-11 第二批）：
--   * 提供商实例 / 上游模型 / 关联路由 / 凭证可自由删除与启停；
--   * DB 层不再用 RESTRICT 表达“被引用不可删”；
--   * 凭证仅对提供商实例负责：instance_id 必须拥有该密文行所属渠道；
--   * 用户删除不再被凭证阻塞（submitter SET NULL，私有凭证由应用层退役）。
--
-- 迁移连接以 foreign_keys=OFF 打开；表重建采用「临时名 → 拷贝 → 删旧 → 改名」，
-- 使其它表的 FK 文本仍指向最终表名。

-- 1) 修复历史归属漂移：密文行所属渠道有实例的，把归属迁到该实例。
UPDATE provider_credentials
SET instance_id = (
    SELECT pi.id
    FROM provider_instances pi
    JOIN channel_credentials cc ON cc.channel_id = pi.channel_id
    WHERE cc.id = provider_credentials.channel_credential_id
)
WHERE EXISTS (
    SELECT 1
    FROM provider_instances pi
    JOIN channel_credentials cc ON cc.channel_id = pi.channel_id
    WHERE cc.id = provider_credentials.channel_credential_id
)
AND instance_id IS NOT (
    SELECT pi.id
    FROM provider_instances pi
    JOIN channel_credentials cc ON cc.channel_id = pi.channel_id
    WHERE cc.id = provider_credentials.channel_credential_id
);

-- 2) physical_models：渠道删除级联上游模型。
CREATE TABLE "physical_models_new" (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    channel_id        INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    vendor_model_id   TEXT NOT NULL,
    config            TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(config)),
    is_active         INTEGER NOT NULL DEFAULT 1
, model_uid TEXT);
INSERT INTO "physical_models_new" (id, channel_id, vendor_model_id, config, is_active, model_uid)
SELECT id, channel_id, vendor_model_id, config, is_active, model_uid FROM "physical_models";
DROP TABLE "physical_models";
ALTER TABLE "physical_models_new" RENAME TO "physical_models";
CREATE INDEX idx_physical_models_instance_scope
    ON physical_models(channel_id, is_active, vendor_model_id);
CREATE UNIQUE INDEX idx_physical_models_uid ON physical_models(model_uid);
CREATE UNIQUE INDEX idx_pm_vendor ON physical_models(channel_id, vendor_model_id);

-- 3) virtual_model_routes：上游模型删除级联路由腿（平台模型保留）。
CREATE TABLE virtual_model_routes_new (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    virtual_model_id INTEGER NOT NULL REFERENCES virtual_models(id) ON DELETE CASCADE,
    physical_model_id INTEGER NOT NULL REFERENCES physical_models(id) ON DELETE CASCADE,
    weight           INTEGER NOT NULL DEFAULT 100,
    priority         INTEGER NOT NULL DEFAULT 0,
    is_active        INTEGER NOT NULL DEFAULT 1,
    UNIQUE(virtual_model_id, physical_model_id)
);
INSERT INTO virtual_model_routes_new
    (id, virtual_model_id, physical_model_id, weight, priority, is_active)
SELECT id, virtual_model_id, physical_model_id, weight, priority, is_active
FROM virtual_model_routes;
DROP TABLE virtual_model_routes;
ALTER TABLE virtual_model_routes_new RENAME TO virtual_model_routes;
CREATE INDEX idx_routes_physical_active
    ON virtual_model_routes(physical_model_id, is_active);

-- 4) provider_credentials：用户删除 SET NULL；保留提交人不可变（NULL 除外）。
CREATE TABLE "provider_credentials_new" (
    id                    INTEGER PRIMARY KEY AUTOINCREMENT,
    instance_id           INTEGER NOT NULL REFERENCES provider_instances(id) ON DELETE CASCADE,
    channel_credential_id INTEGER NOT NULL UNIQUE REFERENCES channel_credentials(id) ON DELETE CASCADE,
    submitter_user_id     TEXT REFERENCES users(id) ON DELETE SET NULL,
    auth_method           TEXT NOT NULL CHECK (auth_method IN ('api_key','token','account_password','cookie','oauth')),
    validated_at          INTEGER,
    created_at            INTEGER NOT NULL,
    updated_at            INTEGER NOT NULL,
    credential_uid        TEXT,
    visibility            TEXT NOT NULL DEFAULT 'public'
                          CHECK (visibility IN ('private','public'))
);
INSERT INTO "provider_credentials_new"
    (id, instance_id, channel_credential_id, submitter_user_id, auth_method,
     validated_at, created_at, updated_at, credential_uid, visibility)
SELECT id, instance_id, channel_credential_id, submitter_user_id, auth_method,
       validated_at, created_at, updated_at, credential_uid, visibility
FROM "provider_credentials";
DROP TABLE "provider_credentials";
ALTER TABLE "provider_credentials_new" RENAME TO "provider_credentials";
CREATE INDEX idx_provider_credentials_channel_credential ON provider_credentials(channel_credential_id);
CREATE INDEX idx_provider_credentials_instance ON provider_credentials(instance_id, id);
CREATE INDEX idx_provider_credentials_owner ON provider_credentials(submitter_user_id, id);
CREATE UNIQUE INDEX idx_provider_credentials_uid ON provider_credentials(credential_uid);
CREATE TRIGGER trg_provider_credentials_submitter_immutable
BEFORE UPDATE OF submitter_user_id ON provider_credentials
WHEN NEW.submitter_user_id IS NOT NULL
     AND OLD.submitter_user_id IS NOT NEW.submitter_user_id
BEGIN
    SELECT RAISE(ABORT, 'provider_credentials.submitter_user_id is immutable');
END;
CREATE TRIGGER trg_provider_credentials_ownership_insert
BEFORE INSERT ON provider_credentials
WHEN (SELECT pi.channel_id FROM provider_instances pi WHERE pi.id = NEW.instance_id)
     IS NOT (SELECT cc.channel_id FROM channel_credentials cc WHERE cc.id = NEW.channel_credential_id)
BEGIN
    SELECT RAISE(ABORT, 'provider_credentials.instance_id does not own the channel credential');
END;
CREATE TRIGGER trg_provider_credentials_ownership_update
BEFORE UPDATE OF instance_id, channel_credential_id ON provider_credentials
WHEN (SELECT pi.channel_id FROM provider_instances pi WHERE pi.id = NEW.instance_id)
     IS NOT (SELECT cc.channel_id FROM channel_credentials cc WHERE cc.id = NEW.channel_credential_id)
BEGIN
    SELECT RAISE(ABORT, 'provider_credentials.instance_id does not own the channel credential');
END;
