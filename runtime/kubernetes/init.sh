#!/bin/sh
# Run once per pod, before the collector takes the DuckDB file lock.
set -eu
: "${DB:?}" "${PROJECT_ID:?}" "${SITE_ORIGIN:?}"
duckpack apply --project-dir /app --db "$DB" --auto-approve

# Read values as data. Do not silently change the owner of an existing project.
duckdb -batch -bail "$DB" <<'SQL'
BEGIN;
SELECT error('Use a project slug and an HTTPS origin without a path')
WHERE NOT regexp_full_match(getenv('PROJECT_ID'), '[a-zA-Z0-9_-]+')
   OR NOT regexp_full_match(getenv('SITE_ORIGIN'), 'https://[a-z0-9.-]+(:[0-9]+)?');
INSERT INTO projects VALUES (getenv('PROJECT_ID'), getenv('SITE_ORIGIN'))
ON CONFLICT DO NOTHING;
SELECT error('This project already has a different origin') FROM projects
WHERE id = getenv('PROJECT_ID') AND site_origin <> getenv('SITE_ORIGIN');
COMMIT;
SQL
