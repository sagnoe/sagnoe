use axum::{
    Extension, Router,
    body::Bytes,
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
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
    time::Duration,
};
use subtle::ConstantTimeEq;
use tokio::sync::watch;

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

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Account {
    username: String,
    password: String,
    projects: Projects,
}

fn parse_accounts(raw: &str) -> Option<Vec<Account>> {
    let accounts: Vec<Account> = serde_json::from_str(raw).ok()?;
    let mut names = HashSet::new();
    let mut passwords = HashSet::new();
    let mut assigned = HashSet::new();
    for account in &accounts {
        let name = &account.username;
        if name.is_empty()
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-@".contains(&b))
            || !names.insert(name)
            || account.password.len() < 24
            || !passwords.insert(&account.password)
        {
            return None;
        }
        for id in account.projects.values().flatten() {
            if id.trim().is_empty() || !assigned.insert(id) {
                return None;
            }
        }
    }
    Some(accounts)
}

type Snapshot = Option<Bytes>;
struct Login {
    expected: String,
    latest: watch::Receiver<Snapshot>,
}

async fn authorize(
    State(logins): State<Arc<Vec<Login>>>,
    mut request: Request,
    next: Next,
) -> Response {
    let supplied = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|text| text.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("Basic"))
        .map_or("", |(_, value)| value);
    let Some(login) = logins
        .iter()
        .find(|login| bool::from(login.expected.as_bytes().ct_eq(supplied.as_bytes())))
    else {
        return (
            StatusCode::UNAUTHORIZED,
            [
                (header::WWW_AUTHENTICATE, r#"Basic realm="Reporting""#),
                (header::CACHE_CONTROL, "no-store"),
            ],
        )
            .into_response();
    };
    // Hand the route only the authenticated user's snapshot.
    request.extensions_mut().insert(login.latest.clone());
    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("private, no-store"),
    );
    response
}

pub fn routes(db: &Connection, users: Option<&str>, password: Option<&str>) -> Router {
    if let Some(raw) = users {
        // Never fall back to the shared login on invalid multi-user configuration.
        let Some(accounts) = parse_accounts(raw) else {
            eprintln!("Invalid DASHBOARD_USERS. Dashboard disabled.");
            return Router::new();
        };
        return dashboard(db, accounts);
    }
    let Some(password) = password.filter(|value| value.len() >= 24) else {
        return Router::new();
    };
    let projects = std::env::var("DASHBOARD_PROJECTS")
        .map(|s| serde_json::from_str(&s).expect("Invalid DASHBOARD_PROJECTS"))
        .unwrap_or_default();
    dashboard(
        db,
        vec![Account {
            username: "admin".into(),
            password: password.into(),
            projects,
        }],
    )
}

fn refresh(reader: Connection, mut feeds: Vec<(Projects, watch::Sender<Snapshot>)>) {
    while !feeds.is_empty() {
        feeds.retain(|(_, sender)| !sender.is_closed());
        for (projects, sender) in &feeds {
            let data = snapshot(&reader, projects);
            if data.is_err() {
                eprintln!("dashboard query failed");
            }
            sender.send_replace(data.ok().map(|value| Bytes::from(value.to_string())));
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

async fn reporting(Extension(latest): Extension<watch::Receiver<Snapshot>>) -> Response {
    match latest.borrow().clone() {
        Some(data) => ([(header::CONTENT_TYPE, "application/json")], data).into_response(),
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

fn dashboard(db: &Connection, accounts: Vec<Account>) -> Router {
    if accounts.is_empty() {
        return Router::new();
    }
    let mut logins = Vec::new();
    let mut feeds = Vec::new();
    for Account {
        username,
        password,
        projects,
    } in accounts
    {
        let expected = STANDARD.encode(format!("{username}:{password}"));
        let (sender, latest) = watch::channel(None);
        if projects.is_empty() {
            sender.send_replace(Some(Bytes::from_static(b"{}")));
        } else {
            feeds.push((projects, sender));
        }
        logins.push(Login { expected, latest });
    }
    if !feeds.is_empty() {
        let reader = db.try_clone().expect("dashboard reader");
        std::thread::spawn(move || refresh(reader, feeds));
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
        .route("/api/reporting", get(reporting))
        .route_layer(middleware::from_fn_with_state(Arc::new(logins),authorize))
}

#[test]
fn publishes_only_selected_recent_csp_counts() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("../tables/schema.sql"))
        .unwrap();
    db.execute_batch(r#"INSERT INTO projects VALUES ('id1','*'),('private','*');
      INSERT INTO reports(project_id, origin, type, body)
      SELECT id,'https://shop.test','csp-violation','{"effectiveDirective":"script-src-elem","blockedURL":"https://cdn.test","sourceFile":"secret","resourcePath":"/main.js"}' FROM projects;
      INSERT INTO reports(project_id,received_at,type,age,origin,body) SELECT project_id,to_timestamp(epoch(current_timestamp) - 172800),type,age,origin,body FROM reports;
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
            routes(&db, None, password)
                .oneshot(req)
                .await
                .unwrap()
                .status(),
            StatusCode::NOT_FOUND
        );
    }
    let password = "a".repeat(24);
    let app = routes(&db, None, Some(&password));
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
    std::thread::spawn(move || refresh(db, vec![(Projects::new(), sender)]));
    tokio::time::timeout(Duration::from_secs(2), receiver.changed())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(receiver.borrow().as_deref(), Some(&b"{}"[..]));
}

#[test]
fn rejects_ambiguous_dashboard_ownership() {
    let accounts = r#"[
        {"username":"alex","password":"aaaaaaaaaaaaaaaaaaaaaaaa","projects":{"Shop":["one"]}},
        {"username":"bea","password":"bbbbbbbbbbbbbbbbbbbbbbbb","projects":{"Shop":["two"]}}
    ]"#;
    assert!(parse_accounts(accounts).is_some());
    for bad in [
        accounts.replace("two", "one"),
        accounts.replace("bea", "alex"),
        accounts.replace(&"b".repeat(24), &"a".repeat(24)),
        accounts.replace(&"b".repeat(24), "short"),
        accounts.replace("alex", "alex:other"),
    ] {
        assert!(parse_accounts(&bad).is_none());
    }
}

#[cfg(test)]
async fn get_reports(app: &Router, username: &str, password: &str) -> Response {
    use tower::ServiceExt;
    let token = STANDARD.encode(format!("{username}:{password}"));
    let req = Request::builder()
        .uri("/api/reporting?user=bea&project_id=two")
        .header(header::AUTHORIZATION, format!("Basic {token}"))
        .body(axum::body::Body::empty())
        .unwrap();
    app.clone().oneshot(req).await.unwrap()
}

#[tokio::test]
async fn dashboard_isolates_users_even_with_matching_display_names() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("../tables/schema.sql"))
        .unwrap();
    db.execute_batch(
        "INSERT INTO projects VALUES ('one','*'),('two','*'),('three','*');
        INSERT INTO reports(project_id, origin, type, body)
        SELECT id,'https://' || id || '.test','csp-violation','{}' FROM projects;",
    )
    .unwrap();
    let a = "a".repeat(24);
    let b = "b".repeat(24);
    let users = json!([
        {"username":"alex","password":a,"projects":{"Company":["one","three"]}},
        {"username":"bea","password":b,"projects":{"Company":["two"]}}
    ])
    .to_string();
    let app = routes(&db, Some(&users), Some(&a));
    for name in ["admin", "bea"] {
        assert_eq!(
            get_reports(&app, name, &a).await.status(),
            StatusCode::UNAUTHORIZED
        );
    }
    let invalid = routes(&db, Some("bad config"), Some(&a));
    assert_eq!(
        get_reports(&invalid, "admin", &a).await.status(),
        StatusCode::NOT_FOUND
    );
    for (name, password, expected) in [
        ("alex", &a, vec!["https://one.test", "https://three.test"]),
        ("bea", &b, vec!["https://two.test"]),
        ("alex", &a, vec!["https://one.test", "https://three.test"]),
    ] {
        let response = tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                let response = get_reports(&app, name, password).await;
                if response.status() != StatusCode::SERVICE_UNAVAILABLE {
                    break response;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let body = axum::body::to_bytes(response.into_body(), 65536)
            .await
            .unwrap();
        let data: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(data.as_object().unwrap().len(), 1);
        let sites: Vec<_> = data["Company"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["site"].as_str().unwrap())
            .collect();
        assert_eq!(sites, expected);
    }
}

#[tokio::test]
async fn new_account_starts_empty_even_if_reports_exist() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("../tables/schema.sql"))
        .unwrap();
    db.execute_batch(
        "INSERT INTO projects VALUES ('old','*');
         INSERT INTO reports(project_id, origin, type, body)
         VALUES ('old','https://old.test','csp-violation','{}');",
    )
    .unwrap();
    let password = "a".repeat(24);
    let users = json!([{"username":"owner","password":password,"projects":{}}]).to_string();
    let response = get_reports(&routes(&db, Some(&users), None), "owner", &password).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 1024)
        .await
        .unwrap();
    assert_eq!(body.as_ref(), b"{}");
}
