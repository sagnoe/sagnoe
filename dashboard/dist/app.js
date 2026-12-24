import { readNetwork } from "./network.js";
let capture;
const colors = { site: "#8797b5", external: "#f3745f", internal: "#24b59e", other: "#98a2b3" };
const el = (id) => document.getElementById(id);
const project = el("project");
const site = el("site");
const chart = echarts.init(el("chart"), undefined, { renderer: "svg" });
const dark = matchMedia("(prefers-color-scheme: dark)");
const number = new Intl.NumberFormat("en-US").format;
const describe = (n, label) => number(n) + " " + label + (n === 1 ? "" : "s");
const label = (name) => name.replace(/^https:\/\//, "");
let projects = {};
let source = "";
let resource = "";
let file = "";
let expanded = false;
const categories = {
    "script-src": "Scripts", "script-src-elem": "Scripts", "script-src-attr": "Scripts",
    "style-src": "Styles", "style-src-elem": "Styles", "style-src-attr": "Styles",
    "img-src": "Images", "font-src": "Fonts", "media-src": "Media", "connect-src": "Connections",
    "worker-src": "Workers", "child-src": "Frames & workers", "frame-src": "Frames",
    "object-src": "Objects", "manifest-src": "Manifests", "form-action": "Forms",
    "frame-ancestors": "Embedding", "base-uri": "Base URLs"
};
function typeId(row) {
    if (row.file)
        return "type:" + row.file.type;
    const key = row.directive || "Other";
    return "type:" + (Object.hasOwn(categories, key) ? categories[key] : "Other");
}
function selectOptions(element, names, all) {
    const previous = element.value;
    const options = names.map(name => new Option(label(name), name));
    if (all)
        options.unshift(new Option(all, ""));
    element.replaceChildren(...options);
    if (names.includes(previous))
        element.value = previous;
    element.disabled = options.length <= 1;
}
// A host can be internal on one site and external on another.
function destination(flow) {
    const name = flow.source || "Unspecified";
    const kind = name === flow.site ? "internal" : /^https?:/.test(name) ? "external" : "other";
    return { id: kind + ":" + name, name, kind };
}
function totals(rows, key) {
    const sums = new Map();
    for (const row of rows) {
        const id = key(row);
        sums.set(id, (sums.get(id) || 0) + row.count);
    }
    return new Map([...sums].sort((a, b) => b[1] - a[1]));
}
const hourMs = 3600000;
const clock = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
const palette = {
    Scripts: "#9182ef", Styles: "#ee987a", Images: "#2abaad", Workers: "#e5b858",
    Fonts: "#599de3", Connections: "#e484b7", Media: "#7cab54", Frames: "#ad7d56"
};
let selected = "latest";
let currentInterval = "day";
const tip = el("tip");
const hideTip = () => { tip.hidden = true; };
function moveTip(x, y) {
    const w = tip.offsetWidth, h = tip.offsetHeight;
    tip.style.left = Math.max(8, x + w + 24 < innerWidth ? x + 16 : x - w - 16) + "px";
    tip.style.top = Math.max(8, y + h + 24 < innerHeight ? y + 16 : y - h - 16) + "px";
}
window.addEventListener("scroll", hideTip, true);
window.addEventListener("blur", hideTip);
document.addEventListener("keydown", event => { if (event.key === "Escape")
    hideTip(); });
function share(value, total) {
    const pct = total ? value * 100 / total : 0;
    if (pct > 0 && pct < 0.1)
        return "<0.1%";
    if (pct > 99.9 && pct < 100)
        return ">99.9%";
    return Number(pct.toFixed(1)) + "%";
}
function showTip(name, value, total, groups) {
    el("tipLabel").textContent = name;
    el("tipCount").textContent = describe(value, capture ? "response" : "report");
    el("tipShare").textContent = share(value, total) + (groups ? " of day" : " of selection");
    const list = el("tipRows");
    list.replaceChildren();
    groups?.forEach((n, id) => {
        const line = document.createElement("div");
        line.className = "flex items-center gap-2 text-xs";
        const dot = document.createElement("i");
        dot.className = "size-2 rounded-full";
        dot.style.backgroundColor = typeColor(id.slice(5));
        const amount = document.createElement("span");
        amount.className = "ml-auto tabular-nums";
        amount.textContent = number(n);
        line.append(dot, id.slice(5), amount);
        list.append(line);
    });
    tip.hidden = false;
}
document.addEventListener("mousemove", e => {
    if (!tip.hidden)
        moveTip(e.clientX, e.clientY);
});
function timeline(rows) {
    const end = Math.floor(Date.now() / hourMs);
    const buckets = Array.from({ length: 25 }, (_, i) => {
        const hour = end - 24 + i;
        const entries = rows.filter(row => row.hour === hour);
        return { hour, entries, groups: totals(entries, typeId), n: entries.reduce((n, r) => n + r.count, 0) };
    });
    const latest = buckets.filter(b => b.n).at(-1)?.hour ?? end;
    if (typeof selected === "number" && selected < end - 24)
        selected = "latest";
    const active = selected === "latest" ? latest : selected;
    currentInterval = active;
    const dayTotal = buckets.reduce((sum, b) => sum + b.n, 0);
    const max = Math.max(1, ...buckets.map(b => b.n));
    const types = [...totals(rows, typeId).keys()];
    const color = (key) => typeColor(key.slice(5));
    const time = (h) => clock.format(h === end - 24 ? Date.now() - 24 * hourMs : h * hourMs);
    const span = (h) => time(h) + " – " + (h === end ? "now" : time(h + 1));
    el("interval").textContent = active === "day" ? "Last 24 hours" : span(active);
    el("latest").setAttribute("aria-pressed", String(selected === "latest"));
    el("day").setAttribute("aria-pressed", String(selected === "day"));
    el("hours").replaceChildren(...buckets.map(({ hour, groups, n }, i) => {
        const button = document.createElement("button");
        button.className = "min-w-0 flex-1 cursor-pointer rounded-md pt-1 hover:bg-violet-400/15 aria-pressed:bg-violet-400/15";
        button.setAttribute("aria-pressed", String(hour === active));
        const description = [span(hour), describe(n, "report"), ...[...groups].map(([key, v]) => key.slice(5) + " " + number(v))].join(" · ");
        button.setAttribute("aria-label", description);
        button.onmouseenter = () => showTip(span(hour), n, dayTotal, groups);
        button.onfocus = () => {
            const box = button.getBoundingClientRect();
            showTip(span(hour), n, dayTotal, groups);
            moveTip(box.right, box.top);
        };
        button.onmouseleave = button.onblur = hideTip;
        const stack = document.createElement("span");
        stack.className = "mx-auto flex h-14 w-4/5 flex-col-reverse overflow-hidden rounded-sm border-b border-slate-400/40";
        for (const key of types) {
            const value = groups.get(key);
            if (!value)
                continue;
            const segment = document.createElement("i");
            segment.style.height = (100 * value / max) + "%";
            segment.style.backgroundColor = color(key);
            segment.className = "min-h-px";
            stack.append(segment);
        }
        const tick = document.createElement("span");
        tick.className = "mt-1 block h-5 text-xs whitespace-nowrap text-slate-500 tabular-nums dark:text-slate-400";
        if (i % 3 === 0)
            tick.textContent = hour === end ? "Now" : time(hour);
        tick.classList.add("relative", "left-1/2", "w-fit", "-translate-x-1/2");
        button.append(stack, tick);
        button.onclick = () => { selected = hour; clearDrill(); };
        return button;
    }));
    return active === "day" ? rows : buckets.find(b => b.hour === active)?.entries || [];
}
function clearDrill() {
    source = "";
    file = "";
    resource = "";
    expanded = false;
    render();
}
el("day").onclick = () => { selected = "day"; clearDrill(); };
el("latest").onclick = () => { selected = "latest"; clearDrill(); };
const rings = {
    origins: echarts.init(el("origins"), undefined, { renderer: "svg" }),
    types: echarts.init(el("types"), undefined, { renderer: "svg" })
};
const typeColor = (name) => palette[name] || colors.other;
function distribution(key, rows) {
    const ring = rings[key];
    const legend = el(key + "Key");
    const isType = key === "types";
    const values = totals(rows, isType ? typeId : row => row.source || "Unspecified");
    const total = rows.reduce((sum, row) => sum + row.count, 0);
    const items = [...values];
    const slices = items.length > 4 ? items.slice(0, 3) : items;
    if (items.length > 4)
        slices.push(["Remaining", items.slice(3).reduce((sum, item) => sum + item[1], 0)]);
    legend.replaceChildren();
    const data = slices.map(([id, value], index) => {
        const name = isType ? id.replace(/^type:/, "") : label(id);
        const color = isType ? typeColor(name)
            : !/^https?:/.test(id) ? colors.other
                : rows.every(row => row.source !== id || row.site === id) ? colors.internal : colors.external;
        const percent = share(value, total);
        const line = document.createElement("div");
        line.className = "flex items-center gap-2 text-[13px] text-slate-600 dark:text-slate-300";
        line.setAttribute("aria-label", name + " " + number(value) + " " + percent);
        const mark = document.createElement("i");
        mark.className = "size-2 shrink-0 rounded-full";
        mark.style.backgroundColor = color;
        const text = document.createElement("span");
        text.className = "truncate";
        text.textContent = name;
        const amount = document.createElement("span");
        amount.className = "ml-auto font-medium tabular-nums";
        amount.textContent = percent;
        line.append(mark, text, amount);
        line.onmouseenter = () => {
            showTip(name, value, total);
            ring.dispatchAction({ type: "highlight", seriesIndex: 0, dataIndex: index });
        };
        line.onmouseleave = () => {
            hideTip();
            ring.dispatchAction({ type: "downplay", seriesIndex: 0, dataIndex: index });
        };
        legend.append(line);
        return { name, value, itemStyle: { color } };
    });
    const series = {
        type: "pie", radius: ["66%", "88%"], label: { show: false }, data,
        padAngle: data.length > 1 ? 1 : 0, emphasis: { scaleSize: 3 }, cursor: "default",
        emptyCircleStyle: { color: "#98a2b333" }
    };
    if (!total)
        legend.textContent = "No data";
    ring.resize();
    ring.setOption({ animation: false, series: [series] }, true);
    ring.off("mouseover");
    ring.on("mouseover", event => showTip(event.name, Number(event.value), total));
}
for (const view of [chart, rings.origins, rings.types]) {
    view.on("mouseout", hideTip);
    view.on("globalout", hideTip);
}
function render() {
    hideTip();
    const all = capture ?? (Object.hasOwn(projects, project.value) ? projects[project.value] : []);
    selectOptions(site, [...totals(all, row => row.site).keys()], "All sites");
    const files = !!capture && !!(site.value || source || resource || file);
    const targetId = (row) => destination(row).id + (files ? row.file.path : "");
    el("rightHeading").textContent = files ? "File" : "Source";
    const scoped = all.filter(row => !site.value || site.value === row.site);
    const interval = capture ? scoped : timeline(scoped);
    const rows = interval.filter(row => (!source || destination(row).id === source) && (!file || targetId(row) === file) && (!resource || typeId(row) === resource));
    distribution("origins", rows);
    distribution("types", rows);
    const types = totals(rows, typeId);
    const sites = totals(rows, row => row.site);
    const sources = totals(rows, targetId);
    const count = rows.reduce((sum, row) => sum + row.count, 0);
    el("total").textContent = describe(count, capture ? "resource response" : "policy report");
    el("summary").textContent = "";
    breadcrumbs();
    const hidden = [
        sites.size > 10 ? describe(sites.size - 10, "more site") : "",
        sources.size > 10 ? describe(sources.size - 10, files ? "more file" : "more source") : ""
    ].filter(Boolean);
    el("more").hidden = !hidden.length;
    el("more").textContent = expanded ? "Return to top 10" : "Show " + hidden.join(" and ");
    showDetails(rows, count, types, sites);
    chart.clear();
    if (!count) {
        chart.setOption({ title: { text: project.value ? "No reports in this interval" : "No projects configured",
                left: "center", top: "middle", textStyle: { color: "#8993a5", fontSize: 18, fontWeight: "normal" } } });
        return;
    }
    const visible = (sums) => new Set([...sums.keys()].slice(0, expanded ? sums.size : 10));
    const left = visible(sites), right = visible(sources);
    const names = new Map();
    const counts = new Map();
    const nodes = [];
    const links = [];
    const width = Math.min(290, Math.floor(el("chart").clientWidth * 0.275));
    function column(sums, shown, isSite) {
        let rest = 0;
        for (const [id, n] of sums) {
            if (!shown.has(id)) {
                rest += n;
                continue;
            }
            const kind = isSite ? "site" : id.split(":")[0];
            add(id, isSite ? id : id.slice(id.indexOf(":") + 1), n, colors[kind]);
        }
        if (rest)
            add(isSite ? "moreSites" : "moreSources", "+" + describe(sums.size - shown.size, isSite ? "site" : files ? "file" : "source"), rest, colors.other);
        function add(id, title, n, color) {
            const path = files && !isSite && id !== "moreSources" ? new URL(title).pathname : "";
            const text = path || label(title);
            names.set(id, label(title));
            counts.set(id, n);
            const max = Math.floor((width - 34 - number(n).length * 8) / 7.6);
            const short = text.length <= max ? text : path ? "…" + path.slice(1 - max) : text.slice(0, Math.max(3, max - 9)) + "…" + text.slice(-8);
            nodes.push({ name: id, depth: isSite ? 0 : 2, itemStyle: { color, borderRadius: 3 },
                label: { position: isSite ? "left" : "right", distance: 14,
                    formatter: isSite ? short + "   {n|" + number(n) + "}" : "{n|" + number(n) + "}   " + short } });
        }
    }
    column(sites, left, true);
    column(sources, right, false);
    for (const [id, n] of types) {
        const name = id.slice(5);
        const color = typeColor(name);
        names.set(id, name);
        counts.set(id, n);
        nodes.push({
            name: id, depth: 1, itemStyle: { color, borderRadius: 3 },
            label: { position: "inside", align: "center", verticalAlign: "middle", fontWeight: 600,
                backgroundColor: dark.matches ? "#292a37" : "#f4f4ff", borderRadius: 6, padding: [5, 9],
                rich: { dot: { color, fontSize: 14 }, n: { fontSize: 13, color: dark.matches ? "#afb6c9" : "#697288" } },
                formatter: "{dot|●} " + name + "  {n|" + number(n) + "}" }
        });
    }
    // Aggregate each side independently. Recompute both from the same
    // filtered rows on selection so unrelated sites and sources disappear.
    for (const side of ["left", "right"]) {
        const pairs = totals(rows, row => {
            const target = targetId(row);
            return JSON.stringify(side === "left"
                ? [left.has(row.site) ? row.site : "moreSites", typeId(row)]
                : [typeId(row), right.has(target) ? target : "moreSources"]);
        });
        for (const [pair, value] of pairs) {
            const [from, to] = JSON.parse(pair);
            links.push({ source: from, target: to, value });
        }
    }
    const size = Math.max(left.size, right.size, types.size) + (el("more").hidden || expanded ? 0 : 1);
    el("chart").style.minHeight = size * 32 + "px";
    const height = el("chart").clientHeight;
    chart.resize();
    const inset = Math.max(12, (chart.getHeight() - Math.max(150, size * 96)) / 2);
    const series = {
        type: "sankey", data: nodes, links, left: width, right: width, top: inset, bottom: inset,
        nodeWidth: 10, nodeGap: Math.min(32, Math.floor(height / (size * 1.55))), layoutIterations: 0,
        draggable: false, animation: false, emphasis: { focus: "adjacency", lineStyle: { opacity: 0.72 } },
        label: { fontFamily: "system-ui", fontSize: 13, fontWeight: 500, color: dark.matches ? "#edeef6" : "#23263b",
            rich: { n: { fontFamily: "system-ui", fontWeight: 600, fontSize: 13, color: dark.matches ? "#afb6c9" : "#697288" } } },
        lineStyle: { color: "gradient", curveness: 0.52, opacity: dark.matches ? 0.48 : 0.37 }
    };
    chart.setOption({ animation: false, series: [series] });
    chart.off("mouseover");
    chart.on("mouseover", event => {
        const d = event.data;
        const title = d.source && d.target ? names.get(d.source) + " → " + names.get(d.target) : names.get(d.name);
        showTip(title || event.name, counts.get(d.name) ?? Number(event.value), count);
    });
}
function breadcrumbs() {
    project.hidden = !!capture || project.options.length <= 1;
    el("projectHome").hidden = !project.hidden;
    el("projectHome").textContent = capture ? "Local capture" : project.value || "Nö!";
    const trail = el("trail");
    trail.replaceChildren();
    function crumb(name, clear) {
        const slash = document.createElement("span");
        slash.className = "text-lg font-light text-slate-400";
        slash.textContent = "/";
        const part = document.createElement("button");
        part.className = "cursor-pointer truncate rounded-md p-1 hover:bg-slate-400/10";
        part.textContent = name;
        part.title = "Remove " + name;
        part.onclick = () => { clear(); render(); };
        trail.append(slash, part);
    }
    if (resource)
        crumb(resource.slice(5), () => { resource = source = file = ""; });
    if (source)
        crumb(label(source.slice(source.indexOf(":") + 1)), () => { source = file = ""; });
    if (file)
        crumb(new URL(file.slice(file.indexOf(":") + 1)).pathname, () => { file = ""; });
}
el("projectHome").onclick = reset;
function reset() { site.value = ""; source = ""; file = ""; resource = ""; expanded = false; render(); }
chart.on("click", event => {
    const d = event.data;
    const from = d.source || d.name, to = d.target || d.name;
    if (from === "moreSites" || to === "moreSources")
        expanded = true;
    else {
        if (!capture)
            selected = currentInterval;
        if (from.startsWith("type:"))
            resource = from;
        if (to.startsWith("type:"))
            resource = to;
        if (/^https?:/.test(from) || from === "Unknown page")
            site.value = from;
        if (/^(external|internal|other):/.test(to)) {
            if (capture && el("rightHeading").textContent === "File")
                file = to;
            else
                source = to;
        }
    }
    render();
});
project.onchange = () => { selected = "latest"; reset(); };
site.onchange = () => { selected = "latest"; clearDrill(); };
el("reset").onclick = reset;
el("more").onclick = () => { expanded = !expanded; render(); };
dark.onchange = render;
window.onresize = render;
const auto = el("auto");
const manual = el("refresh");
let timer;
try {
    const saved = localStorage.getItem("refreshMinutes");
    if (saved && [...auto.options].some(option => option.value === saved))
        auto.value = saved;
}
catch { /* Storage can be disabled. */ }
function schedule() {
    clearTimeout(timer);
    if (!capture && Number(auto.value) > 0)
        timer = window.setTimeout(refresh, Number(auto.value) * 60000);
}
auto.onchange = () => {
    try {
        localStorage.setItem("refreshMinutes", auto.value);
    }
    catch { /* Use the tab setting. */ }
    schedule();
};
manual.onclick = refresh;
async function refresh() {
    if (manual.disabled || capture)
        return;
    manual.disabled = true;
    clearTimeout(timer);
    try {
        const response = await fetch("/api/reporting", { signal: AbortSignal.timeout(15000) });
        if (response.status === 401) {
            projects = {};
            selectOptions(project, []);
            reset();
            el("summary").textContent = "Sign in again.";
            return;
        }
        if (!response.ok)
            throw Error();
        projects = await response.json();
        selectOptions(project, Object.keys(projects));
        if (!capture)
            render();
        manual.title = "Refresh now · Last checked " + new Date().toLocaleTimeString();
    }
    catch {
        el("summary").textContent = "Could not refresh reports. Use the refresh button to retry.";
    }
    finally {
        manual.disabled = false;
        schedule();
    }
}
const picker = el("network");
el("choose").onclick = () => picker.click();
picker.onchange = async () => {
    const file = picker.files?.[0];
    if (!file)
        return;
    picker.value = "";
    try {
        const rows = readNetwork(await file.text());
        if (!rows.length)
            throw Error();
        capture = rows;
        clearTimeout(timer);
        reset();
    }
    catch {
        el("summary").textContent = "Choose a network archive with successful responses.";
    }
};
el("close").onclick = () => { capture = undefined; reset(); void refresh(); };
function showDetails(rows, count, types, sites) {
    el("refreshControls").hidden = !!capture;
    el("period").hidden = !!capture;
    el("choose").hidden = !!capture;
    el("close").hidden = !capture;
    const details = el("details");
    details.replaceChildren();
    details.hidden = capture ? !file : !(source || resource || site.value);
    if (details.hidden || !rows.length)
        return;
    const heading = document.createElement("h2");
    heading.className = "text-lg font-semibold";
    const name = sites.size === 1 ? label(rows[0].site) : describe(sites.size, "site");
    const type = types.size === 1 ? typeId(rows[0]).slice(5).toLowerCase() : "resources";
    const own = rows.every(row => row.site === row.source);
    heading.textContent = capture ? "Response details"
        : name + " · " + type + (own ? " from the same site" : "");
    const note = document.createElement("p");
    note.className = "mt-1 mb-4 text-sm text-slate-500 dark:text-slate-400";
    note.textContent = capture
        ? "Successful responses and cache checks. Paths exclude query strings. Files stay in this tab."
        : describe(count, "policy report") + ". Reports omit file paths and cannot confirm downloads. Open a network export to see files.";
    details.append(heading, note);
    if (!capture)
        return;
    const list = document.createElement("ul");
    list.className = "max-h-80 overflow-auto divide-y divide-black/5 dark:divide-white/10";
    const files = totals(rows, row => JSON.stringify([row.file?.status, row.file?.type, row.source + row.file.path]));
    for (const [key, n] of files) {
        const [status, kind, path] = JSON.parse(key);
        const item = document.createElement("li");
        item.className = "flex gap-4 py-2 text-sm";
        for (const value of [String(status), kind, path, n > 1 ? "×" + number(n) : ""]) {
            const field = document.createElement("span");
            field.className = "first:text-teal-600 dark:first:text-teal-400 nth-2:w-28 nth-3:flex-1 nth-3:break-all nth-3:font-mono";
            field.textContent = value;
            item.append(field);
        }
        list.append(item);
    }
    details.append(list);
}
void refresh();
