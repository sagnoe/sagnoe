use super::*;
use axum::{http::HeaderMap, http::StatusCode, routing::post};
use reqwest::{Certificate, Client};

fn client() -> Client {
    let ca = Certificate::from_pem(include_bytes!("../../fixtures/ca.pem")).unwrap();
    Client::builder()
        .tls_certs_only([ca])
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap()
}

// Traefik needs a separate app. The other servers serve the same page themselves.
async fn app_port(server: &str) -> u16 {
    if server != "traefik" {
        return 0;
    }
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = socket.local_addr().unwrap().port();
    let html = include_str!("../../../docs/examples/site/index.html");
    let app = Router::new().route("/", get(move || async move { Html(html) }));
    tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    port
}

async fn start(server: &str, mode: &str, dir: &Path, collector: u16) -> (Child, String) {
    let app = app_port(server).await;
    let port = free_port();
    let mut child = Command::new("bash")
        .args(["serve-example.sh", server, mode])
        .arg(dir)
        .arg(port.to_string())
        .arg(collector.to_string())
        .arg(app.to_string())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    wait_ready(&mut child, port).await;
    let url = format!("https://127.0.0.1:{port}");
    if server == "traefik" {
        wait_for_traefik(&url).await;
    }
    (child, url)
}

// Traefik opens its TCP socket before loading the certificate and routes.
async fn wait_for_traefik(url: &str) {
    let client = client();
    timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(page) = client.get(url).send().await
                && page.status() == 200
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("Traefik did not serve the example");
}

async fn check_delivery(server: &str, mode: &str) {
    let dir = tempfile::tempdir().unwrap();
    // Reserve the collector port while the app and web server choose their ports.
    let reserved = listener();
    let port = reserved.local_addr().unwrap().port();
    let (_server, url) = start(server, mode, dir.path(), port).await;
    check_headers(server, mode, &url, port).await;
    drop(reserved);
    let site = exercise(dir.path(), &url, port, String::new(), 1).await;
    assert!(site.script_ran);
    assert_eq!(site.reports.len(), 1);
    let report = &site.reports[0];
    assert_eq!(report["origin"], url);
    assert_eq!(report["project_id"], "shop");
    assert_eq!(report["type"], "csp-violation");
    assert_eq!(report["effectiveDirective"], "script-src-elem");
    assert_eq!(report["blockedURL"], "inline");
    assert_eq!(report["disposition"], "report");
}

async fn check_headers(server: &str, mode: &str, url: &str, port: u16) {
    let page = client().get(url).send().await.unwrap();
    assert_eq!(page.status(), 200);
    if server == "frankenphp" {
        assert_eq!(page.headers()["x-sample"], "php");
    }
    let endpoint = match mode {
        "direct" => format!("https://127.0.0.1:{port}/shop/reports"),
        "proxy" => format!("{url}/_reports"),
        _ => unreachable!(),
    };
    assert_eq!(
        page.headers()["reporting-endpoints"],
        format!("halt9000=\"{endpoint}\"")
    );
    assert_eq!(
        page.headers()["content-security-policy-report-only"],
        "script-src 'self'; report-to halt9000"
    );
}

// Inspect the incoming HTTP request separately. DuckDB does not store headers.
async fn inspect_upload(headers: HeaderMap, body: String) -> StatusCode {
    for name in ["cookie", "authorization", "proxy-authorization"] {
        assert!(!headers.contains_key(name), "proxy leaked {name}");
    }
    assert_eq!(headers["content-type"], "application/reports+json");
    assert_eq!(body, "[{\"type\":\"csp-violation\"}]");
    StatusCode::NO_CONTENT
}

async fn check_proxy(server: &str) {
    let dir = tempfile::tempdir().unwrap();
    let tls = RustlsConfig::from_pem_file("fixtures/cert.pem", "fixtures/key.pem")
        .await
        .unwrap();
    let socket = listener();
    let port = socket.local_addr().unwrap().port();
    let app = Router::new().route("/shop/reports", post(inspect_upload));
    serve(socket, tls, app);
    let (_server, url) = start(server, "proxy", dir.path(), port).await;
    let path = format!("{url}/_reports");
    let client = client();
    let get = client.get(&path).send().await.unwrap();
    assert!(get.status().is_client_error(), "GET {}", get.status());
    let response = client
        .post(path)
        .header("Cookie", "session=synthetic")
        .header("Authorization", "Bearer synthetic")
        .header("Proxy-Authorization", "Basic dGVzdDp0ZXN0")
        .header("Content-Type", "application/reports+json")
        .body("[{\"type\":\"csp-violation\"}]")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 204);
}

macro_rules! example {
    ($server:ident) => {
        mod $server {
            #[tokio::test]
            async fn direct() {
                super::check_delivery(stringify!($server), "direct").await;
            }

            #[tokio::test]
            async fn proxy() {
                super::check_delivery(stringify!($server), "proxy").await;
            }

            #[tokio::test]
            async fn strips_credentials() {
                super::check_proxy(stringify!($server)).await;
            }
        }
    };
}

example!(nginx);
example!(apache);
example!(traefik);
example!(caddy);
example!(frankenphp);
