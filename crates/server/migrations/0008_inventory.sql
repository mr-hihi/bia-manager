CREATE TABLE warehouses (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL
) STRICT;

CREATE TABLE suppliers (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    phone TEXT NOT NULL DEFAULT '',
    address TEXT NOT NULL DEFAULT '',
    note TEXT NOT NULL DEFAULT '',
    active INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE TABLE stock_docs (
    id TEXT PRIMARY KEY,
    code TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL CHECK (kind IN ('opening', 'purchase', 'out')),
    warehouse INTEGER NOT NULL REFERENCES warehouses (id),
    supplier_id TEXT REFERENCES suppliers (id),
    at INTEGER NOT NULL,
    business_day TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    paid INTEGER NOT NULL DEFAULT 0,
    total INTEGER NOT NULL DEFAULT 0,
    created_by TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'deleted'))
) STRICT;

CREATE INDEX stock_docs_kind_day ON stock_docs (kind, business_day);

CREATE TABLE stock_doc_lines (
    doc_id TEXT NOT NULL REFERENCES stock_docs (id) ON DELETE CASCADE,
    product_id TEXT NOT NULL,
    unit TEXT NOT NULL DEFAULT '',
    qty REAL NOT NULL,
    price INTEGER NOT NULL DEFAULT 0,
    amount INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE INDEX stock_doc_lines_doc_id ON stock_doc_lines (doc_id);
CREATE INDEX stock_doc_lines_product_id ON stock_doc_lines (product_id);

CREATE TABLE stocktakes (
    id TEXT PRIMARY KEY,
    code TEXT NOT NULL UNIQUE,
    status TEXT NOT NULL CHECK (status IN ('draft', 'applied', 'cancelled')),
    period_start INTEGER,
    period_end INTEGER NOT NULL,
    created_by TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    applied_at INTEGER,
    applied_day TEXT,
    applied_by TEXT,
    total_items INTEGER NOT NULL DEFAULT 0,
    total_short REAL NOT NULL DEFAULT 0,
    total_over REAL NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE stocktake_lines (
    stocktake_id TEXT NOT NULL REFERENCES stocktakes (id) ON DELETE CASCADE,
    product_id TEXT NOT NULL,
    system_qty REAL NOT NULL,
    counted_qty REAL,
    diff REAL NOT NULL DEFAULT 0
) STRICT;

CREATE INDEX stocktake_lines_stocktake_id ON stocktake_lines (stocktake_id);
