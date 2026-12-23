CREATE TABLE bookings (
    id TEXT PRIMARY KEY,
    table_id TEXT,
    table_type_id TEXT,
    start_at INTEGER NOT NULL,
    end_at INTEGER NOT NULL,
    status TEXT NOT NULL,
    customer_name TEXT NOT NULL,
    phone TEXT NOT NULL,
    data TEXT NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

CREATE INDEX bookings_start_at ON bookings (start_at);
