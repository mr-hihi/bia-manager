CREATE TABLE shifts (
    id TEXT PRIMARY KEY,
    closed_at INTEGER NOT NULL,
    staff_id TEXT NOT NULL,
    staff_name TEXT NOT NULL,
    from_at INTEGER NOT NULL,
    counted_cash INTEGER NOT NULL,
    computed_cash INTEGER NOT NULL,
    computed_transfer INTEGER NOT NULL,
    lost INTEGER NOT NULL,
    excess INTEGER NOT NULL,
    note TEXT NOT NULL DEFAULT ''
) STRICT;

CREATE INDEX shifts_closed_at ON shifts (closed_at);
