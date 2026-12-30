use axum::{
    Extension,
    extract::Query,
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tokio::sync::watch;

mod insights;
pub type Dataset = BTreeMap<String, Project>;
#[derive(Default, Serialize)]
#[serde(transparent)]
pub struct Project {
    pub rows: Vec<Flow>,

    #[serde(skip)]
    pub scope: String,
    #[serde(skip)]
    pub providers: BTreeMap<String, String>,
}

impl Project {
    pub fn assign_providers(&mut self) {
        for row in &mut self.rows {
            if row.source() != row.site && row.source().contains("://") {
                row.provider = Some(
                    self.providers
                        .get(row.source())
                        .cloned()
                        .unwrap_or_else(|| label(row.source()).to_owned()),
                );
            }
        }
    }
}
pub type Feed = watch::Receiver<Option<Arc<Dataset>>>;

#[derive(Serialize)]
pub struct Flow {
    pub site: String,
    pub source: Option<String>,
    pub directive: Option<String>,
    pub count: u64,
    pub bucket: i64,
    pub path: Option<String>,
    #[serde(skip)]
    pub disposition: Option<String>,
    #[serde(skip)]
    pub initiator: Option<String>,
    #[serde(skip)]
    pub group_id: String,
    #[serde(skip)]
    pub document: Option<String>,
    #[serde(skip)]
    pub policy: Option<String>,
    #[serde(skip)]
    pub rule: Option<String>,
    #[serde(skip)]
    pub provider: Option<String>,
    #[serde(skip)]
    pub first: i64,
    #[serde(skip)]
    pub last: i64,
}

impl Flow {
    fn kind(&self) -> &'static str {
        match self.directive.as_deref().unwrap_or("") {
            "script-src" | "script-src-elem" | "script-src-attr" => "Scripts",
            "style-src" | "style-src-elem" | "style-src-attr" => "Styles",
            "img-src" => "Images",
            "connect-src" => "Connections",
            "font-src" => "Fonts",
            "media-src" => "Media",
            "worker-src" => "Workers",
            "frame-src" => "Frames",
            "child-src" => "Frames & workers",
            "object-src" => "Objects",
            "manifest-src" => "Manifests",
            "form-action" => "Forms",
            "base-uri" => "Base URLs",
            "frame-ancestors" => "Embedding",
            _ => "Other",
        }
    }
    fn status(&self) -> &'static str {
        match self.disposition.as_deref() {
            Some("enforce") => "Blocked",
            Some("report") => "Reported",
            _ => "Unknown",
        }
    }
    fn source(&self) -> &str {
        self.source.as_deref().unwrap_or("Unspecified")
    }
    fn initiator(&self) -> &str {
        self.initiator.as_deref().unwrap_or("Unknown")
    }
    fn matches(&self, f: &Filters, terms: &[String]) -> bool {
        let fields = [
            (&f.site, self.site.as_str()),
            (&f.kind, self.kind()),
            (&f.source, self.source()),
            (&f.path, self.path.as_deref().unwrap_or("")),
            (&f.status, self.status()),
            (&f.by, self.initiator()),
            (&f.document, self.document.as_deref().unwrap_or("")),
            (&f.provider, self.provider.as_deref().unwrap_or("")),
            (&f.policy, self.policy.as_deref().unwrap_or("")),
        ];
        if fields
            .iter()
            .any(|(query, value)| !query.is_empty() && *query != value)
        {
            return false;
        }
        if terms.is_empty() {
            return true;
        }
        let mut values = fields.map(|(_, v)| v).to_vec();
        values.push(self.rule.as_deref().unwrap_or(""));
        values.push(self.directive.as_deref().unwrap_or(""));
        let text = values.join(" ").to_lowercase();
        terms.iter().all(|term| text.contains(term))
    }
}

#[derive(Default, Deserialize, Clone)]
#[serde(default)]
pub struct Filters {
    project: String,
    site: String,
    kind: String,
    source: String,
    path: String,
    by: String,
    q: String,
    status: String,
    range: String,
    refresh: String,
    sort: String,
    page: usize,
    group: String,
    document: String,
    provider: String,
    policy: String,
    panel: String,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn label(s: &str) -> &str {
    s.strip_prefix("https://").unwrap_or(s)
}

impl Filters {
    fn pairs(&self) -> [(&'static str, &str); 15] {
        [
            ("project", &self.project),
            ("site", &self.site),
            ("kind", &self.kind),
            ("source", &self.source),
            ("by", &self.by),
            ("path", &self.path),
            ("status", &self.status),
            ("q", &self.q),
            ("range", &self.range),
            ("refresh", &self.refresh),
            ("sort", &self.sort),
            ("document", &self.document),
            ("provider", &self.provider),
            ("policy", &self.policy),
            ("panel", &self.panel),
        ]
    }
    fn url(&self, base: &str) -> String {
        let mut query = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in self.pairs() {
            if !v.is_empty() {
                query.append_pair(k, v);
            }
        }
        if !self.group.is_empty() {
            query.append_pair("group", &self.group);
        }
        if self.page > 0 {
            query.append_pair("page", &self.page.to_string());
        }
        let query = query.finish();
        if query.is_empty() {
            base.into()
        } else {
            format!("{base}?{}", escape(&query))
        }
    }
    fn interval(&self, rows: &[&Flow], end: i64) -> (i64, i64, i64) {
        let latest = rows.iter().map(|r| r.bucket).max().unwrap_or(end) / 12 * 12;
        match self.range.as_str() {
            "day" => (end - 287, end + 1, 12),
            "today" => (end / 288 * 288, end + 1, 12),
            _ => {
                let start = self
                    .range
                    .parse::<i64>()
                    .ok()
                    .filter(|n| (end - 299..=end).contains(n))
                    .unwrap_or(latest);
                (start, start + 12, 1)
            }
        }
    }
}

pub async fn dashboard(
    Extension(mut feed): Extension<Feed>,
    Query(f): Query<Filters>,
    headers: HeaderMap,
) -> Response {
    if feed.borrow_and_update().is_none() {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), feed.changed()).await;
    }
    let Some(data) = feed.borrow().clone() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    render(&data, f, &headers, "/dashboard")
}

pub async fn home(Query(f): Query<Filters>, headers: HeaderMap) -> Response {
    // End at a full hour so the first chart visitors see is never almost empty.
    render(&sample(now() / 3600 * 3600 - 1), f, &headers, "/")
}

pub async fn demo(Query(f): Query<Filters>, headers: HeaderMap) -> Response {
    render(&sample(now()), f, &headers, "/demo")
}

fn link(url: &str, text: &str) -> String {
    format!(
        r##"<a class="text-violet-700 dark:text-violet-300 hover:text-slate-950 dark:hover:text-white" href="{url}" hx-get="{url}" hx-target="#view" hx-push-url="true">{text}</a>"##
    )
}
fn select(name: &str, title: &str, current: &str, items: &[(&str, &str)]) -> String {
    let mut html = format!(
        r#"<select id="field-{name}" class="form-select min-w-0 max-w-full cursor-pointer truncate rounded-lg border border-slate-500 bg-white dark:bg-[#181b24] py-2 pl-3 pr-10 text-sm" aria-label="{title}" name="{name}">"#
    );
    for &(value, text) in items {
        let selected = if value == current { " selected" } else { "" };
        html += &format!(
            r#"<option value="{}"{selected}>{}</option>"#,
            escape(value),
            escape(text)
        );
    }
    html + "</select>"
}
fn toolbar(base: &str, data: &Dataset, f: &Filters) -> String {
    let mut names = format!(
        r#"<input type="hidden" name="project" value="{}">"#,
        escape(&f.project)
    );
    if data.len() > 1 {
        let projects = data
            .keys()
            .map(|n| (n.as_str(), n.as_str()))
            .collect::<Vec<_>>();
        names = select("project", "Project", &f.project, &projects);
    }
    let status = select(
        "status",
        "Status",
        &f.status,
        &[
            ("", "All reports"),
            ("Reported", "Reported"),
            ("Blocked", "Blocked"),
            ("Unknown", "Unknown"),
        ],
    );
    let mut ranges = vec![
        ("", "Latest hour"),
        ("day", "Last 24 hours"),
        ("today", "Today (UTC)"),
    ];
    if f.range.parse::<i64>().is_ok() {
        ranges.push((&f.range, "Selected hour"))
    }
    let range = select("range", "Time range", &f.range, &ranges);
    let mut hidden = hidden_field("refresh", &f.refresh) + &hidden_field("sort", &f.sort);
    let mut chips = String::new();
    let mut options = String::new();
    let rows = &data[&f.project].rows;
    if !f.panel.is_empty() {
        hidden += &hidden_field("panel", &f.panel);
    }
    for (name, title, value) in [
        ("site", "Site", &f.site),
        ("kind", "File type", &f.kind),
        ("by", "Requested by", &f.by),
        ("source", "Requested from", &f.source),
        ("path", "Path", &f.path),
        ("document", "Page", &f.document),
        ("provider", "Provider", &f.provider),
        ("policy", "Policy", &f.policy),
        ("status", "Status", &f.status),
        ("q", "Search", &f.q),
        ("range", "Time", &f.range),
    ] {
        if matches!(name, "site" | "kind" | "by" | "source") {
            let mut values: BTreeSet<_> = rows
                .iter()
                .map(|r| match name {
                    "site" => r.site.as_str(),
                    "by" => r.initiator(),
                    "source" => r.source(),
                    _ => r.kind(),
                })
                .collect();
            if !value.is_empty() {
                values.insert(value);
            }
            let mut items = vec![("", "Any")];
            items.extend(values.into_iter().map(|v| (v, label(v))));
            let field = select(name, title, value, &items);
            options += &format!(
                r#"<label class="grid gap-1.5 text-xs text-slate-600 dark:text-slate-400 [&_select]:w-full [&_select]:text-sm [&_select]:text-slate-900 dark:[&_select]:text-white">{title}{field}</label>"#
            );
        }
        if value.is_empty() {
            continue;
        }
        let mut next = f.clone();
        next.group.clear();
        next.page = 0;
        match name {
            "site" => {
                next.site.clear();
                next.document.clear();
            }
            "kind" => next.kind.clear(),
            "by" => next.by.clear(),
            "source" => {
                next.source.clear();
                next.path.clear();
            }
            "document" | "provider" | "policy" => {
                hidden += &hidden_field(name, value);
                match name {
                    "document" => next.document.clear(),
                    "provider" => next.provider.clear(),
                    _ => next.policy.clear(),
                }
            }
            "path" => {
                hidden += &hidden_field(name, value);
                next.path.clear();
            }
            "status" => next.status.clear(),
            "q" => next.q.clear(),
            _ => next.range.clear(),
        }
        let text = if name == "range" {
            ranges
                .iter()
                .find(|(k, _)| k == value)
                .map_or("Selected hour", |(_, v)| *v)
        } else {
            label(value)
        };
        let text = escape(text);
        let url = next.url(base);
        chips += &format!(
            r##"<a href="{url}" hx-get="{url}" hx-target="#view" hx-push-url="true" aria-label="Remove {title} filter, {text}" title="{text}" class="inline-flex items-center gap-2 rounded-lg bg-violet-400/10 px-3 py-1.5 text-xs text-violet-950 dark:text-violet-100 ring-1 ring-inset ring-violet-300/20 hover:bg-violet-400/20 focus-visible:ring-2"><span class="text-violet-700 dark:text-violet-300">{title}</span><span class="max-w-56 truncate font-medium">{text}</span><span aria-hidden="true" class="text-base leading-4">×</span></a>"##
        );
    }
    if !chips.is_empty() {
        let reset = Filters {
            panel: f.panel.clone(),
            project: f.project.clone(),
            refresh: f.refresh.clone(),
            sort: f.sort.clone(),
            ..Default::default()
        };
        chips += &link(&reset.url(base), "Clear all filters");
    }
    let q = escape(&f.q);
    format!(
        r##"<form id="filters" action="{base}" hx-get="{base}" hx-target="#view" hx-push-url="true" hx-trigger="submit" hx-sync="#view:replace" class="flex flex-wrap items-center gap-3 py-4">
    {names}{hidden}<label class="flex items-center gap-2 rounded-lg border border-slate-200 dark:border-white/10 bg-white dark:bg-white/[.025] px-3 focus-within:ring-2 focus-within:ring-violet-700 dark:focus-within:ring-violet-300 min-w-44 flex-1">
    <svg aria-hidden="true" width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" class="text-slate-600 dark:text-slate-400"><circle cx="10" cy="10" r="7"/><path d="m15 15 6 6"/></svg>
    <input id="query" type="search" aria-label="Search reports" name="q" value="{q}" placeholder="Search reports…" class="form-input min-w-0 flex-1 border-0 bg-transparent py-2 px-0 text-sm focus:ring-0 placeholder:text-slate-600 dark:placeholder:text-slate-400 outline-none">
    <button class="cursor-pointer rounded size-7 text-slate-600 dark:text-slate-400 hover:text-slate-950 dark:hover:text-white" aria-label="Search" title="Search">↵</button></label>
    <div class="relative"><button id="filter-menu" type="button" popovertarget="extra" class="flex cursor-pointer items-center gap-2 rounded-lg border border-slate-200 dark:border-white/10 bg-white dark:bg-[#181b24] px-3 py-2 hover:bg-slate-100 dark:hover:bg-white/10 [anchor-name:--filters]">
    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M3 7h5m5 0h8M3 17h9m5 0h4"/><circle cx="10" cy="7" r="2.5"/><circle cx="15" cy="17" r="2.5"/></svg>Filters</button>
    <div id="extra" popover class="m-auto w-72 rounded-xl border border-slate-200 dark:border-white/10 bg-white dark:bg-[#1d202b] p-4 shadow-xl shadow-slate-300/50 dark:shadow-black/40 open:grid open:gap-3 supports-[position-area:bottom]:[position-anchor:--filters] supports-[position-area:bottom]:[position-area:bottom] supports-[position-area:bottom]:mt-2">{options}</div></div>
    {status}{range}</form><div class="flex flex-wrap items-center gap-2 pb-4 text-xs [&>a:last-child]:ml-1 empty:hidden">{chips}</div>"##
    )
}

fn hidden_field(name: &str, value: &str) -> String {
    format!(
        r#"<input type="hidden" name="{name}" value="{}">"#,
        escape(value)
    )
}

fn refresh_controls(base: &str, f: &Filters) -> String {
    let refresh = select(
        "refresh",
        "Auto refresh",
        &f.refresh,
        &[
            ("", "1 min"),
            ("0", "Off"),
            ("5", "5 sec"),
            ("300", "5 min"),
            ("900", "15 min"),
        ],
    );
    let mut fields = String::new();
    for (name, value) in f.pairs() {
        if name != "refresh" && !value.is_empty() {
            fields += &hidden_field(name, value);
        }
    }
    if f.page > 0 {
        fields += &hidden_field("page", &f.page.to_string());
    }
    if !f.group.is_empty() {
        fields += &hidden_field("group", &f.group);
    }
    format!(
        r##"<form id="refresh" hx-trigger="submit" action="{base}" hx-get="{base}" hx-target="#view" hx-push-url="true" hx-sync="#view:replace" class="ml-auto flex items-center rounded-lg border border-slate-200 dark:border-white/10 [&_select]:border-0 [&_select]:bg-transparent">
    {fields}<button id="refresh-now" aria-label="Refresh now" title="Refresh now" class="cursor-pointer p-2.5 text-slate-700 dark:text-slate-300 hover:text-slate-950 dark:hover:text-white"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M20 11a8 8 0 1 0-2 7M20 4v7h-7"/></svg></button><span class="border-l border-slate-200 dark:border-white/10 pl-3 text-xs text-slate-600 dark:text-slate-400">Auto refresh</span>{refresh}</form>"##
    )
}

const CARD: &str =
    "rounded-2xl border border-slate-200 dark:border-white/10 bg-panel px-6 py-5 mb-5 shadow-card";
fn render(data: &Dataset, mut f: Filters, headers: &HeaderMap, base: &str) -> Response {
    if f.panel != "providers" {
        f.panel.clear();
    }
    if f.project.is_empty() {
        f.project = data.keys().next().cloned().unwrap_or_default()
    }
    let Some(project) = data.get(&f.project) else {
        if !f.project.is_empty() {
            return StatusCode::NOT_FOUND.into_response();
        }
        return page(
            "<main class=\"p-10\"><h1>No projects configured</h1></main>".into(),
            headers,
            base,
        );
    };

    let terms =
        f.q.split_whitespace()
            .map(str::to_lowercase)
            .collect::<Vec<_>>();
    let mut rows: Vec<_> = project
        .rows
        .iter()
        .filter(|r| r.matches(&f, &terms))
        .collect();
    let (start, end, step) = f.interval(&rows, now() / 300);
    rows.retain(|r| (start..end).contains(&r.bucket));
    rows.sort_by_key(|r| {
        (
            r.bucket,
            &r.site,
            &r.source,
            &r.path,
            &r.directive,
            &r.initiator,
            &r.disposition,
        )
    });
    if f.sort != "asc" {
        rows.reverse()
    }
    if !f.group.is_empty()
        && let Some(i) = rows.iter().position(|row| row.group_id == f.group)
    {
        f.page = i / 10;
    }
    let title = escape(&f.project);
    let brand = if base != "/dashboard" {
        "Demo project"
    } else {
        "Project"
    };
    let directory = f.panel == "providers";
    let nav = if directory {
        String::from(r#"<div class="h-5"></div>"#)
    } else {
        toolbar(base, data, &f)
    };
    let controls = refresh_controls(base, &f);
    let seconds = match f.refresh.as_str() {
        "5" => 5,
        "300" => 300,
        "900" => 900,
        "0" => 0,
        _ => 60,
    };
    let polling = if seconds == 0 {
        String::new()
    } else {
        format!(
            r##"hx-get="{}" hx-trigger="every {seconds}s" hx-target="#results" hx-select="#results" hx-swap="outerHTML" hx-sync="#view:drop""##,
            f.url(base)
        )
    };
    let content = if directory {
        let list = insights::providers(project, &f, base);
        format!(
            r#"<section id="providers" data-project="{title}" class="{CARD}"><h2 class="text-lg font-semibold">Providers</h2>{list}</section>"#
        )
    } else {
        let details = if !f.source.is_empty() && !rows.is_empty() {
            let body = insights::resources(&rows, &f, base);
            format!(
                r#"<section id="resource" class="{CARD}"><h2 class="text-base font-semibold">{}</h2><div class="max-h-96 overflow-auto">{body}</div></section>"#,
                escape(label(&f.source))
            )
        } else {
            String::new()
        };
        charts(&rows, start, end, step, &f, &details) + &log(&rows, &f, base)
    };
    let mut navigation = String::new();
    for (name, panel) in [("Reporting", ""), ("Providers", "providers")] {
        let mut target = f.clone();
        target.panel = panel.into();
        let url = target.url(base);
        let current = directory == (panel == "providers");
        navigation += &format!(
            r##"<a class="border-b-2 border-transparent py-3 font-medium text-slate-600 dark:text-slate-300 hover:no-underline aria-current:border-violet-500 aria-current:text-slate-950 dark:aria-current:text-white" aria-current="{current}" href="{url}" hx-get="{url}" hx-target="#view" hx-push-url="true">{name}</a>"##
        );
    }
    let (branding, tools) = if base == "/" {
        (r#"<strong>Interactive demo</strong><span class="text-xs text-slate-600 dark:text-slate-400">Sample data</span>"#.to_string(),r#"<a href="/demo">Full screen ↗</a>"#)
    } else {
        (
            format!(
                r#"<a href="/"><img src="/docs/owl.svg" width="42" alt="Nö!"></a><div class="grid"><span class="text-xs text-slate-600 dark:text-slate-400">{brand}</span><strong class="font-semibold">{title}</strong></div>"#
            ),
            r#"<noe-theme></noe-theme><a href="/docs/">Docs</a>"#,
        )
    };
    let html = format!(
        r##"<header class="border-b border-slate-200 dark:border-white/10 bg-masthead">
    <div class="mx-auto flex flex-wrap min-h-16 py-2 max-w-[1480px] items-center gap-4 px-6">{branding}<nav aria-label="Main" class="ml-4 flex gap-5">{navigation}</nav>{controls}{tools}</div></header>
    <main class="mx-auto max-w-[1480px] px-6 pb-6"><h1 class="sr-only">Reporting</h1>
    <div class="sticky top-0 z-30 bg-canvas">{nav}</div>
    <div id="results" tabindex="-1" {polling}>{content}</div></main>"##
    );
    let mut response = page(html, headers, base);
    if headers.get("hx-target").is_some_and(|v| v == "div#view") {
        let url = f.url(base).replace("&amp;", "&");
        if let Ok(value) = header::HeaderValue::from_str(&url) {
            response.headers_mut().insert("hx-push-url", value);
        }
    }
    response
}

fn page(html: String, headers: &HeaderMap, base: &str) -> Response {
    let response = if headers
        .get("hx-request-type")
        .is_some_and(|v| v == "partial")
    {
        html
    } else {
        let template = if base == "/" {
            include_str!("../dashboard/home.html")
        } else {
            include_str!("../dashboard/index.html")
        };
        template.replace("<!--view-->", &html)
    };
    ([(header::CONTENT_SECURITY_POLICY,"default-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'"),
      (header::VARY,"HX-Request-Type"),(header::CACHE_CONTROL,"no-store")],Html(response)).into_response()
}

fn charts(rows: &[&Flow], start: i64, end: i64, step: i64, f: &Filters, insights: &str) -> String {
    let mut links = BTreeMap::new();
    let mut bins = BTreeMap::new();
    let mut types = BTreeMap::new();
    let mut hosts = BTreeMap::new();
    let mut targets = BTreeSet::new();
    let mut documents = BTreeSet::new();
    let show_paths = !f.source.is_empty() || !f.path.is_empty();
    let show_pages =
        (!f.site.is_empty() || !f.document.is_empty()) && rows.iter().any(|r| r.document.is_some());
    let mut providers = BTreeMap::<_, BTreeSet<_>>::new();
    if f.provider.is_empty() && !show_paths {
        for r in rows {
            if let Some(name) = &r.provider {
                providers.entry(name).or_default().insert(r.source());
            }
        }
    }
    for r in rows {
        let suffix = if show_paths {
            r.path.as_deref().unwrap_or_default()
        } else {
            ""
        };
        let target = format!("{}{suffix}", r.source());
        let destination = match &r.provider {
            Some(name) if providers.get(name).is_some_and(|group| group.len() > 1) => {
                ("provider", name.clone())
            }
            _ => ("source", target),
        };
        let page = match &r.document {
            Some(url) if show_pages => ("document", url.clone()),
            _ => ("site", r.site.clone()),
        };
        documents.insert(page.clone());
        targets.insert(destination.clone());
        let keys = [
            page,
            ("by", r.initiator().to_string()),
            destination,
            ("kind", r.kind().into()),
        ];
        for pair in keys.windows(2) {
            *links
                .entry((pair[0].clone(), pair[1].clone(), r.status()))
                .or_insert(0_u64) += r.count;
        }
        *bins
            .entry(((r.bucket - start) / step, r.kind()))
            .or_insert(0_u64) += r.count;
        *types.entry(r.kind()).or_insert(0_u64) += r.count;
        *hosts.entry(r.source()).or_insert(0_u64) += r.count;
    }
    let edges: Vec<_> = links.into_iter().collect();
    let times: Vec<_> = bins.into_iter().collect();
    let height = targets.len().max(types.len()).max(documents.len()).max(
        rows.iter()
            .map(|r| r.initiator())
            .collect::<BTreeSet<_>>()
            .len(),
    );
    let first = if show_pages { "Page" } else { "Site" };
    let payload = serde_json::json!({ "edges":edges,"times":times,"types":types,"hosts":hosts,"start":start,"end":end,"step":step });
    let encoded = escape(&payload.to_string());
    let height = (height * 40 + 70).max(112);
    let total: u64 = rows.iter().map(|r| r.count).sum();
    let empty = if rows.is_empty() {
        "No matching reports"
    } else {
        ""
    };
    format!(
        r#"<section class="{CARD}" id="charts" data-series="{encoded}">
    <div class="flex items-center gap-3"><h2 class="font-semibold text-base">Resource requests</h2><span role="status" class="text-xs text-slate-600 dark:text-slate-400">{total} reports</span></div>
    <div class="mt-6 grid items-center font-medium text-[13px] grid-cols-[17%_11.5%_23%_23%_11.5%_14%] text-slate-600 dark:text-slate-400"><span class="pr-3 text-right">{first}</span><span class="col-start-3 text-center">Requested by</span><span class="text-center">Requested from</span><span class="col-start-6 pl-3">File type</span></div>
    <div style="height:{height}px"><div id="flow" class="grid h-full place-items-center overflow-hidden">{empty}</div></div>
    <p class="border-t border-slate-200 dark:border-white/10 pt-3 text-xs text-slate-600 dark:text-slate-400"><img class="mr-1 inline-block size-4" src="/shield.svg" alt=""> Grey lines show blocked requests.</p></section>
    {insights}
    <section class="{CARD}"><h2 class="font-semibold text-base">Reports over time</h2><div id="timeline" class="h-48"></div></section>
    <div class="grid md:grid-cols-2 gap-x-4"><section class="{CARD} min-w-0"><h2 class="font-semibold text-base">Requested from</h2><div class="h-40" id="hosts"></div></section>
    <section class="{CARD} min-w-0"><h2 class="font-semibold text-base">File types</h2><div class="h-40" id="types"></div></section></div>"#
    )
}

fn type_label(kind: &str) -> String {
    format!(
        r#"<span class="inline-flex items-center gap-1.5"><img class="size-4" data-kind="{kind}" src="/icons/{kind}" alt="">{kind}</span>"#
    )
}

fn log(rows: &[&Flow], f: &Filters, base: &str) -> String {
    let mut next = f.clone();
    next.group.clear();
    next.page = 0;
    let ascending = f.sort == "asc";
    next.sort = if ascending {
        String::new()
    } else {
        "asc".into()
    };
    let order = link(
        &next.url(base),
        if ascending {
            "Oldest first ↑"
        } else {
            "Newest first ↓"
        },
    );
    let columns = "grid-cols-[10.5rem_6rem_1fr_1.25fr_0.85fr_4rem]";
    let mut html = format!(
        r#"<section class="{CARD}"><div class="flex justify-between mb-4"><h2 class="font-semibold text-base">Report groups <span class="ml-1 font-normal text-sm text-slate-600 dark:text-slate-400">5-minute intervals</span></h2>{order}</div>
        <div class="grid {columns} gap-3 pb-2 text-xs font-medium text-slate-600 dark:text-slate-400"><span>Local time</span><span>Status</span><span>Site</span><span>Requested from</span><span>File type</span><span class="text-right">Reports</span></div>"#
    );
    let index = f.page.min(rows.len().saturating_sub(1) / 10);
    for r in rows.iter().skip(index * 10).take(10) {
        let expanded = f.group == r.group_id;
        let mut toggle = f.clone();
        toggle.group = if expanded {
            String::new()
        } else {
            r.group_id.clone()
        };
        let url = toggle.url(base);
        let arrow = if expanded { "⌄" } else { "›" };
        html += &format!(
            r##"<a id="group-{id}" href="{url}" hx-get="{url}" hx-target="#view" hx-push-url="true" aria-expanded="{expanded}" class="grid border-t border-slate-200 dark:border-white/10 {columns} hover:bg-slate-50 dark:hover:bg-white/5 gap-3 py-3 text-sm">
        <time class="text-slate-600 dark:text-slate-400" data-time="{}"></time><span>{}</span><span class="truncate">{}</span><span class="truncate">{}</span><span>{}</span><span class="text-right">{} {arrow}</span></a>"##,
            r.bucket * 300,
            if r.status() == "Blocked" {
                r#"<img src="/shield.svg" alt="" class="mr-1 inline-block size-4">Blocked"#
            } else {
                r.status()
            },
            escape(label(&r.site)),
            escape(label(r.source())),
            type_label(r.kind()),
            r.count,
            id = escape(&r.group_id)
        );
        if expanded {
            if let Some(document) = &r.document {
                let target = Filters {
                    document: document.clone(),
                    page: 0,
                    group: String::new(),
                    ..f.clone()
                };
                html += &link(&target.url(base), &escape(label(document)));
            }
            let mut group = serde_json::to_value(r).unwrap();
            group["page"] = serde_json::json!(r.document);
            group["provider"] = serde_json::json!(r.provider);
            group["policy"] = serde_json::json!(r.policy);
            group["rule"] = serde_json::json!(r.rule);
            group["initiator"] = serde_json::json!(r.initiator);
            group["disposition"] = serde_json::json!(r.disposition);
            let body = escape(&serde_json::to_string_pretty(&group).unwrap());
            html += &format!(
                r#"<pre class="whitespace-pre-wrap break-all p-4 bg-slate-50 dark:bg-black/20 text-xs">{body}</pre>"#
            );
        }
    }
    html += "<div class=\"mt-3 flex justify-between\">";
    next = f.clone();
    next.group.clear();
    if index > 0 {
        next.page = index - 1;
        html += &link(&next.url(base), "← Previous")
    }
    if (index + 1) * 10 < rows.len() {
        next.page = index + 1;
        html += &link(&next.url(base), "Next →")
    }
    html + "</div></section>"
}

fn sample(time: i64) -> Dataset {
    let mut rows = Vec::new();
    for i in 0..288 * 6 {
        let bucket = time / 300 - i / 6;
        // Follow a working day, with a peak in the early afternoon.
        let busy = 15 + 5 * (12 - (bucket / 12 % 24 - 13).abs()).max(0);
        let (site, source, kind, by) = match i % 6 {
            0 => ("shop.test", "pay.test", "script-src", "shop.test"),
            1 => ("news.example", "photos.example", "img-src", "static.test"),
            2 => ("help.test", "chat.example", "script-src", "help.test"),
            3 => ("news.example", "fonts.test", "style-src", "news.example"),
            4 => ("shop.test", "cdn.test", "img-src", "static.test"),
            _ => ("help.test", "help.test", "style-src", "help.test"),
        };
        rows.push(Flow {
            site: format!("https://{site}"),
            document: Some(format!(
                "https://{site}{}",
                [
                    "/checkout",
                    "/stories",
                    "/support",
                    "/stories",
                    "/products",
                    "/contact"
                ][i as usize % 6]
            )),
            policy: Some(
                if i % 6 == 2 {
                    "Support policy"
                } else {
                    "Inventory"
                }
                .into(),
            ),
            rule: Some(
                if i % 6 == 2 {
                    "script-src 'self'"
                } else {
                    "default-src 'none'"
                }
                .into(),
            ),
            provider: None,
            first: bucket * 300,
            last: time - i / 6 * 300,
            group_id: format!("{bucket}-{}", i % 6),
            source: Some(format!("https://{source}")),
            initiator: Some(format!("https://{by}")),
            path: Some(
                [
                    "/checkout.js",
                    "/cover.webp",
                    "/widget.js",
                    "/news.css",
                    "/product.webp",
                    "/help.css",
                ][(i % 6) as usize]
                    .into(),
            ),
            directive: Some(kind.into()),
            disposition: Some(if i % 6 == 2 { "enforce" } else { "report" }.into()),
            bucket,
            count: ((bucket + i % 6 * 19) % 31 + 1 + if i < 6 { time % 300 / 5 } else { busy })
                as u64,
        });
    }
    let mut project = Project {
        rows,
        providers: BTreeMap::from([
            ("https://cdn.test".into(), "Media hosting".into()),
            ("https://photos.example".into(), "Media hosting".into()),
            ("https://pay.test".into(), "Payments".into()),
            ("https://chat.example".into(), "Support chat".into()),
        ]),
        ..Default::default()
    };
    project.assign_providers();
    Dataset::from([("Northstar".into(), project)])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filter_links_round_trip() {
        let f = Filters {
            project: "Northstar".into(),
            site: "https://shop.test".into(),
            kind: "Images".into(),
            source: "https://cdn.test".into(),
            path: "/a+b%20c.png".into(),
            by: "Unknown".into(),
            q: "a & b ? <\"Ö>".into(),
            status: "Reported".into(),
            range: "day".into(),
            refresh: "5".into(),
            sort: "asc".into(),
            page: 3,
            group: "test-group".into(),
            ..Default::default()
        };
        let href = f.url("/demo");
        assert!(!href.contains('<'));
        let uri = href.replace("&amp;", "&").parse().unwrap();
        let Query(decoded) = Query::<Filters>::try_from_uri(&uri).unwrap();
        assert_eq!(decoded.pairs(), f.pairs());
        assert_eq!(decoded.page, 3);
        assert_eq!(decoded.group, f.group);
    }

    #[tokio::test]
    async fn fragment_applies_filters_to_every_chart_and_log() {
        let mut h = HeaderMap::new();
        h.insert("hx-request-type", "partial".parse().unwrap());
        h.insert("hx-target", "div#view".parse().unwrap());
        let res = demo(
            Query(Filters {
                status: "Blocked".into(),
                q: "CHAT".into(),
                range: "day".into(),
                ..Default::default()
            }),
            h,
        )
        .await;
        assert_eq!(
            res.headers()["hx-push-url"],
            "/demo?project=Northstar&status=Blocked&q=CHAT&range=day"
        );
        let body = axum::body::to_bytes(res.into_body(), 100000).await.unwrap();
        let text = std::str::from_utf8(&body).unwrap();
        assert!(text.contains("chat.example") && text.contains("Next →"));
        let results = text.split_once("id=\"results\"").unwrap().1;
        assert!(results.contains("chat.example") && !results.contains("shop.test"));
        assert!(!text.contains("<html"));
    }
    #[test]
    fn clearing_filters_keeps_view_preferences() {
        let f = Filters {
            project: "Northstar".into(),
            range: "day".into(),
            refresh: "5".into(),
            sort: "asc".into(),
            status: "Blocked".into(),
            q: "chat".into(),
            page: 2,
            ..Default::default()
        };
        let bar = toolbar("/demo", &sample(now()), &f);
        assert!(bar.contains(r#"href="/demo?project=Northstar&amp;refresh=5&amp;sort=asc""#));
        assert!(bar.contains("Remove Status filter, Blocked"));
        assert!(!bar.contains("Auto refresh"));
        let controls = refresh_controls("/demo", &f);
        assert!(controls.contains("Auto refresh") && controls.contains(r#"name="page" value="2""#));
    }
}
