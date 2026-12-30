use halt9000_e2e::{free_port, runtime, wait_ready};
mod browser;
mod dashboard;
mod samples;

use axum::{Router, response::Html, routing::get};
use axum_server::tls_rustls::RustlsConfig;
use duckdb::Connection;
use serde_json::Value;
use std::{net::TcpListener, path::Path, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
    time::timeout,
};

fn listener() -> TcpListener {
    TcpListener::bind("127.0.0.1:0").unwrap()
}

fn serve(socket: TcpListener, tls: RustlsConfig, app: Router) {
    socket.set_nonblocking(true).unwrap();
    let server = axum_server::from_tcp_rustls(socket, tls).unwrap();
    tokio::spawn(server.serve(app.into_make_service()));
}

async fn wait_for_reports(child: &mut Child, count: usize) {
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut received = 0;
    while received < count {
        let line = lines.next_line().await.unwrap().expect("collector stopped");
        if let Some(n) = line.strip_prefix("stored=") {
            received += n.parse::<usize>().unwrap();
        }
    }
}

fn read_reports(db: &Path) -> Vec<Value> {
    let conn = Connection::open(db).unwrap();
    let mut stmt = conn
        .prepare("SELECT project_id, type, body, origin FROM reports")
        .unwrap();
    stmt.query_map([], |row| {
        let body = row.get::<_, String>(2)?;
        assert!(!body.contains("hidden"));
        let mut report: Value = serde_json::from_str(&body).unwrap();
        report["project_id"] = row.get::<_, String>(0)?.into();
        report["type"] = row.get::<_, String>(1)?.into();
        report["origin"] = row.get::<_, String>(3)?.into();
        Ok(report)
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

pub struct Site {
    pub external: String,
    pub script_ran: bool,
    pub reports: Vec<Value>,
}

pub async fn visit(header: &'static str, policy: &'static str, html: &str, count: usize) -> Site {
    let dir = tempfile::tempdir().unwrap();
    let tls = RustlsConfig::from_pem_file("fixtures/cert.pem", "fixtures/key.pem")
        .await
        .unwrap();
    let page = listener();
    let url = format!("https://{}", page.local_addr().unwrap());
    let assets = listener();
    let external = format!("https://{}", assets.local_addr().unwrap());
    let html = html.replace("{external}", &external);
    serve(
        assets,
        tls.clone(),
        Router::new().fallback(|| async {
            (
                [("Content-Type", "text/javascript")],
                "document.title = 'executed'",
            )
        }),
    );
    let port = free_port();
    let endpoint = format!("halt9000=\"https://127.0.0.1:{port}/shop/reports\"");
    serve(
        page,
        tls,
        Router::new().route(
            "/",
            get(move || async move {
                (
                    [
                        ("Reporting-Endpoints", endpoint),
                        (header, policy.to_string()),
                    ],
                    Html(html),
                )
            }),
        ),
    );
    exercise(dir.path(), &url, port, external, count).await
}

async fn exercise(dir: &Path, url: &str, port: u16, external: String, count: usize) -> Site {
    let db = dir.join("test.duckdb");
    let mut child = runtime::start(&db, url, port).await;
    let (_driver, browser) = browser::launch(dir).await;
    browser.goto(url).await.unwrap();
    let script_ran = browser.title().await.unwrap() == "executed";
    let delivered = timeout(Duration::from_secs(30), wait_for_reports(&mut child, count)).await;
    browser.quit().await.unwrap();
    runtime::stop(child).await;
    // The local process or the runtime driver has released the writer lock.
    let reports = read_reports(&db);
    assert!(
        delivered.is_ok(),
        "timed out waiting for {count} reports, got {reports:?}"
    );
    Site {
        external,
        script_ran,
        reports,
    }
}
