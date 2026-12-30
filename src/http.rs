use crate::storage::{self, BatchOutcome, Submission};
use axum::{
    Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, NoContent, Response},
    routing::{get, post},
};
use duckdb::Connection;
use serde_json::Value;
use std::{
    num::NonZeroU32,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};
use tower_governor::{GovernorLayer, governor::GovernorConfigBuilder};

const MAX_BODY_BYTES: usize = 64 * 1024;
const MAX_BATCH_SIZE: usize = 256;
const MAX_PENDING_WRITES: usize = 32;
const REPORT_MEDIA_TYPE: &str = "application/reports+json";

struct PendingWrite {
    request: Submission,
    reply: oneshot::Sender<BatchOutcome>,
    permit: OwnedSemaphorePermit,
}

struct Collector {
    database: Arc<Mutex<Connection>>,
    writes: mpsc::Sender<PendingWrite>,
    write_slots: Arc<Semaphore>,
    probe_slot: Arc<Semaphore>,
}

pub fn router(database: Connection, requests_per_second: NonZeroU32) -> Router {
    let users = std::env::var_os("DASHBOARD_USERS");
    let dashboard = crate::dashboard::routes(
        &database,
        users
            .as_ref()
            .map(|value| value.to_str().unwrap_or_default()),
        std::env::var("DASHBOARD_PASSWORD").ok().as_deref(),
    );
    let database = Arc::new(Mutex::new(database));
    let (writes, queue) = mpsc::channel(MAX_PENDING_WRITES);
    let writer_db = database.clone();
    std::thread::spawn(move || write_batches(writer_db, queue));
    let collector = Arc::new(Collector {
        database,
        writes,
        write_slots: Arc::new(Semaphore::new(MAX_PENDING_WRITES)),
        probe_slot: Arc::new(Semaphore::new(1)),
    });

    // Use the TCP peer IP. Both report routes share one second of burst capacity.
    let rate = requests_per_second.get();
    let config = GovernorConfigBuilder::default()
        .period(Duration::from_secs(1) / rate)
        .burst_size(rate)
        .methods(vec![Method::POST])
        .finish()
        .expect("validated MAX_RPS");

    // Forget idle IPs and stop cleanup when the router is dropped.
    let weak = Arc::downgrade(config.limiter());
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(60)).await;
            let Some(limiter) = weak.upgrade() else {
                break;
            };
            limiter.retain_recent();
        }
    });

    Router::new()
        .route("/{project_id}/reports", post(collect).options(preflight))
        .route(
            "/test/{project_id}/reports",
            post(collect)
                .options(preflight)
                .layer(axum::Extension(TestEndpoint)),
        )
        .route_layer(GovernorLayer::new(config))
        .route("/livez", get(|| async { probe_response(true) }))
        .route("/readyz", get(readiness))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(axum::middleware::map_response(allow_cross_origin))
        .with_state(collector)
        .merge(crate::public::routes())
        .merge(dashboard)
}

fn write_batches(database: Arc<Mutex<Connection>>, mut queue: mpsc::Receiver<PendingWrite>) {
    let mut pending = Vec::with_capacity(MAX_PENDING_WRITES);
    // Wait for one request, then take everything already waiting. No timer.
    while queue.blocking_recv_many(&mut pending, MAX_PENDING_WRITES) > 0 {
        let (requests, callers): (Vec<_>, Vec<_>) = pending
            .drain(..)
            .map(|write| (write.request, (write.reply, write.permit)))
            .unzip();
        let result = storage::store(&mut database.lock().unwrap(), requests);
        let Ok(outcomes) = result else {
            // Dropping the replies makes every caller return 500 on rollback.
            eprintln!("report storage failed");
            continue;
        };
        for ((reply, _permit), outcome) in callers.into_iter().zip(outcomes) {
            let _ = reply.send(outcome);
        }
    }
}

fn probe_response(healthy: bool) -> impl IntoResponse {
    let (status, body) = if healthy {
        (StatusCode::OK, "ok\n")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "not ready\n")
    };
    (status, [(header::CACHE_CONTROL, "no-store")], body)
}

async fn readiness(State(collector): State<Arc<Collector>>) -> impl IntoResponse {
    let ready = tokio::time::timeout(Duration::from_secs(1), storage_ready(collector))
        .await
        .unwrap_or(false);
    probe_response(ready)
}

async fn storage_ready(collector: Arc<Collector>) -> bool {
    // Only one probe can block on DuckDB, even if its HTTP request times out.
    let Ok(permit) = collector.probe_slot.clone().acquire_owned().await else {
        return false;
    };
    if collector.writes.is_closed() || collector.write_slots.available_permits() == 0 {
        return false;
    }
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        collector
            .database
            .lock()
            .is_ok_and(|db| storage::check_schema(&db).is_ok())
    })
    .await
    .unwrap_or(false)
}

#[derive(Clone)]
struct TestEndpoint;

fn bearer_key(headers: &HeaderMap) -> Result<String, StatusCode> {
    let mut credentials = headers.get_all(header::AUTHORIZATION).iter();
    let (scheme, key) = credentials
        .next()
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .ok_or(StatusCode::UNAUTHORIZED)?;
    if credentials.next().is_some()
        || !scheme.eq_ignore_ascii_case("Bearer")
        || key.len() != 64
        || !key.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(key.to_owned())
}

async fn collect(
    State(collector): State<Arc<Collector>>,
    Path(project_id): Path<String>,
    test: Option<axum::Extension<TestEndpoint>>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<NoContent, StatusCode> {
    let test_key = test.map(|_| bearer_key(&headers)).transpose()?;
    let is_test = test_key.is_some();
    let items = parse_batch(&headers, &body, is_test)?;
    let permit = collector
        .write_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

    // The writer holds the slot through commit, even if the client disconnects.
    let (reply, result) = oneshot::channel();
    let request = Submission {
        project_id,
        test_key,
        items,
    };
    collector
        .writes
        .try_send(PendingWrite {
            request,
            reply,
            permit,
        })
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

    match result.await {
        Ok(BatchOutcome::Stored(0)) => Err(StatusCode::UNPROCESSABLE_ENTITY),
        Ok(BatchOutcome::Stored(_)) => Ok(NoContent),
        Ok(BatchOutcome::UnknownProject) if is_test => Err(StatusCode::UNAUTHORIZED),
        Ok(BatchOutcome::UnknownProject) => Err(StatusCode::NOT_FOUND),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

fn parse_batch(
    headers: &HeaderMap,
    body: &[u8],
    allow_legacy: bool,
) -> Result<Vec<Value>, StatusCode> {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .ok_or(StatusCode::UNSUPPORTED_MEDIA_TYPE)?;
    let media_type = content_type.split(';').next().unwrap_or_default().trim();
    if allow_legacy && media_type.eq_ignore_ascii_case("application/csp-report") {
        let value = serde_json::from_slice(body).map_err(|_| StatusCode::BAD_REQUEST)?;
        let item = crate::report::legacy_csp(value).ok_or(StatusCode::BAD_REQUEST)?;
        return Ok(vec![item]);
    }
    if !media_type.eq_ignore_ascii_case(REPORT_MEDIA_TYPE) {
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    let items: Vec<Value> = serde_json::from_slice(body).map_err(|_| StatusCode::BAD_REQUEST)?;
    if items.len() > MAX_BATCH_SIZE {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    Ok(items)
}

async fn preflight(test: Option<axum::Extension<TestEndpoint>>) -> impl IntoResponse {
    let allowed = if test.is_some() {
        "content-type, authorization"
    } else {
        "content-type"
    };
    (
        StatusCode::NO_CONTENT,
        [
            (header::ACCESS_CONTROL_ALLOW_METHODS, "POST"),
            (header::ACCESS_CONTROL_ALLOW_HEADERS, allowed),
        ],
    )
}

async fn allow_cross_origin(mut response: Response) -> Response {
    if response.status() == StatusCode::UNAUTHORIZED {
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    }
    response.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{item, trial_database};

    #[test]
    fn rejects_each_invalid_credential_independently() {
        let key = "a".repeat(64);
        for value in [
            format!("Basic {key}"),
            format!("Bearer {key}0"),
            format!("Bearer {}", "Z".repeat(64)),
        ] {
            let mut headers = HeaderMap::new();
            headers.insert(header::AUTHORIZATION, value.parse().unwrap());
            assert_eq!(bearer_key(&headers), Err(StatusCode::UNAUTHORIZED));
        }
        let mut headers = HeaderMap::new();
        for _ in 0..2 {
            headers.append(
                header::AUTHORIZATION,
                format!("Bearer {key}").parse().unwrap(),
            );
        }
        assert_eq!(bearer_key(&headers), Err(StatusCode::UNAUTHORIZED));
    }

    #[tokio::test]
    async fn closed_writer_and_full_queue_each_fail_readiness() {
        let (writes, queue) = mpsc::channel(1);
        let collector = Arc::new(Collector {
            database: Arc::new(Mutex::new(trial_database())),
            writes,
            write_slots: Arc::new(Semaphore::new(1)),
            probe_slot: Arc::new(Semaphore::new(1)),
        });
        let slot = collector.write_slots.clone().try_acquire_owned().unwrap();
        assert!(!storage_ready(collector.clone()).await);
        drop(slot);
        assert!(storage_ready(collector.clone()).await);
        drop(queue);
        assert!(!storage_ready(collector).await);
    }

    fn queue_write(
        writes: &mpsc::Sender<PendingWrite>,
        slots: &Arc<Semaphore>,
        project: &str,
        test_key: Option<String>,
        items: Vec<Value>,
    ) -> oneshot::Receiver<BatchOutcome> {
        let (reply, result) = oneshot::channel();
        writes
            .try_send(PendingWrite {
                request: Submission {
                    project_id: project.into(),
                    test_key,
                    items,
                },
                reply,
                permit: slots.clone().try_acquire_owned().unwrap(),
            })
            .unwrap();
        result
    }

    fn drain_and_stop(db: Arc<Mutex<Connection>>, queue: mpsc::Receiver<PendingWrite>) {
        let (done, stopped) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            write_batches(db, queue);
            done.send(()).unwrap();
        });
        stopped
            .recv_timeout(Duration::from_secs(5))
            .expect("writer must stop after draining a closed queue");
    }

    #[test]
    fn queued_requests_share_a_commit_but_keep_their_own_access_and_outcomes() {
        let db = Arc::new(Mutex::new(trial_database()));
        let (writes, queue) = mpsc::channel(6);
        let slots = Arc::new(Semaphore::new(6));
        let report = item("csp-violation");
        let submit = |id, key, items| queue_write(&writes, &slots, id, key, items);
        let normal = submit("demo", None, vec![report.clone(), report.clone()]);
        let trial = submit("trial", Some("a".repeat(64)), vec![report.clone()]);
        let wrong = submit("trial", Some("b".repeat(64)), vec![report.clone()]);
        let public = submit("trial", None, vec![report.clone()]);
        let empty = submit("demo", None, vec![Value::Null]);
        drop(submit("demo", None, vec![report]));
        assert_eq!(slots.available_permits(), 0);

        // Prefill the channel to exercise one group without timing assumptions.
        drop(writes);
        drain_and_stop(db.clone(), queue);
        assert_eq!(slots.available_permits(), 6);
        assert_eq!(normal.blocking_recv().unwrap(), BatchOutcome::Stored(2));
        assert_eq!(trial.blocking_recv().unwrap(), BatchOutcome::Stored(1));
        assert_eq!(wrong.blocking_recv().unwrap(), BatchOutcome::UnknownProject);
        assert_eq!(
            public.blocking_recv().unwrap(),
            BatchOutcome::UnknownProject
        );
        assert_eq!(empty.blocking_recv().unwrap(), BatchOutcome::Stored(0));
        let counts: (i64, i64, i64) = db
            .lock()
            .unwrap()
            .query_row(
                "SELECT count(*), count(*) FILTER (WHERE project_id='trial'),
                        count(DISTINCT received_at) FROM reports",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(counts, (4, 1, 1));
    }

    #[test]
    fn failed_commit_leaves_no_rows_or_success_replies() {
        let database = trial_database();
        database
            .execute_batch("CREATE UNIQUE INDEX one_per_project ON reports(project_id)")
            .unwrap();
        let db = Arc::new(Mutex::new(database));
        let (writes, queue) = mpsc::channel(2);
        let slots = Arc::new(Semaphore::new(2));
        let first = queue_write(&writes, &slots, "demo", None, vec![item("crash")]);
        let second = queue_write(&writes, &slots, "demo", None, vec![item("crash")]);
        drop(writes);
        drain_and_stop(db.clone(), queue);
        assert!(first.blocking_recv().is_err());
        assert!(second.blocking_recv().is_err());
        assert_eq!(slots.available_permits(), 2);
        let count: i64 = db
            .lock()
            .unwrap()
            .query_row("SELECT count(*) FROM reports", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 0);
    }
}
