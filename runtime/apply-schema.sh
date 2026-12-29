#!/bin/sh
# Run before the collector takes the file lock. Duckpack adds the primary key.
set -eu
project=${1:?schema directory}
: "${DB:?}"
if [ -s "$DB" ]; then
    legacy=$(duckdb -batch -bail -noheader -list "$DB" "
        SELECT count(*) FROM information_schema.tables
        WHERE table_schema='main' AND table_name='reports'
          AND NOT EXISTS (SELECT 1 FROM information_schema.columns
                          WHERE table_schema='main' AND table_name='reports' AND column_name='id')")
    if [ "$legacy" = 1 ]; then
        # UUIDv7 stores Unix milliseconds in its first 48 bits. Keep the random suffix.
        duckdb -batch -bail "$DB" <<'SQL'
BEGIN;
ALTER TABLE reports ADD COLUMN id UUID DEFAULT uuidv7();
UPDATE reports SET id = (
    lpad(hex(epoch_ms(received_at)), 12, '0') ||
    right(replace(id::VARCHAR, '-', ''), 20)
)::UUID;
COMMIT;
SQL
    fi
fi
exec duckpack apply --project-dir "$project" --db "$DB" --auto-approve
