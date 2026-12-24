export type Flow = {
  bucket?: number;
  site: string;
  source: string | null;
  count: number;
  directive: string | null;
  file?: { path: string; status: number; type: string };
};

type Entry = {
  pageref?: string;
  request: { url: string; method: string };
  response: { status: number; content?: { mimeType?: string } };
  _resourceType?: string;
  _error?: unknown;
};

const types: Record<string, string> = {
  script: "Scripts", stylesheet: "Styles", image: "Images", font: "Fonts",
  xhr: "Connections", fetch: "Connections", media: "Media", document: "Documents",
  worker: "Workers", manifest: "Manifests"
};

function category(entry: Entry) {
  const key = entry._resourceType?.toLowerCase() || "";
  if (Object.hasOwn(types, key)) return types[key];
  const mime = entry.response.content?.mimeType || "";
  if (mime.startsWith("text/css")) return "Styles";
  if (mime.includes("javascript")) return "Scripts";
  if (mime.startsWith("image/")) return "Images";
  if (mime.startsWith("font/")) return "Fonts";
  if (mime.startsWith("text/html")) return "Documents";
  return "Other";
}

function httpUrl(value: string) {
  if (!URL.canParse(value)) return;
  const url = new URL(value);
  if (url.protocol === "https:" || url.protocol === "http:") return url;
}

// Only use document requests for attribution. A referrer can be an
// intermediate stylesheet, a frame or another resource.
export function readNetwork(text: string): Flow[] {
  const entries: Entry[] = JSON.parse(text).log.entries;
  if (!Array.isArray(entries)) throw Error();
  const sites = new Map<string,string>();
  const result: Flow[] = [];
  for (const entry of entries) {
    const url = httpUrl(entry.request.url);
    const status = entry.response.status;
    if (!url || entry._error || !Number.isInteger(status) || entry.request.method === "HEAD") continue;
    if (status !== 304 && (status < 200 || status >= 300 || status === 204 || status === 205)) continue;
    const type = category(entry);
    const page = entry.pageref || "";
    if (page && type === "Documents" && !sites.has(page)) sites.set(page, url.origin);
    result.push({
      site: sites.get(page) || "Unknown page",
      source: url.origin, count: 1, directive: null,
      file: { path: url.pathname, status, type }
    });
  }
  return result;
}
