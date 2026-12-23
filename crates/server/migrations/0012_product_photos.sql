CREATE TABLE product_photos (
    product_id TEXT PRIMARY KEY REFERENCES products (id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    jpeg BLOB NOT NULL
) STRICT;
