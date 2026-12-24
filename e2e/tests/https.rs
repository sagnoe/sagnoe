use duckdb::Connection;
use halt9000_e2e::{free_port, runtime};
use reqwest::{Certificate, Client};
use serde_json::{Value, json};
use std::{path::Path, time::Duration};

const ORIGIN: &str = "https://shop.example";
const REPORTS: &str = "application/reports+json";

async fn exercise_endpoint(port: u16) {
    let ca = Certificate::from_pem(include_bytes!("../fixtures/ca.pem")).unwrap();
    let client = Client::builder()
        .tls_certs_only([ca])
        .no_proxy()
        .timeout(Duration::from_secs(4))
        .build()
        .unwrap();
    let url = format!("https://127.0.0.1:{port}");
    for path in ["/livez", "/readyz"] {
        let response = client.get(format!("{url}{path}")).send().await.unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.text().await.unwrap(), "ok\n");
    }
    let endpoint = format!("{url}/shop/reports");
    let preflight = client
        .request(reqwest::Method::OPTIONS, &endpoint)
        .header("Origin", ORIGIN)
        .send()
        .await
        .unwrap();
    assert_eq!(preflight.status(), 204);

    let report = json!({
        "url": "https://shop.example/private?secret",
        "type": "csp-violation", "age": 25,
        "body": {
            "documentURL": "https://shop.example/private?secret",
            "blockedURL": "https://cdn.example/secret",
            "sourceFile": "https://shop.example/private",
            "sample": "secret", "effectiveDirective": "script-src-elem",
            "disposition": "report"
        }
    });
    let mut wrong_origin = report.clone();
    wrong_origin["url"] = json!("https://shop.example.evil/");
    let mut inline = report.clone();
    inline["body"]["blockedURL"] = json!("inline");
    let typed = |kind: &str| {
        let mut item = report.clone();
        item["type"] = json!(kind);
        item
    };
    let path = "/shop/reports";
    for (route, mime, payload, expected) in [
        (path, REPORTS, json!([wrong_origin]), 422),
        ("/shop/csp", REPORTS, json!([report]), 404),
        (path, REPORTS, json!([report]), 204),
        (
            path,
            REPORTS,
            json!([typed("deprecation"), typed("future")]),
            204,
        ),
        ("/absent/reports", REPORTS, json!([report]), 404),
        (path, REPORTS, json!({}), 400),
        (path, "application/csp-report", json!([]), 415),
        (path, REPORTS, json!(["x".repeat(66_000)]), 413),
        (
            path,
            REPORTS,
            json!([report, wrong_origin, {}, inline]),
            204,
        ),
    ] {
        let response = client
            .post(format!("{url}{route}"))
            .header("Origin", ORIGIN)
            .header("Content-Type", mime)
            .json(&payload)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), expected, "POST {route} ({mime})");
    }
}

fn verify_storage(path: &Path) {
    let db = Connection::open(path).unwrap();
    let mut statement = db
        .prepare("SELECT type, body, origin, project_id FROM reports")
        .unwrap();
    let mut rows = statement.query([]).unwrap();
    let mut blocked = Vec::new();
    let mut kinds = Vec::new();
    while let Some(row) = rows.next().unwrap() {
        let kind: String = row.get(0).unwrap();
        let body: Option<String> = row.get(1).unwrap();
        assert_eq!(row.get::<_, String>(2).unwrap(), ORIGIN);
        assert_eq!(row.get::<_, String>(3).unwrap(), "shop");
        if let Some(text) = body.as_deref() {
            assert!(!text.contains("private") && !text.contains("secret"));
        }
        match kind.as_str() {
            "future" => assert!(body.is_none()),
            "csp-violation" => {
                let value: Value = serde_json::from_str(&body.unwrap()).unwrap();
                blocked.push(value["blockedURL"].as_str().unwrap().to_owned());
            }
            "deprecation" => assert!(body.is_some()),
            _ => panic!("unexpected report {kind}"),
        }
        kinds.push(kind);
    }
    kinds.sort();
    assert_eq!(
        kinds,
        [
            "csp-violation",
            "csp-violation",
            "csp-violation",
            "deprecation",
            "future"
        ]
    );
    blocked.sort();
    assert_eq!(
        blocked,
        ["https://cdn.example", "https://cdn.example", "inline"]
    );
}

#[tokio::test]
async fn accepts_modern_batches_and_stores_sanitized_reports() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("test.duckdb");
    let port = free_port();
    let child = runtime::start(&db, ORIGIN, port).await;
    exercise_endpoint(port).await;
    runtime::stop(child).await;
    verify_storage(&db);
}
