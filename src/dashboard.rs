use crate::view::{self, Dataset, Flow, Project};
use axum::{
    Extension, Router,
    http::{StatusCode, header},
    routing::get,
};
use axum::{
    extract::{Request, State},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use duckdb::Connection;
#[cfg(test)]
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
    time::Duration,
};
use subtle::ConstantTimeEq;
use tokio::sync::watch;

type Projects = BTreeMap<String, Vec<String>>;

type Providers = BTreeMap<String, BTreeMap<String, String>>;

fn snapshot(
    db: &Connection,
    projects: &Projects,
    providers: &Providers,
) -> duckdb::Result<Dataset> {
    let mut result = Dataset::new();
    let mut query = db.prepare(
        "SELECT origin, json_extract_string(body, '$.blockedURL') AS source,
                count(*) AS n, json_extract_string(body, '$.effectiveDirective') AS directive,
                floor(epoch(received_at)/300)::BIGINT AS bucket,
                json_extract_string(body, '$.resourcePath') AS resource_path,
                json_extract_string(body, '$.disposition') AS disposition,
                json_extract_string(body, '$.sourceFile') AS initiator,
                min(id)::VARCHAR AS group_id,
                json_extract_string(body, '$.pagePath') AS page_path,
                json_extract_string(body, '$.policyId') AS policy_id,
                json_extract_string(body, '$.rule') AS rule_summary,
                min(epoch(received_at))::BIGINT, max(epoch(received_at))::BIGINT
         FROM reports WHERE project_id = ? AND type = 'csp-violation'
           AND epoch(received_at) >= epoch(current_timestamp) - 86400
         GROUP BY origin, source, directive, bucket, resource_path, disposition, initiator, page_path, policy_id, rule_summary ORDER BY n DESC, origin, source, directive",
    )?;
    for (name, ids) in projects {
        let mut project = Project::default();
        let mut scope = ids.clone();
        scope.sort();
        project.scope = serde_json::to_string(&scope).unwrap();
        for id in ids {
            if let Some(mapping) = providers.get(id) {
                for (origin, provider) in mapping {
                    project.providers.insert(origin.clone(), provider.clone());
                }
            }
            let rows = query.query_map([id], |row| {
                let site: String = row.get(0)?;
                let document = row
                    .get::<_, Option<String>>(9)?
                    .map(|path| format!("{site}{path}"));
                Ok(Flow {
                    site,
                    source: row.get(1)?,
                    count: row.get(2)?,
                    directive: row.get(3)?,
                    bucket: row.get(4)?,
                    path: row.get(5)?,
                    disposition: row.get(6)?,
                    initiator: row.get(7)?,
                    group_id: row.get(8)?,
                    document,
                    policy: row.get(10)?,
                    rule: row.get(11)?,
                    first: row.get(12)?,
                    last: row.get(13)?,
                    provider: None,
                })
            })?;
            project
                .rows
                .extend(rows.collect::<duckdb::Result<Vec<_>>>()?);
        }
        project.assign_providers();
        result.insert(name.clone(), project);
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

type Snapshot = Option<Arc<Dataset>>;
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
    let providers: Providers = std::env::var("DASHBOARD_PROVIDERS")
        .map(|raw| serde_json::from_str(&raw).expect("Invalid DASHBOARD_PROVIDERS"))
        .unwrap_or_default();
    while !feeds.is_empty() {
        feeds.retain(|(_, sender)| !sender.is_closed());
        for (projects, sender) in &feeds {
            let data = snapshot(&reader, projects, &providers);
            if data.is_err() {
                eprintln!("dashboard query failed");
            }
            sender.send_replace(data.ok().map(Arc::new));
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

async fn reporting(Extension(latest): Extension<watch::Receiver<Snapshot>>) -> Response {
    match latest.borrow().clone() {
        Some(data) => axum::Json(data.as_ref()).into_response(),
        None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[derive(serde::Deserialize)]
struct Description {
    provider: String,
    description: String,
}

async fn descriptions(
    Extension(latest): Extension<watch::Receiver<Snapshot>>,
    Extension(db): Extension<Arc<std::sync::Mutex<Connection>>>,
    axum::extract::Query(params): axum::extract::Query<BTreeMap<String, String>>,
    method: axum::http::Method,
    headers: axum::http::HeaderMap,
    body: Option<axum::Json<Description>>,
) -> Result<axum::Json<BTreeMap<String, String>>, StatusCode> {
    let data = latest
        .borrow()
        .clone()
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;
    let project = params
        .get("project")
        .and_then(|name| data.get(name))
        .ok_or(StatusCode::NOT_FOUND)?;
    if method == axum::http::Method::POST && (body.is_none() || !headers.contains_key("x-noe-edit"))
    {
        return Err(StatusCode::FORBIDDEN);
    }
    let known = |name: &String| {
        project.providers.values().any(|p| p == name)
            || project
                .rows
                .iter()
                .any(|r| r.provider.as_ref() == Some(name))
    };
    if let Some(axum::Json(edit)) = &body
        && (method != axum::http::Method::POST
            || edit.description.chars().count() > 500
            || !known(&edit.provider))
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let scope = project.scope.clone();
    tokio::task::spawn_blocking(move || -> duckdb::Result<_> {
        let db = db.lock().expect("description store");
        if let Some(axum::Json(edit)) = body {
            db.execute(
                "INSERT OR REPLACE INTO provider_descriptions VALUES (?,?,?)",
                [&scope, &edit.provider, &edit.description],
            )?;
        }
        let mut stmt =
            db.prepare("SELECT provider, description FROM provider_descriptions WHERE scope=?")?;
        stmt.query_map([scope], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?
        .collect::<duckdb::Result<BTreeMap<_, _>>>()
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .map(axum::Json)
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

fn dashboard(db: &Connection, accounts: Vec<Account>) -> Router {
    if accounts.is_empty() {
        return Router::new();
    }
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS provider_descriptions (
        scope VARCHAR, provider VARCHAR, description VARCHAR NOT NULL, PRIMARY KEY(scope,provider)
    )",
    )
    .expect("provider descriptions");
    let notes = Arc::new(std::sync::Mutex::new(
        db.try_clone().expect("description writer"),
    ));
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
            sender.send_replace(Some(Arc::new(Dataset::new())));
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
        .route("/dashboard", get(view::dashboard))
        .route(
            "/dashboard/descriptions",
            get(descriptions).post(descriptions).layer(Extension(notes)),
        )
        .route(
            "/owl.svg",
            asset("image/svg+xml", include_str!("../dashboard/dist/owl.svg")),
        )
        .route(
            "/style.css",
            asset("text/css", include_str!("../dashboard/dist/style.css")),
        )
        .route(
            "/echarts.js",
            asset(
                "text/javascript",
                include_str!("../dashboard/dist/echarts.min.js"),
            ),
        )
        .route(
            "/app.js",
            asset("text/javascript", include_str!("../dashboard/dist/app.js")),
        )
        .route("/api/reporting", get(reporting))
        .route_layer(middleware::from_fn_with_state(Arc::new(logins), authorize))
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
    let mut result =
        serde_json::to_value(snapshot(&db, &projects, &Providers::new()).unwrap()).unwrap();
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
            .uri("/dashboard")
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
        "/dashboard",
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
    assert!(receiver.borrow().as_ref().unwrap().is_empty());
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
    get_path(
        app,
        username,
        password,
        "/api/reporting?user=bea&project_id=two",
    )
    .await
}

#[cfg(test)]
async fn get_path(app: &Router, username: &str, password: &str, path: &str) -> Response {
    use tower::ServiceExt;
    let token = STANDARD.encode(format!("{username}:{password}"));
    let req = Request::builder()
        .uri(path)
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
        let page = get_path(
            &app,
            name,
            password,
            "/dashboard?project=Company&range=day&user=bea",
        )
        .await;
        assert_eq!(page.status(), StatusCode::OK);
        let html = axum::body::to_bytes(page.into_body(), 65536).await.unwrap();
        let html = std::str::from_utf8(&html).unwrap();
        for site in ["https://one.test", "https://two.test", "https://three.test"] {
            assert_eq!(html.contains(site), expected.contains(&site));
        }
        assert_eq!(
            get_path(&app, name, password, "/dashboard?project=other")
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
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

#[tokio::test]
async fn provider_directory_only_shows_assigned_projects() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(include_str!("../tables/schema.sql"))
        .unwrap();
    db.execute_batch(r#"INSERT INTO projects VALUES ('one','https://shop.test'),('two','https://other.test'),('quiet','https://quiet.test');
        INSERT INTO reports(project_id,origin,type,body)
        VALUES ('one','https://shop.test','csp-violation','{"blockedURL":"https://assets.test","pagePath":"/pay","disposition":"enforce","policyId":"abc","rule":"script-src","effectiveDirective":"script-src-elem"}'),
        ('one','https://shop.test','csp-violation','{"blockedURL":"https://unassigned.test"}'),
        ('two','https://other.test','csp-violation','{"blockedURL":"https://secret.test"}')"#).unwrap();
    let providers=serde_json::from_str(r#"{"one":{"https://assets.test":"Media","https://images.test":"Media"},"two":{"https://secret.test":"Secret"}}"#).unwrap();
    let scope = Projects::from([("Store".into(), vec!["one".into(), "quiet".into()])]);
    let data = snapshot(&db, &scope, &providers).unwrap();
    let (_, feed) = watch::channel(Some(Arc::new(data)));
    for (query, expected) in [
        ("panel=providers&q=absent", "images.test"),
        ("site=https%3A%2F%2Fshop.test", "shop.test/pay"),
        ("panel=providers", "Media"),
        (
            "policy=abc&panel=resource&source=https%3A%2F%2Fassets.test",
            "shop.test/pay",
        ),
    ] {
        let uri = format!("/dashboard?project=Store&{query}").parse().unwrap();
        let response = view::dashboard(
            Extension(feed.clone()),
            axum::extract::Query::try_from_uri(&uri).unwrap(),
            Default::default(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 100000)
            .await
            .unwrap();
        let body = std::str::from_utf8(&bytes).unwrap();
        assert!(body.contains(expected), "{query}");
        assert!(!body.contains("secret.test") && !body.contains("Secret"));
        assert!(!body.contains("export=providers"));
    }
}

#[tokio::test]
async fn provider_descriptions_are_saved_per_account() {
    use tower::ServiceExt;
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE provider_descriptions (
        scope VARCHAR, provider VARCHAR, description VARCHAR NOT NULL, PRIMARY KEY(scope,provider)
    )",
    )
    .unwrap();
    let db = Arc::new(std::sync::Mutex::new(db));
    let app = |scope: &str| {
        let project = view::Project {
            scope: scope.into(),
            providers: BTreeMap::from([("https://pay.test".into(), "Payments".into())]),
            ..Default::default()
        };
        let data: Snapshot = Some(Arc::new(Dataset::from([("Store".into(), project)])));
        Router::new()
            .route("/", get(descriptions).post(descriptions))
            .layer(Extension(watch::channel(data).1))
            .layer(Extension(db.clone()))
    };
    let long = "x".repeat(501);
    for (project, provider, text, edit, status) in [
        ("Store", "Payments", "Card payments", true, StatusCode::OK),
        (
            "Store",
            "Payments",
            "No header",
            false,
            StatusCode::FORBIDDEN,
        ),
        (
            "Store",
            "Payments",
            long.as_str(),
            true,
            StatusCode::BAD_REQUEST,
        ),
        ("Store", "Unknown", "Other", true, StatusCode::BAD_REQUEST),
        ("Secret", "Payments", "Other", true, StatusCode::NOT_FOUND),
    ] {
        let mut req = Request::post(format!("/?project={project}"))
            .header(header::CONTENT_TYPE, "application/json");
        if edit {
            req = req.header("x-noe-edit", "1");
        }
        let body = serde_json::json!({"provider":provider,"description":text}).to_string();
        let response = app("one")
            .oneshot(req.body(axum::body::Body::from(body)).unwrap())
            .await;
        assert_eq!(response.unwrap().status(), status, "{provider} {text}");
    }
    for (scope, expected) in [("one", r#"{"Payments":"Card payments"}"#), ("two", "{}")] {
        let req = Request::get("/?project=Store").body(axum::body::Body::empty());
        let response = app(scope).oneshot(req.unwrap()).await.unwrap();
        let bytes = axum::body::to_bytes(response.into_body(), 1000).await;
        assert_eq!(bytes.unwrap(), expected);
    }
}
