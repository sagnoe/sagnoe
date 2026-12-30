use super::*;

fn time(seconds: i64) -> String {
    format!(r#"<time data-time="{seconds}"></time>"#)
}

fn action(f: &Filters, base: &str, text: &str, change: impl FnOnce(&mut Filters)) -> String {
    let mut next = f.clone();
    next.page = 0;
    next.group.clear();
    next.panel.clear();
    change(&mut next);
    link(&next.url(base), &escape(text))
}

fn note(text: &str) -> String {
    format!(r#"<p class="py-3 text-sm text-slate-600 dark:text-slate-300">{text}</p>"#)
}
fn line(left: &str, right: &str) -> String {
    format!(
        r#"<div class="flex items-center justify-between gap-5 border-t border-slate-200 py-3 dark:border-white/10"><div class="min-w-0 break-words">{left}</div><div class="shrink-0 text-right text-slate-600 dark:text-slate-300">{right}</div></div>"#
    )
}
pub(super) fn providers(project: &Project, filters: &Filters, base: &str) -> String {
    let f = Filters {
        project: filters.project.clone(),
        refresh: filters.refresh.clone(),
        range: "day".into(),
        ..Default::default()
    };
    let mut groups = BTreeMap::<&str, (BTreeSet<&str>, Option<i64>)>::new();
    for (origin, name) in &project.providers {
        groups.entry(name).or_default().0.insert(origin);
    }
    for row in &project.rows {
        if let Some(name) = &row.provider {
            let (origins, last) = groups.entry(name).or_default();
            origins.insert(row.source());
            *last = (*last).max(Some(row.last));
        }
    }
    let mut html = note(if base == "/dashboard" {
        "Last seen shows the latest browser report in the past 24 hours."
    } else {
        "Last seen covers the past 24 hours. Demo descriptions stay in this browser."
    });
    if groups.is_empty() {
        return note("No providers or external destinations yet.");
    }
    html += r#"<table class="w-full table-fixed text-left"><thead class="text-xs text-slate-600 dark:text-slate-400"><tr><th class="w-1/5 py-3">Provider</th><th class="w-1/4">Domains</th><th>Description</th><th class="w-40 text-right">Last seen</th></tr></thead><tbody>"#;
    for (name, (origins, last)) in groups {
        let title = if project.providers.values().any(|v| v == name) {
            action(&f, base, name, |n| n.provider = name.into())
        } else {
            "Unassigned".into()
        };
        let domains = origins
            .into_iter()
            .map(|origin| action(&f, base, label(origin), |n| n.source = origin.into()))
            .collect::<Vec<_>>()
            .join(" · ");
        let seen = last.map(time).unwrap_or_else(|| "No recent reports".into());
        let provider = escape(name);
        html += &format!(
            r#"<tr class="border-t border-slate-200 dark:border-white/10"><td class="break-words py-4 pr-3">{title}</td><td class="break-words pr-3">{domains}</td>
        <td class="py-2"><form data-provider="{provider}" class="flex items-center gap-2"><input disabled aria-label="Description for {provider}" maxlength="500" placeholder="Add description" class="min-w-0 flex-1 rounded-md border border-transparent bg-transparent px-2 py-2 placeholder:text-slate-600 dark:placeholder:text-slate-400 hover:border-(--edge) focus:border-(--edge)"><button hidden class="cursor-pointer rounded-lg border border-(--edge) bg-(--control) px-3 py-1">Save</button><output class="text-xs"></output></form></td>
        <td class="text-right text-xs text-slate-600 dark:text-slate-300">{seen}</td></tr>"#
        );
    }
    html + "</tbody></table>"
}

pub(super) fn resources(rows: &[&Flow], f: &Filters, base: &str) -> String {
    let mut groups = BTreeMap::<_, (i64, i64, u64)>::new();
    for r in rows {
        let key = (
            &r.path,
            &r.site,
            &r.document,
            r.initiator(),
            r.status(),
            &r.policy,
            &r.rule,
            &r.directive,
        );
        let entry = groups.entry(key).or_insert((r.first, r.last, 0));
        entry.0 = entry.0.min(r.first);
        entry.1 = entry.1.max(r.last);
        entry.2 += r.count;
    }
    let mut html =
        note("First and last report in this selection. Policy details come from browser reports.");
    for ((path, site, document, by, status, policy, rule, directive), (first, last, count)) in
        groups
    {
        let file = match path {
            Some(path) => action(f, base, path, |n| n.path = path.clone()),
            None => "Resource path unavailable".into(),
        };
        let page = match document {
            Some(url) => action(f, base, label(url), |n| n.document = url.clone()),
            None => format!("{} · Page path unavailable", escape(label(site))),
        };
        let policy = match policy {
            Some(id) => action(f, base, id, |n| {
                n.policy = id.clone();
                n.status = status.into()
            }),
            None => "Policy unavailable".into(),
        };
        let rule = escape(
            rule.as_deref()
                .or(directive.as_deref())
                .unwrap_or("Rule unavailable"),
        );
        let by = escape(label(by));
        let left = format!(
            r#"{file} · {status} · {policy} <code class="ml-1 text-xs">{rule}</code><div class="mt-1 text-xs text-slate-600 dark:text-slate-300">{page} · Requested by {by}</div>"#
        );
        html += &line(
            &left,
            &format!(
                "{count} reports<br><span class=\"text-xs\">{} – {}</span>",
                time(first),
                time(last)
            ),
        );
    }
    html
}
