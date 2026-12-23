CREATE TABLE cloth_changes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    table_id TEXT NOT NULL REFERENCES tables (id) ON DELETE CASCADE,
    changed_at INTEGER NOT NULL,
    staff_id TEXT NOT NULL
) STRICT;

CREATE INDEX cloth_changes_table_id ON cloth_changes (table_id, changed_at);
