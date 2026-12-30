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
    verify_dashboard(&client, &url).await;
}

async fn verify_dashboard(client: &Client, url: &str) {
    let accounts: Value = serde_json::from_str(include_str!("../fixtures/dashboard.json")).unwrap();
    let dashboard =
        format!("{url}/dashboard?project=Store&range=day&status=Reported&q=cdn.example");
    let other = client.get(&dashboard).send().await.unwrap();
    assert_eq!(other.status(), 401);
    let load = |index: usize| {
        let user = &accounts[index];
        client.get(&dashboard).basic_auth(
            user["username"].as_str().unwrap(),
            user["password"].as_str(),
        )
    };
    // Wait for the collector's next snapshot, not a fixed delay.
    tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let response = load(0).send().await.unwrap();
            assert_eq!(response.status(), 200);
            assert_eq!(response.headers()["cache-control"], "private, no-store");
            let html = response.text().await.unwrap();
            if html.contains(">2 reports<") {
                assert!(html.contains("shop.example") && !html.contains("secret"));
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
    })
    .await
    .expect("Missing stored reports on the dashboard");
    for index in [0, 1] {
        let response = load(index)
            .header("hx-request-type", "partial")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        let html = response.text().await.unwrap();
        assert!(!html.contains("<html"));
        assert_eq!(html.contains("shop.example"), index == 0);
        assert_eq!(html.contains("No matching reports"), index == 1);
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
