CREATE TABLE attendance (
    id TEXT PRIMARY KEY,
    staff_id TEXT NOT NULL REFERENCES staff (id),
    clock_in_at INTEGER NOT NULL,
    clock_out_at INTEGER,
    way_in TEXT NOT NULL,
    way_out TEXT,
    reason TEXT
) STRICT;

CREATE INDEX attendance_clock_in_at ON attendance (clock_in_at);
CREATE INDEX attendance_staff ON attendance (staff_id, clock_in_at);

ALTER TABLE shifts ADD COLUMN kind TEXT NOT NULL DEFAULT 'close';
ALTER TABLE shifts ADD COLUMN receiver_id TEXT;
ALTER TABLE shifts ADD COLUMN receiver_name TEXT;
ALTER TABLE shifts ADD COLUMN opening_cash INTEGER NOT NULL DEFAULT 0;
ALTER TABLE shifts ADD COLUMN counted_transfer INTEGER;
ALTER TABLE shifts ADD COLUMN transfer_lost INTEGER NOT NULL DEFAULT 0;
ALTER TABLE shifts ADD COLUMN transfer_excess INTEGER NOT NULL DEFAULT 0;
ALTER TABLE shifts ADD COLUMN left_cash INTEGER NOT NULL DEFAULT 0;

-- A club that already runs was seeded before these permissions existed; a new club has no
-- permission yet and receives them from the seed.
INSERT INTO permissions (code, group_key, group_title, title, dangerous)
SELECT added.column1, 'NHANVIEN', 'NHÂN VIÊN', added.column2, added.column3
FROM (VALUES
    ('NHANVIEN.CHAMCONG', 'Chấm công', 0),
    ('NHANVIEN.GIOCONG.XEM', 'Xem giờ công', 0),
    ('NHANVIEN.GIOCONG.SUA', 'Sửa giờ công', 1)
) AS added
WHERE EXISTS (SELECT 1 FROM permissions);

UPDATE roles SET codes = json_insert(codes, '$[#]', 'NHANVIEN.CHAMCONG')
WHERE id IN ('role-1', 'role-3');
UPDATE roles SET codes = json_insert(codes, '$[#]', 'NHANVIEN.GIOCONG.XEM', '$[#]', 'NHANVIEN.GIOCONG.SUA')
WHERE id IN ('role-1', 'role-2');

UPDATE meta SET value = CAST(value AS INTEGER) + 1 WHERE key = 'catalog_version';
