use crate::{http, max_rps, report};
use axum::{
    Extension, Router,
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode},
};
use duckdb::Connection;
use serde_json::json;
use std::{net::SocketAddr, num::NonZeroU32};
use tower::ServiceExt;

const MIME: &str = "application/reports+json";
const PROJECT_ORIGIN: &str = "https://shop.test";

fn router(db: Connection, rate: u32) -> Router {
    let peer = SocketAddr::from(([127, 0, 0, 1], 8080));
    http::router(db, NonZeroU32::new(rate).unwrap()).layer(Extension(ConnectInfo(peer)))
}

fn database() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("../tables/schema.sql"))
        .unwrap();
    db.execute_batch("INSERT INTO projects VALUES ('demo','https://shop.test')")
        .unwrap();
    db
}

pub(super) fn item(kind: &str) -> serde_json::Value {
    json!({
        "url": "https://shop.test/private?key=secret",
        "type": kind,
        "age": 0,
        "body": {
            "id": "Example",
            "message": "secret",
            "effectiveDirective": "script-src-elem",
            "blockedURL": "https://user:pass@cdn.test/private?secret",
            "sourceFile": "data:text/plain,secret",
            "sample": "secret",
            "lineNumber": 3,
            "disposition": "report",
            "reason": "oom",
            "featureId": "camera",
            "type": "tcp.reset",
            "server_ip": "private"
        }
    })
}

#[test]
fn keeps_only_allowed_fields_for_each_report_type() {
    for (kind, expected) in [
        (
            "csp-violation",
            json!({
                "effectiveDirective": "script-src-elem",
                "blockedURL": "https://cdn.test",
                "sourceFile": "data",
                "lineNumber": 3,
                "disposition": "report"
            }),
        ),
        (
            "deprecation",
            json!({"id":"Example","lineNumber":3,"sourceFile":"data"}),
        ),
        (
            "intervention",
            json!({"id":"Example","lineNumber":3,"sourceFile":"data"}),
        ),
        (
            "permissions-policy-violation",
            json!({"featureId":"camera","lineNumber":3,"sourceFile":"data","disposition":"report"}),
        ),
        ("network-error", json!({"type":"tcp.reset"})),
        ("crash", json!({"reason":"oom"})),
        (
            "coep",
            json!({"type":"tcp.reset","blockedURL":"https://cdn.test","disposition":"report"}),
        ),
        (
            "coop",
            json!({"type":"tcp.reset","blockedURL":"https://cdn.test","disposition":"report"}),
        ),
    ] {
        let row = report::parse(item(kind), PROJECT_ORIGIN, false, false).unwrap();
        assert_eq!(row.kind, kind);
        assert_eq!(row.age, Some(0));
        assert_eq!(row.body.unwrap(), expected.to_string());
    }
    assert!(
        report::parse(item("future-v2"), PROJECT_ORIGIN, false, false)
            .unwrap()
            .body
            .is_none()
    );
}

#[test]
fn validates_envelope() {
    let parse = |value| report::parse(value, PROJECT_ORIGIN, false, false);
    for kind in ["", "a b", "a/b", &"x".repeat(65)] {
        assert!(parse(item(kind)).is_none())
    }
    for kind in ["a", "a_b.c-0", &"x".repeat(64)] {
        assert!(parse(item(kind)).is_some())
    }
    for (field, invalid_value) in [
        ("age", json!(-1)),
        ("age", json!(u64::MAX)),
        ("body", json!([])),
        ("url", json!("https://shop.test.evil")),
        ("url", json!("https://shop.test:8443")),
    ] {
        let mut envelope = item("future");
        envelope[field] = invalid_value;
        assert!(parse(envelope).is_none(), "{field}");
    }
    let mut envelope = item("crash");
    envelope["url"] = json!("http://shop.test");
    assert!(report::parse(envelope, "http://shop.test", false, false).is_none());
}

#[test]
fn strips_sensitive_resource_details_and_ignores_invalid_fields() {
    for (raw, expected) in [
        ("inline", Some("inline")),
        ("chrome-extension://abc/script", Some("chrome-extension")),
        ("blob:https://a/b", Some("blob")),
        ("javascript:alert(1)", None),
        ("???", None),
    ] {
        let mut envelope = item("csp-violation");
        envelope["body"] = json!({
            "blockedURL": raw,
            "statusCode": "private",
            "disposition": {"key": "secret"}
        });
        let report = report::parse(envelope, PROJECT_ORIGIN, false, false).unwrap();
        let expected_body = expected.map_or(json!({}), |url| json!({"blockedURL": url}));
        assert_eq!(report.body.unwrap(), expected_body.to_string(), "{raw}");
    }
}

async fn probe(app: &Router, path: &str) -> StatusCode {
    let request = Request::get(path).body(Body::empty()).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.headers()["cache-control"], "no-store");
    response.status()
}

#[tokio::test]
async fn only_readiness_depends_on_the_schema() {
    let db = database();
    let admin = db.try_clone().unwrap();
    let app = router(db, 100);
    assert_eq!(probe(&app, "/readyz").await, StatusCode::OK);
    admin.execute_batch("DROP TABLE reports").unwrap();
    assert_eq!(probe(&app, "/livez").await, StatusCode::OK);
    assert_eq!(
        probe(&app, "/readyz").await,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
async fn probes_are_independent_of_the_report_rate_limit() {
    let app = router(database(), 1);
    assert_eq!(probe(&app, "/livez").await, StatusCode::OK);
    assert_eq!(probe(&app, "/readyz").await, StatusCode::OK);
    let batch = json!([item("crash")]).to_string();
    assert_eq!(send(&app, batch, MIME).await, StatusCode::NO_CONTENT);
    assert_eq!(probe(&app, "/readyz").await, StatusCode::OK);
}

async fn send(app: &Router, body: String, mime: &str) -> StatusCode {
    app.clone()
        .oneshot(
            Request::post("/demo/reports")
                .header("content-type", mime)
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
}

#[tokio::test]
async fn mixed_batch_keeps_valid_reports_and_unknown_type_metadata() {
    let db = database();
    let reader = db.try_clone().unwrap();
    let app = router(db, 100);
    let batch = json!([item("crash"), {}, item("future"), item("crash")]).to_string();
    assert_eq!(
        send(&app, batch, "Application/Reports+JSON; charset=utf-8").await,
        StatusCode::NO_CONTENT
    );
    let stored: i64 = reader
        .query_row(
            "SELECT count(*) FROM reports
             WHERE origin='https://shop.test' AND project_id='demo' AND age=0",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(stored, 3);
    let unknown: i64 = reader
        .query_row(
            "SELECT count(*) FROM reports WHERE body IS NULL AND type='future'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(unknown, 1);
}

#[tokio::test]
async fn rejects_malformed_empty_and_oversized_batches() {
    let app = router(database(), 100);
    for (body, status) in [
        ("{}".into(), 400),
        ("[".into(), 400),
        ("[]".into(), 422),
        (" ".repeat(65536), 400),
        (" ".repeat(65537), 413),
        (json!(vec![0; 256]).to_string(), 422),
        (json!(vec![0; 257]).to_string(), 413),
    ] {
        assert_eq!(send(&app, body, MIME).await.as_u16(), status);
    }
    assert_eq!(
        send(&app, "[]".into(), "application/csp-report").await,
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
}

#[tokio::test]
async fn requires_content_type_and_a_registered_project() {
    let app = router(database(), 100);
    let missing_type = Request::post("/demo/reports")
        .body(Body::from("[]"))
        .unwrap();
    let unknown_project = Request::post("/unknown/reports")
        .header("content-type", MIME)
        .body(Body::from("[]"))
        .unwrap();
    assert_eq!(
        app.clone().oneshot(missing_type).await.unwrap().status(),
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    assert_eq!(
        app.oneshot(unknown_project).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
}

const TRIAL: &str = "/test/trial/reports";

pub(super) fn trial_database() -> Connection {
    let db = database();
    db.execute_batch(
        "INSERT INTO projects VALUES ('trial', '*'), ('unconfigured', '*');
         INSERT INTO report_tests VALUES
            ('trial', sha256(repeat('a', 64)), to_timestamp(epoch(current_timestamp) + 3600));",
    )
    .unwrap();
    db
}

fn trial_project() -> (Router, Connection, String) {
    let db = trial_database();
    let reader = db.try_clone().unwrap();
    (
        router(db, 100),
        reader,
        format!("Bearer {}", "a".repeat(64)),
    )
}

async fn submit(
    app: &Router,
    url: &str,
    auth: &str,
    mime: &str,
    value: &serde_json::Value,
) -> StatusCode {
    let mut request = Request::post(url).header("content-type", mime);
    if !auth.is_empty() {
        request = request.header("authorization", auth);
    }
    let response = app
        .clone()
        .oneshot(request.body(Body::from(value.to_string())).unwrap())
        .await
        .unwrap();
    if response.status() == StatusCode::UNAUTHORIZED {
        assert_eq!(response.headers()["www-authenticate"], "Bearer");
    }
    response.status()
}

#[tokio::test]
async fn test_reports_require_the_right_project_and_an_active_key() {
    let (app, reader, key) = trial_project();
    let batch = json!([item("csp-violation")]);
    let wrong = format!("Bearer {}", "b".repeat(64));
    for auth in ["", "Basic abc", "Bearer short", &wrong] {
        assert_eq!(
            submit(&app, TRIAL, auth, MIME, &batch).await,
            StatusCode::UNAUTHORIZED
        );
    }
    for (url, expected) in [
        ("/trial/reports", StatusCode::NOT_FOUND),
        ("/unconfigured/reports", StatusCode::NOT_FOUND),
        ("/test/unconfigured/reports", StatusCode::UNAUTHORIZED),
        ("/test/demo/reports", StatusCode::UNAUTHORIZED),
    ] {
        assert_eq!(submit(&app, url, &key, MIME, &batch).await, expected);
    }
    reader
        .execute_batch("UPDATE report_tests SET expires_at = current_timestamp")
        .unwrap();
    assert_eq!(
        submit(&app, TRIAL, &key, MIME, &batch).await,
        StatusCode::UNAUTHORIZED
    );
    let count: i64 = reader
        .query_row("SELECT count(*) FROM reports", [], |row| row.get(0))
        .unwrap();
    assert_eq!(count, 0);
}

#[tokio::test]
async fn test_reports_keep_only_https_origins_in_both_formats() {
    let (app, reader, key) = trial_project();
    let legacy = json!({"csp-report": {
        "document-uri": "https://other.test:9443/account?secret",
        "blocked-uri": "https://cdn.test/private?secret",
        "effective-directive": "script-src-elem",
        "source-file": "https://other.test:9443/private",
        "script-sample": "secret", "referrer": "secret", "original-policy": "secret"
    }});
    let batch = json!([item("csp-violation")]);
    let mut invalid = batch.clone();
    invalid[0]["url"] = json!("http://shop.test");
    assert_eq!(
        submit(&app, TRIAL, &key, MIME, &invalid).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    invalid[0]["url"] = json!("https://other.test");
    assert_eq!(
        submit(&app, "/demo/reports", &key, MIME, &invalid).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let csp = "application/csp-report";
    assert_eq!(
        submit(&app, "/demo/reports", &key, csp, &legacy).await,
        StatusCode::UNSUPPORTED_MEDIA_TYPE
    );
    assert_eq!(
        submit(&app, TRIAL, &key, csp, &batch).await,
        StatusCode::BAD_REQUEST
    );
    for (mime, body) in [(MIME, &batch), (csp, &legacy)] {
        assert_eq!(
            submit(&app, TRIAL, &key, mime, body).await,
            StatusCode::NO_CONTENT
        );
    }
    let (total, clean, origins): (i64, i64, String) = reader
        .query_row(
            "SELECT count(*), count(*) FILTER (WHERE project_id='trial' AND type='csp-violation'
                AND body LIKE '%script-src-elem%' AND body LIKE '%https://cdn.test%'
                AND body NOT LIKE '%secret%' AND body NOT LIKE '%private%'),
                string_agg(origin, ',' ORDER BY origin) FROM reports",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    assert_eq!((total, clean), (2, 2));
    assert_eq!(origins, "https://other.test:9443,https://shop.test");
}

#[test]
fn max_rps_defaults_to_one_million_and_requires_a_valid_rate() {
    assert_eq!(max_rps(None).unwrap().get(), 1_000_000);
    assert_eq!(max_rps(Some("40")).unwrap().get(), 40);
    for value in ["0", "-1", "", "off", "1000000001"] {
        assert!(max_rps(Some(value)).is_err());
    }
}

#[tokio::test]
async fn report_routes_share_a_quota_per_peer_ip() {
    let app = http::router(database(), NonZeroU32::MIN);
    let post = async |peer: &str, forwarded: &str, path: &str| {
        let request = Request::post(path)
            .extension(ConnectInfo(peer.parse::<SocketAddr>().unwrap()))
            .header("x-forwarded-for", forwarded)
            .header("content-type", MIME)
            .body(Body::from("[]"))
            .unwrap();
        app.clone().oneshot(request).await.unwrap().status()
    };
    assert_eq!(
        post("192.0.2.1:1000", "192.0.2.9", "/demo/reports").await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        post("192.0.2.1:2000", "192.0.2.8", "/test/demo/reports").await,
        StatusCode::TOO_MANY_REQUESTS
    );
    for peer in ["192.0.2.2:1000", "[2001:db8::1]:1000"] {
        assert_eq!(
            post(peer, "192.0.2.9", "/test/demo/reports").await,
            StatusCode::UNAUTHORIZED
        );
    }
}

#[tokio::test]
async fn allows_cross_origin_preflight() {
    let app = router(database(), 1);
    send(&app, "[]".into(), MIME).await;
    let response = app
        .oneshot(
            Request::builder()
                .method("OPTIONS")
                .uri("/demo/reports")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(response.headers()["access-control-allow-origin"], "*");
    assert_eq!(response.headers()["access-control-allow-methods"], "POST");
}

#[tokio::test]
async fn rejected_batches_also_count_toward_the_rate_limit() {
    let app = router(database(), 1);
    assert_eq!(
        send(&app, "[]".into(), MIME).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        send(&app, "[]".into(), MIME).await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[test]
fn resource_paths_are_opt_in_and_never_come_from_the_page_or_source_file() {
    for (raw, expected) in [
        (
            "https://user:pass@cdn.test/assets/style.css?v=private#frag",
            Some("/assets/style.css"),
        ),
        ("https://cdn.test", None),
        ("https://cdn.test/", None),
        ("inline", None),
        ("data:text/plain,private", None),
        ("chrome-extension://private/a.js", None),
    ] {
        let legacy = json!({"csp-report": {
            "document-uri": "https://shop.test/private",
            "source-file": "https://shop.test/private.js",
            "effective-directive": "style-src-elem",
            "blocked-uri": raw
        }});
        let envelope = report::legacy_csp(legacy).unwrap();
        for enabled in [false, true] {
            let report = report::parse(envelope.clone(), PROJECT_ORIGIN, enabled, false).unwrap();
            let body = report.body.unwrap();
            assert!(!body.contains("private") && !body.contains("pass") && !body.contains("frag"));
            let parsed: serde_json::Value = serde_json::from_str(&body).unwrap();
            assert_eq!(
                parsed["resourcePath"].as_str(),
                if enabled { expected } else { None }
            );
        }
    }
}

#[test]
fn report_ids_are_unique_across_batches() {
    let mut db = database();
    for _ in 0..2 {
        store_batch(&mut db);
    }
    let ids: i64 = db
        .query_row(
            "SELECT count(DISTINCT id) FROM reports WHERE uuid_extract_version(id) = 7",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(ids, 6);
}

fn store_batch(db: &mut Connection) {
    crate::storage::store(
        db,
        vec![crate::storage::Submission {
            project_id: "demo".into(),
            test_key: None,
            items: vec![item("csp-violation"); 3],
        }],
    )
    .unwrap();
}

#[test]
#[ignore = "requires a locally installed DuckDB fts extension"]
fn incremental_search_tracks_appender_batches() {
    let dir = std::env::temp_dir().join(format!("noe-fts-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("search.duckdb");
    {
        let mut db = Connection::open(&path).unwrap();
        db.execute_batch(include_str!("../tables/schema.sql"))
            .unwrap();
        db.execute_batch("INSERT INTO projects VALUES ('demo','https://shop.test')")
            .unwrap();
        store_batch(&mut db);
        db.execute_batch(
            "LOAD fts;
             PRAGMA create_fts_index('reports','id','body',incremental=true);",
        )
        .unwrap();
    }
    for expected in [6_i64, 9] {
        let mut db = Connection::open(&path).unwrap();
        db.execute_batch(
            "LOAD fts;
             SET enable_external_access=false;
             SET autoinstall_known_extensions=false;
             SET autoload_known_extensions=false;",
        )
        .unwrap();
        store_batch(&mut db);
        let matches: i64 = db.query_row(
            "SELECT count(*) FROM reports WHERE fts_main_reports.match_bm25(id,'cdn') IS NOT NULL",
            [], |row| row.get(0),
        ).unwrap();
        assert_eq!(matches, expected);
    }
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn page_paths_and_rules_are_sanitized_for_both_report_formats() {
    let policy =
        "script-src 'self'; style-src 'nonce-private'; report-uri https://collector.test/secret";
    let url = "https://user:pass@shop.test/checkout?secret#fragment";
    let modern = json!({"url":url,"type":"csp-violation","body":{
        "effectiveDirective":"script-src-elem","originalPolicy":policy,"pagePath":"/forged","rule":"ignored"
    }});
    let legacy = report::legacy_csp(json!({"csp-report":{
        "document-uri":url,"effective-directive":"script-src-elem",
        "original-policy":policy.replace("private","other")
    }}))
    .unwrap();
    let mut ids = std::collections::BTreeSet::new();
    for envelope in [modern, legacy] {
        for enabled in [false, true] {
            let raw = report::parse(envelope.clone(), "https://shop.test", false, enabled)
                .unwrap()
                .body
                .unwrap();
            for forbidden in [
                "pass",
                "secret",
                "fragment",
                "private",
                "nonce",
                "forged",
                "ignored",
                "collector.test",
            ] {
                assert!(!raw.contains(forbidden));
            }
            let body: serde_json::Value = serde_json::from_str(&raw).unwrap();
            assert_eq!(body["pagePath"].as_str(), enabled.then_some("/checkout"));
            assert_eq!(body["rule"], "script-src 'self'");
            ids.insert(body["policyId"].as_str().unwrap().to_string());
        }
    }
    assert_eq!(ids.len(), 1);
}
