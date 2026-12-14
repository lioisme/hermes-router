-- T7(2026-12-15 令⑦):归档管理需要的文件元数据。
-- companion_path = call_logs 的 call_matches 伴生文件(可空;其他表单文件)。
-- checksum       = 导出文件 SHA-256 hex(导出时回读校验后落库,供管理面展示/复核)。
ALTER TABLE archive_runs ADD COLUMN checksum TEXT;
ALTER TABLE archive_runs ADD COLUMN companion_path TEXT;
