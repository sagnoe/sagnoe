// Keep each resource recognizable across charts, on both card backgrounds.
const palette = {
    Scripts: ["#5659cc", "#a89bff"], Styles: ["#b74c2c", "#ffa07c"],
    Images: ["#00796c", "#40d3bc"], Workers: ["#985e08", "#e5b858"],
    Fonts: ["#2466af", "#71b4f8"], Connections: ["#ac407c", "#ec94c5"],
    Media: ["#4c791b", "#92c869"], Frames: ["#875f40", "#d29668"]
};
const color = (name) => (palette[name] ?? ["#5e6c81", "#a0aec0"])[isDark() ? 1 : 0];
const label = (s) => s.replace(/^https?:\/\//, "");
const views = [];
// A partial swap can settle the card height after the SVG has been created.
const sizes = new ResizeObserver(entries => {
    for (const { target, contentRect } of entries) {
        const chart = views.find(view => view.getDom() === target);
        if (chart && (chart.getHeight() !== Math.round(contentRect.height) || chart.getWidth() !== Math.round(contentRect.width)))
            chart.resize();
    }
});
const isDark = () => document.documentElement.classList.contains("dark");
const ink = () => isDark() ? "#d1d5e0" : "#334155";
const axis = () => isDark() ? "#abb4ce" : "#475569";
const tableTime = new Intl.DateTimeFormat(undefined, { dateStyle: "short", timeStyle: "short" });
const clock = new Intl.DateTimeFormat(undefined, { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
const tip = { renderMode: "richText", confine: true, backgroundColor: "#242634", borderWidth: 0, textStyle: { color: "#fff" } };
function plot(id, option) {
    const root = document.getElementById(id);
    root.setAttribute("role", "img");
    root.setAttribute("aria-label", root.closest("section").querySelector("h2").textContent);
    const chart = echarts.init(root, undefined, { renderer: "svg" });
    views.push(chart);
    sizes.observe(chart.getDom());
    chart.setOption({ animation: false, textStyle: { fontFamily: "system-ui" }, ...option });
    return chart;
}
// Let the same GET form handle chart selections, bookmarks and ordinary controls.
function filter(changes) {
    const form = document.querySelector("#filters");
    for (const [key, value] of Object.entries(changes)) {
        let input = form.elements.namedItem(key);
        if (!input) {
            input = document.createElement("input");
            input.type = "hidden";
            input.name = key;
            form.append(input);
        }
        if (input instanceof HTMLSelectElement && ![...input.options].some(o => o.value === value)) {
            input.add(new Option(value, value));
        }
        input.value = value;
    }
    form.requestSubmit();
}
function flow(data) {
    const column = { site: 0, document: 0, by: 1, source: 2, provider: 2, kind: 3 };
    const nodes = new Map();
    const points = new Map();
    const blocked = new Map();
    for (const [[, target, status], n] of data.edges) {
        if (column[target[0]] === 2 && status === "Blocked") {
            blocked.set(target[1], (blocked.get(target[1]) ?? 0) + n);
        }
    }
    function node(point) {
        const [field, value] = point;
        const name = JSON.stringify(point);
        if (nodes.has(name))
            return name;
        const depth = column[field];
        const fill = field === "kind" ? color(value) : (isDark() ? ["#79aaff", "#a89bff", "#48b3ed"] : ["#4672b4", "#665acb", "#1c86b8"])[depth];
        const inside = depth === 1 || depth === 2;
        const shield = depth === 2 && blocked.has(value);
        const glyph = shield ? "/shield.svg" : field === "kind" ? icon(value) : value === "Unknown" ? icon("Unknown") : "";
        const display = field === "document" ? new URL(value).pathname : label(value);
        const limit = Math.min(28, Math.floor(document.getElementById("flow").clientWidth * (inside ? .22 : .15) / 8) - (shield ? 3 : 0));
        const half = Math.max(4, Math.floor((limit - 1) / 2));
        const short = display.length > limit ? display.slice(0, half) + "…" + display.slice(-half) : display;
        points.set(name, point);
        nodes.set(name, { name, depth, itemStyle: { color: fill, borderRadius: 3 },
            label: { position: inside ? "inside" : depth === 0 ? "left" : "right", distance: 12,
                backgroundColor: inside ? (isDark() ? "#202a3a" : "#f5f8fc") : undefined,
                borderColor: inside ? (isDark() ? "#8398b9" : "#71829a") : undefined,
                borderWidth: inside ? 1 : 0, borderRadius: 7, padding: inside ? [5, 9] : 0, fontWeight: 500,
                rich: { glyph: { width: 16, height: 16, backgroundColor: { image: glyph } } },
                formatter: () => glyph ? "{glyph| } " + short : short, color: isDark() ? "#ffffff" : "#142139", fontSize: 14 } });
        return name;
    }
    const links = data.edges.map(([[a, b, status], value]) => ({
        source: node(a), target: node(b), value, status, lineStyle: { color: status === "Blocked" ? (isDark() ? "#aab4c6" : "#576579") : "gradient" }
    }));
    function path(d) {
        return (d.source && d.target ? [d.source, d.target] : [d.name]).map(key => points.get(key));
    }
    const series = { type: "sankey", data: [...nodes.values()], links,
        left: "17%", right: "14%", top: 22, bottom: 22, nodeGap: 32, layoutIterations: 0,
        draggable: false, nodeWidth: 10, emphasis: { focus: "adjacency" }, lineStyle: { opacity: isDark() ? .59 : .57 } };
    const chart = plot("flow", { series: [series], tooltip: { ...tip, formatter: p => {
                if (Array.isArray(p))
                    return "";
                const chain = path(p.data);
                const [field, value] = chain[0];
                const hint = chain.length === 1 && column[field] === 2 && blocked.has(value)
                    ? "\n" + blocked.get(value) + " blocked" : "";
                return chain.map(([, v]) => v).join(" → ") + "\n" + p.value + " reports" + hint;
            } } });
    function choose(chain, status) {
        const changes = {};
        if (status)
            changes.status = status;
        for (const [field, value] of chain) {
            if (field === "source" && /^https?:/.test(value)) {
                const url = new URL(value);
                changes.source = url.origin;
                changes.path = url.pathname === "/" ? "" : url.pathname;
            }
            else
                changes[field] = value;
        }
        filter(changes);
    }
    chart.on("click", event => choose(path(event.data), event.data.status));
}
const icon = (name, stroke = color(name)) => "/icons/" + encodeURIComponent(name) + "?color=" + stroke.slice(1);
function timeline(d) {
    const bins = Array.from({ length: Math.ceil((d.end - d.start) / d.step) }, (_, i) => d.start + i * d.step);
    const values = new Map(Object.keys(d.types).map(name => [name, bins.map(() => 0)]));
    for (const [[index, name], n] of d.times)
        values.get(name)[index] = n;
    const chart = plot("timeline", {
        tooltip: { ...tip, trigger: "axis", formatter: items => {
                const list = Array.isArray(items) ? items : [items];
                return [list[0].name, ...list.map(item => item.seriesName + ": " + Number(item.value).toLocaleString())].join("\n");
            } }, legend: { type: "scroll", pageTextStyle: { color: ink() }, pageIconColor: ink(), data: [...values.keys()].map(name => ({ name, icon: "image://" + icon(name) })), itemWidth: 16, itemHeight: 16, top: 4, right: 0, itemGap: 18, textStyle: { color: ink() } },
        grid: { left: 60, right: 48, bottom: 28, top: 48 },
        xAxis: { type: "category", name: "Time", nameTextStyle: { color: axis() }, data: bins.map(t => clock.format(t * 300000)), axisTick: { show: false }, axisLine: { lineStyle: { color: isDark() ? "#48566b" : "#b3c0cd" } }, axisLabel: { color: axis(), margin: 12 } },
        yAxis: { type: "value", name: "Reports", nameTextStyle: { color: axis() }, minInterval: 1, axisLabel: { color: axis() }, splitLine: { lineStyle: { type: "dashed", color: isDark() ? "#334052" : "#d3dce4" } } },
        series: [...values].map(([name, data]) => ({ type: "bar", name, data, stack: "reports", itemStyle: { color: color(name) }, barWidth: "68%", barMaxWidth: 48 }))
    });
    const select = (index, kind) => filter(d.step === 12 ? { range: String(bins[index]), kind } : { kind });
    chart.on("click", e => select(e.dataIndex, e.seriesName));
    chart.on("legendselectchanged", e => filter({ kind: e.name }));
}
function distribution(id, counts) {
    const items = Object.entries(counts).sort((a, b) => b[1] - a[1]);
    const sliceColor = (name, i) => color(id === "types" ? name : Object.keys(palette)[i % 8]);
    const keyWidth = Math.min(210, document.getElementById(id).clientWidth * .58 - 100);
    const total = items.reduce((sum, [, count]) => sum + count, 0);
    const chart = plot(id, { tooltip: { ...tip, formatter: "{b} · {c} ({d}%)" },
        legend: { type: "scroll", pageTextStyle: { color: ink() }, pageIconColor: ink(), data: items.map(([name], i) => ({ name, icon: "image://" + icon(id === "hosts" ? "Domain" : name, sliceColor(name, i)) })), itemWidth: 16, itemHeight: 16, orient: "vertical", left: "40%", top: "center", itemGap: 8, pageIconSize: 10, pageButtonItemGap: 8, textStyle: { color: ink(), fontSize: 13,
                rich: {
                    key: { width: keyWidth, fontSize: 13 },
                    share: { width: 52, align: "right", fontWeight: 600, color: ink() }
                } },
            formatter: name => {
                const percent = 100 * counts[name] / total;
                return "{key|" + echarts.format.truncateText(label(name), keyWidth - 6, "13px system-ui", "…") + "}{share|" + (percent < 0.1 ? "<0.1" : +percent.toFixed(1)) + "%}";
            } },
        series: [{ type: "pie", center: ["20%", "50%"], radius: ["58%", "82%"], itemStyle: { borderWidth: 2, borderColor: getComputedStyle(document.documentElement).getPropertyValue("--panel").trim(), borderRadius: 3 }, label: { show: false },
                data: items.map(([name, value], i) => ({ name, value, itemStyle: {
                        color: sliceColor(name, i)
                    } })) }] });
    const select = (name) => filter(id === "types" ? { kind: name } : { source: name, path: "" });
    chart.on("click", e => select(e.name));
    chart.on("legendselectchanged", e => select(e.name));
}
function draw() {
    sizes.disconnect();
    for (const chart of views.splice(0))
        chart.dispose();
    for (const time of document.querySelectorAll("time[data-time]")) {
        const date = new Date(Number(time.dataset.time) * 1000);
        time.dateTime = date.toISOString();
        time.textContent = tableTime.format(date);
    }
    for (const img of document.querySelectorAll("img[data-kind]")) {
        img.src = icon(img.dataset.kind);
    }
    setupProviders();
    const raw = document.getElementById("charts")?.dataset.series;
    if (!raw)
        return;
    const data = JSON.parse(raw);
    if (data.edges.length)
        flow(data);
    timeline(data);
    distribution("hosts", data.hosts);
    distribution("types", data.types);
}
const view = document.getElementById("view");
view.addEventListener("change", event => {
    const field = event.target;
    if (!(field instanceof HTMLSelectElement) || !field.form)
        return;
    if (field.name === "site")
        field.form.querySelector('input[name="document"]')?.remove();
    if (field.name === "source") {
        field.form.querySelector('input[name="path"]')?.remove();
        field.form.querySelector('input[name="panel"]')?.remove();
    }
    field.form.requestSubmit();
});
// Let keyboard users finish reading data before a scheduled swap.
view.addEventListener("htmx:before:request", event => {
    if (event.target instanceof Element && event.target.id === "results" &&
        event.target.querySelector(":focus, form[data-provider] button:not([hidden])"))
        event.preventDefault();
});
let focusId = "";
view.addEventListener("htmx:before:swap", () => {
    const active = document.activeElement;
    focusId = "";
    if (active && view.contains(active))
        focusId = active.closest("#extra") ? "filter-menu" : active.id;
});
new MutationObserver(records => {
    if (!records.some(r => r.target === view || [...r.addedNodes].some(n => n instanceof Element && n.id === "results")))
        return;
    draw();
    if (focusId && document.activeElement === document.body) {
        (document.getElementById(focusId) ?? document.getElementById("query"))?.focus({ preventScroll: true });
    }
    focusId = "";
}).observe(view, { childList: true, subtree: true });
view.addEventListener("search", event => {
    if (event.target instanceof HTMLInputElement && !event.target.value)
        event.target.form?.requestSubmit();
});
window.addEventListener("noe-theme-change", draw);
draw();
async function setupProviders() {
    const panel = document.getElementById("providers");
    if (!panel || panel.dataset.ready)
        return;
    panel.dataset.ready = "true";
    const project = panel.dataset.project;
    const demo = location.pathname !== "/dashboard";
    const url = "/dashboard/descriptions?" + new URLSearchParams({ project });
    async function request(edit) {
        const response = await fetch(url, edit ? {
            method: "POST", headers: { "Content-Type": "application/json", "X-Noe-Edit": "1" }, body: JSON.stringify(edit)
        } : {});
        if (!response.ok)
            throw Error("Description request failed");
        return new Map(Object.entries(await response.json()));
    }
    try {
        const notes = demo ? new Map() : await request();
        for (const form of panel.querySelectorAll("form[data-provider]")) {
            const provider = form.dataset.provider;
            const key = JSON.stringify(["noe-demo", project, provider]);
            const input = form.querySelector("input");
            const save = form.querySelector("button");
            const status = form.querySelector("output");
            input.value = input.defaultValue = (demo ? localStorage.getItem(key) : notes.get(provider)) ?? "";
            input.disabled = false;
            input.oninput = () => {
                save.hidden = input.value === input.defaultValue;
                status.textContent = "";
            };
            form.onsubmit = async (event) => {
                event.preventDefault();
                if (save.disabled || save.hidden)
                    return;
                save.disabled = true;
                input.readOnly = true;
                try {
                    if (demo)
                        localStorage.setItem(key, input.value);
                    else
                        await request({ provider, description: input.value });
                    input.defaultValue = input.value;
                    save.hidden = true;
                    status.textContent = "Saved";
                }
                catch {
                    status.textContent = "Save failed";
                }
                finally {
                    save.disabled = false;
                    input.readOnly = false;
                }
            };
        }
    }
    catch {
        panel.querySelector("p").textContent = "Descriptions could not be loaded. Refresh to retry.";
    }
}
export {};
