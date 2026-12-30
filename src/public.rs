// Public routes never receive the collector connection or a user's report feed.
use crate::view;
use axum::{
    Router,
    http::header,
    response::{Html, Redirect},
    routing::get,
};

pub fn routes() -> Router {
    let guide = include_str!("../docs/index.html").replace(
        "https://cdn.jsdelivr.net/npm/docsify@5.1.0/dist/docsify.min.js",
        "/docs/docsify.min.js",
    );
    let mut site = Router::new()
        .route("/", get(view::home))
        .route("/shield.svg",get(||async{ ([(header::CONTENT_TYPE,"image/svg+xml")], r##"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="#d26916" fill-opacity=".12" stroke="#d26916" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"><path d="M12 2 3 6v5c0 5 4 9 9 11 5-2 9-6 9-11V6Z"/><path d="m8 12 3 3 5-6"/></svg>"##) }))
        .route("/icons/{name}",get(icon))
        .route("/demo", get(view::demo))
        .route("/docs", get(|| async { Redirect::permanent("/docs/") }))
        .route("/docs/", get(move || async { ([(header::CONTENT_SECURITY_POLICY,"default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'")], Html(guide)) }));
    macro_rules! asset {
        ($path:literal, $mime:literal, $file:expr) => {
            site = site.route(
                $path,
                get(|| async { ([(header::CONTENT_TYPE, $mime)], include_str!($file)) }),
            );
        };
    }
    asset!(
        "/htmx.js",
        "text/javascript",
        "../dashboard/dist/htmx.min.js"
    );
    asset!("/demo.js", "text/javascript", "../dashboard/dist/app.js");
    asset!(
        "/charts.js",
        "text/javascript",
        "../dashboard/dist/echarts.min.js"
    );
    asset!("/demo.css", "text/css", "../dashboard/dist/style.css");
    asset!("/home.css", "text/css", "../dashboard/dist/home.css");
    asset!(
        "/docs/docsify.min.js",
        "text/javascript",
        "../dashboard/dist/docsify.min.js"
    );
    asset!("/docs/theme.js", "text/javascript", "../docs/theme.js");
    asset!("/docs/guide.js", "text/javascript", "../docs/guide.js");
    asset!("/docs/guide.css", "text/css", "../docs/guide.css");
    asset!("/docs/owl.svg", "image/svg+xml", "../docs/owl.svg");
    asset!("/docs/server.svg", "image/svg+xml", "../docs/server.svg");
    macro_rules! docs {
        ($($file:literal),*) => {$(
            site = site.route(concat!("/docs/", $file),get(|| async {
                ([(header::CONTENT_TYPE,"text/plain; charset=utf-8")],include_str!(concat!("../docs/",$file)))
            }));
        )*};
    }
    docs!(
        "README.md",
        "testing.md",
        "integration.md",
        "install/kubernetes.md",
        "install/hetzner.md",
        "examples/direct/Caddyfile",
        "examples/direct/apache.conf",
        "examples/direct/frankenphp.Caddyfile",
        "examples/direct/nginx.conf",
        "examples/direct/traefik.yml",
        "examples/proxy/Caddyfile",
        "examples/proxy/apache.conf",
        "examples/proxy/frankenphp.Caddyfile",
        "examples/proxy/nginx.conf",
        "examples/proxy/traefik.yml",
        "examples/site/index.html"
    );
    site
}

// All chart and log glyphs use the same local, fixed paths.
async fn icon(
    axum::extract::Query(query): axum::extract::Query<std::collections::BTreeMap<String, String>>,
    axum::extract::Path(name): axum::extract::Path<String>,
) -> impl axum::response::IntoResponse {
    let stroke = query
        .get("color")
        .map(String::as_str)
        .filter(|s| s.len() == 6 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .unwrap_or("738299");
    let path = match name.as_str() {
        "chevron" => "M6 9l6 6 6-6",
        "Scripts" => "M7 6l-5 6 5 6m10-12 5 6-5 6m-3-15-4 18",
        "Images" => "M3 3h18v18H3zM3 17l5-5 4 4 4-6 5 6M8 7h1v1H8z",
        "Styles" => "M3 4h18l-2 15-7 2-7-2zM8 8h8l-1 8-3 1-3-1M9 12h6",
        "Fonts" => "M3 8V4h18v4M12 4v16m-4 0h8",
        "Workers" => "M2 4h8v6H2zM14 14h8v6h-8zM6 10v7h8m4-3V7h-8",
        "Media" => "M4 3l16 9-16 9z",
        "Connections" => "M2 7h19l-5-5m6 15H3l5 5",
        "Frames" | "Frames & workers" => "M2 4h20v16H2zM2 9h20M8 9v11",
        "Manifests" | "Forms" => "M5 3h14v18H5zM9 8h6M9 12h6M9 16h4",
        "Domain" => "M12 2a10 10 0 1 1 0 20 10 10 0 1 1 0-20M2 12h20M12 2q-8 10 0 20 8-10 0-20",
        "Objects" => "M12 2l10 5v10l-10 5-10-5V7zM2 7l10 5 10-5M12 12v10",
        _ => "M9 9a3 3 0 1 1 4 3l-1 1v2m0 3v.1M12 2a10 10 0 1 1 0 20 10 10 0 1 1 0-20",
    };
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#{stroke}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="{path}"/></svg>"##
        ),
    )
}
