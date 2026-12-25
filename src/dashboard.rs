use axum::{
    Router,
    http::{StatusCode, header},
    response::Html,
    routing::get,
};
use axum::{
    extract::{Request, State},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use duckdb::Connection;
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};
use subtle::ConstantTimeEq;

type Projects = BTreeMap<String, Vec<String>>;

fn snapshot(db: &Connection, projects: &Projects) -> duckdb::Result<Value> {
    let mut result = json!({});
    let mut query = db.prepare(
        "SELECT origin, json_extract_string(body, '$.blockedURL') AS source,
                count(*) AS n, json_extract_string(body, '$.effectiveDirective') AS directive,
                floor(epoch(received_at)/300)::BIGINT AS bucket,
                json_extract_string(body, '$.resourcePath') AS resource_path
         FROM reports WHERE project_id = ? AND type = 'csp-violation'
           AND epoch(received_at) >= epoch(current_timestamp) - 86400
         GROUP BY origin, source, directive, bucket, resource_path ORDER BY n DESC, origin, source, directive",
    )?;
    for (name, ids) in projects {
        let mut flows = Vec::new();
        for id in ids {
            let rows = query.query_map([id], |row| {
                let site: String = row.get(0)?;
                let source: Option<String> = row.get(1)?;
                let count: i64 = row.get(2)?;
                let directive: Option<String> = row.get(3)?;
                let bucket: i64 = row.get(4)?;
                let path: Option<String> = row.get(5)?;
                Ok(json!({"path":path,"bucket":bucket,"site": site, "source": source, "count": count, "directive": directive}))
            })?;
            flows.extend(rows.collect::<duckdb::Result<Vec<_>>>()?);
        }
        result[name] = Value::Array(flows);
    }
    Ok(result)
}

fn asset(mime: &'static str, content: &'static str) -> axum::routing::MethodRouter {
    get(move || async move { ([(header::CONTENT_TYPE, mime)], content) })
}

async fn authorize(
    State(expected): State<axum::body::Bytes>,
    request: Request,
    next: Next,
) -> Response {
    let supplied = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("Basic"))
        .map_or("", |(_, value)| value);
    if !bool::from(expected.as_ref().ct_eq(supplied.as_bytes())) {
        return (
            StatusCode::UNAUTHORIZED,
            [
                (header::WWW_AUTHENTICATE, r#"Basic realm="Reporting""#),
                (header::CACHE_CONTROL, "no-store"),
            ],
        )
            .into_response();
    }
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("private, no-store"),
    );
    response
}

pub fn routes(db: &Connection, password: Option<&str>) -> Router {
    let Some(password) = password else {
        return Router::new();
    };
    if password.len() < 24 {
        return Router::new();
    }
    dashboard(db, password)
}

fn refresh(
    reader: Connection,
    projects: Projects,
    sender: tokio::sync::watch::Sender<Option<axum::body::Bytes>>,
) {
    while !sender.is_closed() {
        let data = snapshot(&reader, &projects);
        if data.is_err() {
            eprintln!("dashboard query failed");
        }
        sender.send_replace(
            data.ok()
                .map(|value| axum::body::Bytes::from(value.to_string())),
        );
        std::thread::sleep(Duration::from_secs(5));
    }
}

fn dashboard(db: &Connection, password: &str) -> Router {
    let expected = axum::body::Bytes::from(STANDARD.encode(format!("admin:{password}")));
    let projects: Projects = std::env::var("DASHBOARD_PROJECTS")
        .map(|s| {
            serde_json::from_str(&s).expect("DASHBOARD_PROJECTS must map names to arrays of IDs")
        })
        .unwrap_or_default();
    let (sender, latest) = tokio::sync::watch::channel(None);
    if !projects.is_empty() {
        // Only one reader scans the database, independent of public traffic.
        let reader = db.try_clone().expect("dashboard reader");
        std::thread::spawn(move || refresh(reader, projects, sender));
    } else {
        sender.send_replace(Some(axum::body::Bytes::from_static(b"{}")));
    }
    Router::new()
        .route("/", get(|| async {
            ([(header::CONTENT_SECURITY_POLICY, "default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'")],
             Html(include_str!("../dashboard/index.html")))
        }))
        .route("/owl.svg", asset("image/svg+xml",include_str!("../dashboard/dist/owl.svg")))
        .route("/style.css", asset("text/css",include_str!("../dashboard/dist/style.css")))
        .route("/echarts.js", asset("text/javascript",include_str!("../dashboard/dist/echarts.min.js")))
        .route("/app.js", asset("text/javascript",include_str!("../dashboard/dist/app.js")))
        .route("/api/reporting", get(move || async move {
            let data = latest.borrow().clone().ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
            Ok::<_,StatusCode>(([(header::CONTENT_TYPE,"application/json"),(header::CACHE_CONTROL,"no-store")], data))
        }))
        .route_layer(middleware::from_fn_with_state(expected,authorize))
}

#[test]
fn publishes_only_selected_recent_csp_counts() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("../tables/schema.sql"))
        .unwrap();
    db.execute_batch(r#"INSERT INTO projects VALUES ('id1','*'),('private','*');
      INSERT INTO reports(project_id, origin, type, body)
      SELECT id,'https://shop.test','csp-violation','{"effectiveDirective":"script-src-elem","blockedURL":"https://cdn.test","sourceFile":"secret","resourcePath":"/main.js"}' FROM projects;
      INSERT INTO reports SELECT project_id,to_timestamp(epoch(current_timestamp) - 172800),type,age,origin,body FROM reports;
      INSERT INTO reports(project_id,origin,type,body) VALUES ('id1','https://shop.test','csp-violation','{"effectiveDirective":"img-src"}')"#).unwrap();
    let projects = Projects::from([("Shop".into(), vec!["id1".into()])]);
    let mut result = snapshot(&db, &projects).unwrap();
    for row in result["Shop"].as_array_mut().unwrap() {
        assert!(
            row.as_object_mut()
                .unwrap()
                .remove("bucket")
                .unwrap()
                .is_i64()
        );
    }
    assert_eq!(
        result,
        json!({"Shop":[
          {"site":"https://shop.test","source":"https://cdn.test","path":"/main.js","count":1,"directive":"script-src-elem"},
          {"site":"https://shop.test","source":null,"path":null,"count":1,"directive":"img-src"}
        ]})
    );
}

#[tokio::test]
async fn login_covers_page_assets_and_data() {
    use tower::ServiceExt;
    let db = Connection::open_in_memory().unwrap();
    for password in [None, Some("short")] {
        let req = Request::builder()
            .uri("/")
            .body(axum::body::Body::empty())
            .unwrap();
        assert_eq!(
            routes(&db, password).oneshot(req).await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
    }
    let password = "a".repeat(24);
    let app = routes(&db, Some(&password));
    for path in [
        "/",
        "/api/reporting",
        "/app.js",
        "/owl.svg",
        "/style.css",
        "/echarts.js",
    ] {
        for value in ["", "Basic wrong"] {
            let req = Request::builder()
                .uri(path)
                .header(header::AUTHORIZATION, value)
                .body(axum::body::Body::empty())
                .unwrap();
            let response = app.clone().oneshot(req).await.unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            assert!(response.headers().contains_key(header::WWW_AUTHENTICATE));
        }
        let auth = format!("Basic {}", STANDARD.encode(format!("admin:{password}")));
        let req = Request::builder()
            .uri(path)
            .header(header::AUTHORIZATION, auth)
            .body(axum::body::Body::empty())
            .unwrap();
        let response = app.clone().oneshot(req).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
    }
}

#[tokio::test]
async fn reader_publishes_a_snapshot() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("../tables/schema.sql"))
        .unwrap();
    let (sender, mut receiver) = tokio::sync::watch::channel(None);
    std::thread::spawn(move || refresh(db, Projects::new(), sender));
    tokio::time::timeout(Duration::from_secs(2), receiver.changed())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(receiver.borrow().as_deref(), Some(&b"{}"[..]));
}
