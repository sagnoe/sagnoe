use crate::report;
use duckdb::{Connection, Result, params};
use serde_json::Value;
use std::collections::{HashMap, hash_map::Entry};

pub fn open(path: &str) -> Result<Connection> {
    let database = Connection::open(path)?;
    database.execute_batch(
        "SET enable_external_access=false;
         SET autoinstall_known_extensions=false;
         SET autoload_known_extensions=false;",
    )?;

    check_schema(&database)?;
    Ok(database)
}

// Validate the required tables and columns without scanning or changing any rows.
pub fn check_schema(database: &Connection) -> Result<()> {
    database.prepare("SELECT id, site_origin FROM projects")?;
    database.prepare("SELECT project_id, key_hash, expires_at FROM report_tests")?;
    database.prepare("SELECT id, received_at, project_id, type, age, origin, body FROM reports")?;
    Ok(())
}

pub struct Submission {
    pub project_id: String,
    pub test_key: Option<String>,
    pub items: Vec<Value>,
}

#[derive(Debug, PartialEq)]
pub enum BatchOutcome {
    UnknownProject,
    Stored(usize),
}

fn project_origin(
    database: &Connection,
    project_id: &str,
    test_key: Option<&str>,
) -> Result<Option<String>> {
    // A test project can never receive unauthenticated traffic on the normal route.
    let project = match test_key {
        Some(key) => database.query_row(
            "SELECT site_origin FROM projects JOIN report_tests ON id = project_id
             WHERE id = ? AND site_origin = '*' AND key_hash = sha256(?)
               AND expires_at > current_timestamp",
            [project_id, key],
            |row| row.get(0),
        ),
        None => database.query_row(
            "SELECT site_origin FROM projects WHERE id = ? AND site_origin <> '*'",
            [project_id],
            |row| row.get(0),
        ),
    };
    match project {
        Ok(origin) => Ok(Some(origin)),
        Err(duckdb::Error::QueryReturnedNoRows) => Ok(None),
        Err(error) => Err(error),
    }
}

fn paths_enabled(projects: &str, id: &str) -> bool {
    !id.is_empty() && projects.split(',').any(|project| project.trim() == id)
}

#[test]
fn resource_paths_require_explicit_project_membership() {
    assert!(paths_enabled("shop, blog", "blog"));
    assert!(!paths_enabled("shop, blog", "sho"));
    assert!(!paths_enabled("", "shop"));
    assert!(!paths_enabled("", ""));
}

// One transaction per group, one outcome per request in queue order.
pub fn store(
    database: &mut Connection,
    mut requests: Vec<Submission>,
) -> Result<Vec<BatchOutcome>> {
    let transaction = database.transaction()?;
    let mut outcomes = Vec::with_capacity(requests.len());
    {
        let mut batch = transaction
            .appender_with_columns("reports", &["project_id", "type", "age", "origin", "body"])?;
        // Never reuse an access check across credentials or transactions.
        let mut origins = HashMap::new();
        let paths = std::env::var("CSP_PATH_PROJECTS").unwrap_or_default();
        let pages = std::env::var("CSP_PAGE_PROJECTS").unwrap_or_default();
        for request in &mut requests {
            let id = request.project_id.as_str();
            let key = request.test_key.as_deref();
            let origin = match origins.entry((id, key)) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(project_origin(&transaction, id, key)?),
            };
            let Some(origin) = origin else {
                outcomes.push(BatchOutcome::UnknownProject);
                continue;
            };
            let keep_path = paths_enabled(&paths, id);
            let keep_page = origin != "*" && paths_enabled(&pages, id);
            let mut stored = 0;
            for item in request.items.drain(..) {
                if let Some(report) = report::parse(item, origin, keep_path, keep_page) {
                    batch.append_row(params![
                        id,
                        report.kind,
                        report.age,
                        report.origin,
                        report.body
                    ])?;
                    stored += 1;
                }
            }
            outcomes.push(BatchOutcome::Stored(stored));
        }
        batch.flush()?;
    }
    transaction.commit()?;
    // Browser tests reopen DuckDB after the post-commit counts arrive.
    if std::env::var_os("LOG_COUNTS").is_some() {
        for outcome in &outcomes {
            if let BatchOutcome::Stored(count) = outcome {
                println!("stored={count}");
            }
        }
    }
    Ok(outcomes)
}
