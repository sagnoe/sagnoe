CREATE TABLE projects (
    id VARCHAR PRIMARY KEY,
    site_origin VARCHAR NOT NULL
);

CREATE TABLE report_tests (
    project_id VARCHAR PRIMARY KEY REFERENCES projects(id),
    key_hash VARCHAR NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE reports (
    id UUID PRIMARY KEY DEFAULT uuidv7(),
    project_id VARCHAR NOT NULL REFERENCES projects(id),
    received_at TIMESTAMPTZ NOT NULL DEFAULT current_timestamp,
    type VARCHAR NOT NULL,
    age BIGINT,
    origin VARCHAR NOT NULL,
    body VARCHAR
);
