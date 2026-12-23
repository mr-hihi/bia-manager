CREATE TABLE meta (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;

CREATE TABLE club (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    data TEXT NOT NULL
) STRICT;

CREATE TABLE table_types (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    sort INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE tables (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    type_id TEXT NOT NULL REFERENCES table_types (id),
    price_per_minute INTEGER NOT NULL,
    color TEXT NOT NULL,
    active INTEGER NOT NULL DEFAULT 1,
    sort INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE price_bands (
    id TEXT PRIMARY KEY,
    table_type_id TEXT NOT NULL REFERENCES table_types (id) ON DELETE CASCADE,
    start_min INTEGER NOT NULL,
    end_min INTEGER NOT NULL,
    price_per_minute INTEGER NOT NULL,
    days INTEGER NOT NULL
) STRICT;

CREATE TABLE categories (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    sort INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE units (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL
) STRICT;

CREATE TABLE products (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    category_id TEXT NOT NULL REFERENCES categories (id),
    unit TEXT NOT NULL,
    price INTEGER NOT NULL,
    cost_price INTEGER NOT NULL DEFAULT 0,
    special_price INTEGER,
    vat_pct INTEGER,
    print_area TEXT NOT NULL DEFAULT '',
    active INTEGER NOT NULL DEFAULT 1,
    tax_group TEXT NOT NULL
) STRICT;

CREATE TABLE promotions (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    starts_at INTEGER NOT NULL,
    ends_at INTEGER NOT NULL,
    game_value INTEGER NOT NULL DEFAULT 0,
    product_value INTEGER NOT NULL DEFAULT 0,
    category_ids TEXT NOT NULL DEFAULT '[]',
    active INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE TABLE customers (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    phone TEXT NOT NULL DEFAULT '',
    card_code TEXT NOT NULL DEFAULT '',
    discount_game_pct INTEGER NOT NULL DEFAULT 0,
    discount_product_pct INTEGER NOT NULL DEFAULT 0,
    accumulate_pct INTEGER NOT NULL DEFAULT 0,
    active INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE TABLE roles (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    is_director INTEGER NOT NULL DEFAULT 0,
    codes TEXT NOT NULL DEFAULT '[]'
) STRICT;

CREATE TABLE permissions (
    code TEXT PRIMARY KEY,
    group_key TEXT NOT NULL,
    group_title TEXT NOT NULL,
    title TEXT NOT NULL,
    dangerous INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE staff (
    id TEXT PRIMARY KEY,
    account TEXT NOT NULL UNIQUE COLLATE NOCASE,
    name TEXT NOT NULL,
    password_hash TEXT NOT NULL,
    role_id TEXT NOT NULL REFERENCES roles (id),
    extra TEXT NOT NULL DEFAULT '[]',
    denied TEXT NOT NULL DEFAULT '[]',
    active INTEGER NOT NULL DEFAULT 1
) STRICT;

CREATE TABLE staff_tokens (
    token_hash TEXT PRIMARY KEY,
    staff_id TEXT NOT NULL REFERENCES staff (id) ON DELETE CASCADE,
    device_id TEXT,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL
) STRICT;

CREATE TABLE devices (
    id TEXT PRIMARY KEY,
    label TEXT NOT NULL DEFAULT '',
    last_seen_at INTEGER NOT NULL,
    clock_offset_ms INTEGER NOT NULL DEFAULT 0
) STRICT;

CREATE TABLE ops (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    op_id TEXT NOT NULL UNIQUE,
    device_id TEXT NOT NULL,
    device_seq INTEGER NOT NULL,
    actor_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    payload TEXT NOT NULL,
    client_ts INTEGER NOT NULL,
    received_at INTEGER NOT NULL,
    status TEXT NOT NULL,
    reason TEXT
) STRICT;

CREATE INDEX ops_device_seq ON ops (device_id, device_seq);

CREATE TABLE sessions (
    id TEXT PRIMARY KEY,
    table_id TEXT NOT NULL,
    status TEXT NOT NULL,
    opened_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    data TEXT NOT NULL
) STRICT;

CREATE INDEX sessions_status ON sessions (status);

CREATE TABLE bills (
    id TEXT PRIMARY KEY,
    bill_no INTEGER UNIQUE,
    provisional_code TEXT NOT NULL,
    session_id TEXT NOT NULL,
    table_id TEXT NOT NULL,
    device_id TEXT NOT NULL,
    cashier_id TEXT NOT NULL,
    method TEXT NOT NULL,
    paid_at INTEGER NOT NULL,
    business_day TEXT NOT NULL,
    total_game INTEGER NOT NULL,
    total_product INTEGER NOT NULL,
    discount_game INTEGER NOT NULL,
    discount_product INTEGER NOT NULL,
    fee INTEGER NOT NULL,
    vat INTEGER NOT NULL,
    rounding INTEGER NOT NULL,
    total INTEGER NOT NULL,
    tg_goods INTEGER NOT NULL,
    tg_service INTEGER NOT NULL,
    tg_linked INTEGER NOT NULL,
    tg_other INTEGER NOT NULL,
    customer_id TEXT,
    promotion_id TEXT,
    status TEXT NOT NULL,
    cancel_reason TEXT,
    cancelled_by TEXT,
    cancelled_at INTEGER,
    buyer TEXT,
    einvoice_status TEXT,
    data TEXT NOT NULL
) STRICT;

CREATE INDEX bills_paid_at ON bills (paid_at);
CREATE INDEX bills_business_day ON bills (business_day);

CREATE TABLE bill_lines (
    bill_id TEXT NOT NULL REFERENCES bills (id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    ref_id TEXT NOT NULL,
    product_id TEXT,
    category_id TEXT,
    name TEXT NOT NULL,
    unit TEXT NOT NULL DEFAULT '',
    qty INTEGER NOT NULL,
    unit_price INTEGER NOT NULL,
    amount INTEGER NOT NULL,
    tax_group TEXT NOT NULL,
    ordered_by TEXT
) STRICT;

CREATE INDEX bill_lines_bill_id ON bill_lines (bill_id);

CREATE TABLE audit_log (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at INTEGER NOT NULL,
    actor_id TEXT,
    action TEXT NOT NULL,
    table_name TEXT NOT NULL,
    record_id TEXT NOT NULL,
    description TEXT NOT NULL,
    source TEXT NOT NULL
) STRICT;

CREATE INDEX audit_log_at ON audit_log (at);
