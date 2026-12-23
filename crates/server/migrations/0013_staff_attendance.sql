-- Waiters and receptionists take part in attendance by default as well. A new club has no role yet
-- and receives this from the seed.
UPDATE roles SET codes = json_insert(codes, '$[#]', 'NHANVIEN.CHAMCONG')
WHERE id IN ('role-4', 'role-5')
    AND NOT EXISTS (SELECT 1 FROM json_each(roles.codes) WHERE value = 'NHANVIEN.CHAMCONG');

UPDATE meta SET value = CAST(value AS INTEGER) + 1 WHERE key = 'catalog_version';
