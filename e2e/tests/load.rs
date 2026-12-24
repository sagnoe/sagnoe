use duckdb::Connection;
use halt9000_e2e::{collector, free_port, prepare_database, wait_ready};
use serde_json::{Value, json};
use std::{env, fs, io::Write, path::Path};
use tokio::process::Command;

fn stored_reports(db: &Path) -> u64 {
    let conn = Connection::open(db).unwrap();
    conn.execute_batch("CHECKPOINT").unwrap();
    conn.query_row("SELECT COUNT(*) FROM reports", [], |row| row.get(0))
        .unwrap()
}

fn project_growth(result: &mut Value, growth: u64, reports: u64, requests: u64) {
    if growth < 1 << 20 {
        result["projection"] =
            json!("Below 1 MiB growth. Increase DURATION to reduce allocation bias.");
        return;
    }
    let per_report = growth as f64 / reports as f64;
    let observed = reports as f64 / requests as f64;
    let average = env::var("REPORTS_PER_REQUEST").map_or(observed, |v| v.parse().unwrap());
    assert!(
        average > 0.0 && average <= 256.0,
        "Invalid REPORTS_PER_REQUEST"
    );
    let volume: u64 = env::var("MONTHLY_REQUESTS").map_or(1_000_000, |v| v.parse().unwrap());
    result["bytes_per_report"] = json!(per_report);
    result["bytes_per_request"] = json!(growth as f64 / requests as f64);
    result["reports_per_request"] = json!(observed);
    result["monthly_requests"] = json!(volume);
    result["assumed_reports_per_request"] = json!(average);
    result["monthly_growth_bytes"] = json!((per_report * average * volume as f64).round() as u64);
}

fn measurements(metrics: &Value, success: bool, actual: u64, baseline: u64, size: u64) -> Value {
    let requests = metrics["committed_requests"]["count"].as_u64().unwrap();
    let expected = metrics["acknowledged_reports"]["count"].as_u64().unwrap();
    let valid = success && expected == actual && actual > 0 && requests > 0;
    let growth = size - baseline;
    let replay = env::var_os("REPLAY").is_some_and(|path| !path.is_empty());
    let mut result = json!({
        "commit": env::var("MEASUREMENT_SHA").unwrap_or_else(|_| "local".into()),
        "workload": if replay { "replay" } else { "mixed-v1" },
        "passed": valid,
        "requests": metrics["http_reqs"]["count"],
        "committed_requests": requests,
        "acknowledged_reports": expected,
        "stored_reports": actual,
        "requests_per_second": metrics["http_reqs"]["rate"],
        "dropped_iterations": metrics["dropped_iterations"]["count"].as_u64().unwrap_or(0),
        "p95_ms": metrics["http_req_duration"]["p(95)"],
        "p99_ms": metrics["http_req_duration"]["p(99)"],
        "baseline_bytes": baseline,
        "final_bytes": size,
        "growth_bytes": growth,
    });
    if valid {
        project_growth(&mut result, growth, actual, requests);
    }
    result
}

fn publish(result: &Value) {
    let json = serde_json::to_string_pretty(result).unwrap();
    println!("{json}");
    if let Some(path) = env::var_os("MEASUREMENTS").filter(|p| !p.is_empty()) {
        fs::write(Path::new("..").join(path), format!("{json}\n")).unwrap();
    }
    if let Some(path) = env::var_os("GITHUB_STEP_SUMMARY").filter(|p| !p.is_empty()) {
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(Path::new("..").join(path))
            .unwrap();
        writeln!(
            file,
            "### Load and storage measurements\n\n| Metric | Value |\n|---|---:|"
        )
        .unwrap();
        for (key, value) in result.as_object().unwrap() {
            writeln!(file, "| {key} | {value} |").unwrap();
        }
    }
}

#[tokio::test]
async fn load_and_storage() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("load.duckdb");
    let summary = dir.path().join("summary.json");
    prepare_database(&db, "https://shop.test");
    let baseline = db.metadata().unwrap().len();
    let port = free_port();
    let mut child = collector(&db, port).spawn().unwrap();
    wait_ready(&mut child, port).await;
    let status = Command::new("k6")
        .current_dir("..")
        .env("COLLECTOR_PORT", port.to_string())
        .env("K6_NO_USAGE_REPORT", "true")
        .args(["run", "--quiet", "--summary-export"])
        .arg(&summary)
        .arg("tests/load/collector.ts")
        .kill_on_drop(true)
        .status()
        .await
        .unwrap();
    child.kill().await.unwrap();

    let stats: Value = serde_json::from_slice(&fs::read(summary).unwrap()).unwrap();
    let actual = stored_reports(&db);
    let result = measurements(
        &stats["metrics"],
        status.success(),
        actual,
        baseline,
        db.metadata().unwrap().len(),
    );
    publish(&result);
    assert!(status.success(), "k6 failed with {status}");
    assert_eq!(
        result["passed"], true,
        "Missing reports or incorrect stored count"
    );
}

#[test]
fn rejects_missing_reports_and_failed_thresholds() {
    let metrics = json!({
        "committed_requests": {"count": 1},
        "acknowledged_reports": {"count": 2}
    });
    for (success, stored) in [(true, 1), (false, 2)] {
        let result = measurements(&metrics, success, stored, 0, 1 << 20);
        assert_eq!(result["passed"], false);
        assert!(result.get("monthly_growth_bytes").is_none());
    }
    let small = measurements(&metrics, true, 2, 0, 512);
    assert_eq!(small["passed"], true);
    assert!(small["projection"].is_string());
    assert!(small.get("monthly_growth_bytes").is_none());
}
