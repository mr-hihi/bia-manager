CREATE TABLE hourly_rates (
    staff_id TEXT NOT NULL REFERENCES staff (id),
    from_day TEXT NOT NULL,
    per_hour INTEGER NOT NULL,
    PRIMARY KEY (staff_id, from_day)
) STRICT;

CREATE TABLE payroll_adjustments (
    staff_id TEXT NOT NULL REFERENCES staff (id),
    month TEXT NOT NULL,
    amount INTEGER NOT NULL,
    note TEXT NOT NULL,
    PRIMARY KEY (staff_id, month)
) STRICT;

CREATE TABLE payroll_closings (
    month TEXT PRIMARY KEY,
    closed_at INTEGER NOT NULL,
    lines TEXT NOT NULL
) STRICT;
