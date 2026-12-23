CREATE TABLE print_jobs (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    bill_id TEXT,
    session_id TEXT,
    status TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    done_at INTEGER,
    attempts INTEGER NOT NULL DEFAULT 0,
    error TEXT
) STRICT;

CREATE INDEX print_jobs_status ON print_jobs (status, created_at);
CREATE UNIQUE INDEX print_jobs_one_per_paid_bill ON print_jobs (bill_id) WHERE kind = 'bill';

CREATE TABLE bank_accounts (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    bank_bin TEXT NOT NULL,
    bank_name TEXT NOT NULL,
    account_no TEXT NOT NULL,
    account_name TEXT NOT NULL,
    qr_on_receipt INTEGER NOT NULL DEFAULT 0
) STRICT;
