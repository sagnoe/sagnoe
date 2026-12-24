# Test report delivery

Start with one report. Then let Chrome generate a real violation. Use a page you control and a separate test project.

## Set up the project

These examples use project `shop`, the sending site `https://shop.example.org` and the collector `https://reports.example.org`. Replace all three. The site origin must match exactly, including any nonstandard port.

On Kubernetes, set `PROJECT_ID` and `SITE_ORIGIN` during [installation](install/kubernetes.md). On Hetzner, register the site once in DuckDB. Run the following as root on the server.

> **Collection pauses briefly.** DuckDB permits one writer. The shell restarts the service even if registration fails.

```sh
(
  set -e
  trap 'systemctl start halt9000.socket halt9000.service' EXIT
  systemctl stop halt9000.socket halt9000.service
  duckdb -bail /var/lib/halt9000/collector.duckdb \
    "INSERT INTO projects VALUES ('shop', 'https://shop.example.org'); CHECKPOINT;"
)
```

## Send one report

```sh
curl -i 'https://reports.example.org/shop/reports' \
  -H 'Content-Type: application/reports+json' \
  --data '[{"type":"csp-violation","url":"https://shop.example.org/test","body":{"effectiveDirective":"img-src","disposition":"report","blockedURL":"https://example.org/image.png"}}]'
```

`204` means Nö! saved the report. `404` means the project is unknown. For `422`, check the origin and report format.

## Test in Chrome

In [Requestly](https://requestly.com/blog/how-to-modify-http-headers-in-chrome-firefox-edge-safari-browsers/), create a **Modify Headers** rule for **Response** headers. Match `https://shop.example.org/*` only. Add these two headers to the page response. Keep existing policies and endpoint names intact.

```http
Reporting-Endpoints: halt9000="https://reports.example.org/shop/reports"
Content-Security-Policy-Report-Only: default-src 'none'; report-to halt9000
```

`halt9000` names the destination. `report-to halt9000` tells Chrome to use the URL with that name. Report-only mode lets scripts run while reporting violations.

Open **DevTools → Application → Reporting API**. Reload a page with JavaScript and wait for delivery. [Chrome batches reports](https://developer.chrome.com/docs/capabilities/web-apis/reporting-api). A plain health check has no scripts to trigger this rule. Disable the rule when you finish.

## Test several HTTPS sites with one key

Use a separate project. Its key can submit reports from any HTTPS origin. It cannot read data. The normal project URL rejects this project.

Generate a key on your computer. Save the key in a password manager. The last command prints only its SHA-256 hash.

```sh
umask 077
openssl rand -hex 32 > "$HOME/halt9000-test.key"
tr -d '\n' < "$HOME/halt9000-test.key" | openssl dgst -sha256
```

Stop the collector as shown above. Run this SQL in DuckDB, replacing `HASH` with the 64 hex digits. Restart the collector.

```sql
BEGIN;
INSERT INTO projects VALUES ('trial', '*');
INSERT INTO report_tests VALUES ('trial', 'HASH', current_timestamp + INTERVAL 72 HOUR);
COMMIT;
CHECKPOINT;
```

Create two **Modify Headers** rules in Requestly. Keep them private.

1. **Request** — Match **Equals** `https://reports.example.org/test/trial/reports` and method `POST`. Set `Authorization` to `Bearer KEY`. Replace `KEY` with the key. Never use a wildcard for this rule.
2. **Response** — Match the pages you want to test. Filter by **Main Document**. Add this header. Leave any enforcing policy in place.

```http
Content-Security-Policy-Report-Only: default-src 'none'; report-uri https://reports.example.org/test/trial/reports
```

`default-src 'none'` covers scripts, workers, styles, fonts, images, connections and other resources. To focus on scripts, use `script-src 'none'` instead. Workers can fall back to that directive. It can generate many reports. A report describes an attempt. It does not confirm a successful download.

Chrome can attach the key to `report-uri` requests. Its background `report-to` uploads skip the header rule. In **DevTools → Network**, look for a `POST` with status `204`. A missing, invalid or expired key returns `401`.

> **Privacy** — Chrome can send full URLs before Nö! strips paths and queries. Use `https://*` only for a deliberate all-site test. Turn off both rules and restore site access when you finish. Expiry stops storage. It does not turn off Chrome or delete saved reports.

## See which files responded

The chart counts browser reports. A site and a source can have the same name when the site requests its own files. Select a site, type or source to narrow the chart. The collector stores origins, so it cannot recover earlier file paths.

To check individual files in Chrome, open **DevTools → Network** and reload the page. [Export a sanitized network archive](https://developer.chrome.com/docs/devtools/network/reference/#save-as-har). In Nö!, select a site, choose **Inspect a local .har file** below the flow chart and select the `.har` file.

The chart now shows responses in that capture. Select a site, resource type or domain. The right column now shows individual file paths. Select a file to see its full origin, path and response code. A `200` means a successful response. A `304` means the browser can reuse a cached response. Neither confirms that a script ran. Entries without an identifiable page appear under **Unknown page**.

The archive stays in the tab. Nö! hides query strings and fragments. Paths can still contain private information. Choose **Close local capture** to return to live reports.

## Run the browser tests

Both runtimes test [direct and proxied delivery](integration.md) with NGINX, Apache, Traefik, Caddy and FrankenPHP. Each runs Firefox and Chrome, checks the saved rows and uses temporary storage. From the repository root, choose one command.

```sh
# Kubernetes with local Docker
nix develop -c just test runtime kubernetes
```

```sh
# Hetzner service in a NixOS VM on x86-64 Linux
nix develop -c just test runtime hetzner
```
