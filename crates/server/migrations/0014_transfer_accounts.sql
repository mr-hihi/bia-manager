CREATE TABLE transfer_accounts (
    id TEXT PRIMARY KEY,
    bank_bin TEXT NOT NULL,
    bank_name TEXT NOT NULL,
    account_no TEXT NOT NULL,
    account_name TEXT NOT NULL,
    max_amount INTEGER
) STRICT;

INSERT INTO transfer_accounts (id, bank_bin, bank_name, account_no, account_name, max_amount)
SELECT 'bank-1', bank_bin, bank_name, account_no, account_name, NULL FROM bank_accounts;

INSERT INTO meta (key, value)
SELECT 'qr_on_receipt', CASE qr_on_receipt WHEN 0 THEN 'false' ELSE 'true' END FROM bank_accounts;

DROP TABLE bank_accounts;
