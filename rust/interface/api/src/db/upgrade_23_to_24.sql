-- COLD_ARCHIVE_V1 · schema generation 23 → 24.
-- One-shot manual migration: run `hermes-router migrate`.
-- Adds the cold-archive manifest/watermark tables. No data is rewritten.
PRAGMA foreign_keys = OFF;
BEGIN;
CREATE TABLE archive_state (
    table_name           TEXT PRIMARY KEY,
    watermark_id         INTEGER NOT NULL DEFAULT 0,
    watermark_created_at INTEGER NOT NULL DEFAULT 0,
    archived_rows        INTEGER NOT NULL DEFAULT 0,
    updated_at           INTEGER NOT NULL
);
CREATE TABLE archive_runs (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    table_name  TEXT NOT NULL,
    file_path   TEXT NOT NULL,
    min_id      INTEGER NOT NULL,
    max_id      INTEGER NOT NULL,
    rows        INTEGER NOT NULL,
    bytes       INTEGER NOT NULL DEFAULT 0,
    status      TEXT NOT NULL DEFAULT 'exported'
                CHECK (status IN ('exported','verified','done','failed')),
    created_at  INTEGER NOT NULL,
    finished_at INTEGER
);
CREATE INDEX idx_archive_runs_table ON archive_runs(table_name, id DESC);
COMMIT;
