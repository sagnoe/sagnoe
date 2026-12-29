#!/bin/sh
# Exercise both first install and upgrade from the original reports table.
set -eu
export DB="${1:?temporary directory}/legacy.duckdb"
duckdb -batch -bail "$DB" <<'SQL'
CREATE TABLE projects (id VARCHAR PRIMARY KEY, site_origin VARCHAR NOT NULL);
CREATE TABLE reports (project_id VARCHAR NOT NULL REFERENCES projects(id),
    received_at TIMESTAMPTZ NOT NULL DEFAULT current_timestamp,
    type VARCHAR NOT NULL, age BIGINT, origin VARCHAR NOT NULL, body VARCHAR);
INSERT INTO projects VALUES ('demo', 'https://shop.test');
INSERT INTO reports(project_id, received_at, type, origin)
SELECT 'demo', to_timestamp(1700000000 + i // 2), 'crash', 'https://shop.test'
FROM range(1000) t(i);
SQL
sh runtime/apply-schema.sh .
duckdb -batch -bail "$DB" "SELECT error('wrong report IDs') FROM reports HAVING count(DISTINCT id) <> 1000 OR NOT bool_and(uuid_extract_timestamp(id) = received_at);"
before=$(duckdb -noheader -list "$DB" "SELECT hash(list(id ORDER BY id)) FROM reports")
sh runtime/apply-schema.sh .
after=$(duckdb -noheader -list "$DB" "SELECT hash(list(id ORDER BY id)) FROM reports")
test "$before" = "$after"
