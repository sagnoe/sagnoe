use serde::Deserialize;
use serde_json::{Map, Value};
use url::Url;

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "type")]
    kind: String,
    age: Option<u64>,
    url: String,
    body: Map<String, Value>,
}

pub struct Report {
    pub origin: String,
    pub kind: String,
    pub age: Option<i64>,
    pub body: Option<String>,
}

pub fn parse(value: Value, project_origin: &str, keep_path: bool) -> Option<Report> {
    let envelope: Envelope = serde_json::from_value(value).ok()?;
    let url = Url::parse(&envelope.url).ok()?;
    let origin = url.origin().ascii_serialization();
    if url.scheme() != "https" || (project_origin != "*" && origin != project_origin) {
        return None;
    }
    if !is_token(&envelope.kind) {
        return None;
    }

    // The browser sends an unsigned age, while DuckDB stores a signed BIGINT.
    let age = envelope.age.map(i64::try_from).transpose().ok()?;
    Some(Report {
        origin,
        body: sanitize_body(&envelope.kind, &envelope.body, keep_path),
        kind: envelope.kind,
        age,
    })
}

// Chrome sends one legacy violation per POST when a policy uses report-uri.
// Translate only known fields, then use the same validation as Reporting API batches.
pub fn legacy_csp(value: Value) -> Option<Value> {
    let body = value.get("csp-report")?.as_object()?;
    Some(serde_json::json!({
        "type": "csp-violation",
        "url": body.get("document-uri")?.as_str()?,
        "body": {
            "effectiveDirective": body.get("effective-directive"),
            "blockedURL": body.get("blocked-uri"),
            "sourceFile": body.get("source-file"),
            "disposition": body.get("disposition"),
            "statusCode": body.get("status-code"),
            "lineNumber": body.get("line-number"),
            "columnNumber": body.get("column-number"),
        }
    }))
}

fn is_token(value: &str) -> bool {
    (1..=64).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

// Unknown report types keep their metadata with a NULL body. Known types can
// produce an empty object when none of their fields pass validation.
fn sanitize_body(kind: &str, body: &Map<String, Value>, keep_path: bool) -> Option<String> {
    let allowed_fields: &[&str] = match kind {
        "csp-violation" => &[
            "effectiveDirective",
            "blockedURL",
            "sourceFile",
            "disposition",
            "statusCode",
            "lineNumber",
            "columnNumber",
        ],
        "deprecation" | "intervention" => &["id", "sourceFile", "lineNumber", "columnNumber"],
        "permissions-policy-violation" => &[
            "featureId",
            "sourceFile",
            "lineNumber",
            "columnNumber",
            "disposition",
        ],
        "network-error" => &[
            "type",
            "phase",
            "protocol",
            "method",
            "status_code",
            "elapsed_time",
        ],
        "coep" | "coop" => &["type", "blockedURL", "destination", "disposition"],
        "crash" => &["reason"],
        _ => return None,
    };

    let mut clean = Map::new();
    for &field in allowed_fields {
        let Some(value) = body.get(field) else {
            continue;
        };
        if let Some(safe_value) = sanitize_field(field, value) {
            clean.insert(field.into(), safe_value);
        }
    }
    if keep_path && kind == "csp-violation" {
        if let Some(path) = body
            .get("blockedURL")
            .and_then(Value::as_str)
            .and_then(resource_path)
        {
            clean.insert("resourcePath".into(), Value::String(path));
        }
    }
    Some(Value::Object(clean).to_string())
}

fn sanitize_field(field: &str, value: &Value) -> Option<Value> {
    match field {
        "blockedURL" | "sourceFile" => sanitize_resource(value.as_str()?).map(Value::String),
        "statusCode" | "lineNumber" | "columnNumber" | "status_code" | "elapsed_time" => {
            value.as_u64().map(Value::from)
        }
        _ => value
            .as_str()
            .filter(|text| is_token(text))
            .map(Value::from),
    }
}

fn sanitize_resource(resource: &str) -> Option<String> {
    if matches!(
        resource,
        "inline" | "eval" | "wasm-eval" | "trusted-types-sink" | "trusted-types-policy"
    ) {
        return Some(resource.into());
    }

    // Strip credentials, paths, query strings and extension identifiers.
    let url = Url::parse(resource).ok()?;
    match url.scheme() {
        "http" | "https" | "ws" | "wss" => Some(url.origin().ascii_serialization()),
        "chrome-extension"
        | "moz-extension"
        | "safari-web-extension"
        | "data"
        | "blob"
        | "file"
        | "about" => Some(url.scheme().into()),
        _ => None,
    }
}

// Only the attempted resource may include a path. Page and sourceFile stay origin-only.
fn resource_path(raw: &str) -> Option<String> {
    let url = Url::parse(raw).ok()?;
    // A browser can redact a cross-origin URL to just the origin. Do not invent "/".
    if !matches!(url.scheme(), "http" | "https" | "ws" | "wss") || url.path() == "/" {
        return None;
    }
    Some(url.path().to_owned())
}
