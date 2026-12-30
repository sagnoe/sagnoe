# Install Nö!

Collect browser security reports on your own infrastructure. Nö! serves HTTPS and stores reports in DuckDB.

## Choose where to run it

- [Hetzner](install/hetzner.md) Start with an empty cloud project. Create a server and install NixOS with automatic HTTPS.
- [Kubernetes](install/kubernetes.md) Use an existing cluster. Run one collector with your TLS certificate and a persistent volume.

## Try it locally

With Docker running and [Nix](https://nixos.org/download/) installed, run this from the repository root.

```sh
nix develop .#kubernetes -c just test kubernetes
```

The test creates a temporary [kind](https://kind.sigs.k8s.io/) cluster. It checks both probes, sends one report and replaces the pod. It verifies the saved report and removes the cluster.

## Health checks

After installation, [connect your site](integration.md) and [send a test report](testing.md) to verify storage.

Both endpoints return `200` and `ok` when healthy.

| Request | What it checks |
| --- | --- |
| `GET /livez` | The HTTP server responds. |
| `GET /readyz` | The collector can access the required tables and accept reports. |

## Rate limits

`MAX_RPS` limits report requests per second per IP. The default is `1000000`. Each batch counts once. Both report routes share the limit. Health checks and `OPTIONS` are exempt.

Set a positive integer in the collector's environment and restart it. For example, `MAX_RPS=500` allows a burst of 500 requests and refills continuously. Excess requests return `429`.

- On NixOS, set `systemd.services.halt9000.environment.MAX_RPS = "500";`.
- On Kubernetes, add `MAX_RPS` to the `collector` container's `env` list.

Nö! uses the TCP peer address and ignores forwarded headers. Preserve source IPs at the load balancer or clients will share its quota.

## Reporting

Open `/demo` for simulated reports from three sites. The home page and `/docs/` are public.

Open `/dashboard` for your projects. Select a chart item or enter search terms and press Enter. All charts and report groups use the same filters. Select a domain under “Requested from” to see paths when available.

Press Tab and choose **Skip to results** to reach the charts. Use the filters above the charts and the links in the report log to narrow the results. Auto refresh pauses while a control in the results has focus.

Bookmark the URL to keep your filters, sort order, page and refresh interval. Relative time ranges move with time. Links never grant project access. Search terms and paths can appear in browser history and server logs. Keep secrets out of searches.

The dashboard covers the last 24 hours. It groups reports in five-minute intervals. “Blocked” means the browser reported enforcement. “Reported” means a monitoring policy flagged the request. Neither confirms a successful download.

The dashboard is off by default. Use HTTPS. Keep login details out of Git.

### Separate logins

Set `DASHBOARD_USERS` to a JSON array. Replace both password placeholders with different random passwords of at least 24 characters.

```json
[
  {"username":"alex","password":"<first password>","projects":{"Store":["shop","checkout"]}},
  {"username":"bea","password":"<second password>","projects":{"News":["news"]}}
]
```

Alex sees only the store. Bea sees only the news site. Each ID must belong to just one account. Use separate collector projects for separate owners. All sites in a single collector project share the same access.

The server builds a private snapshot for each login every five seconds. The API returns only that snapshot. While `DASHBOARD_USERS` is set, the old admin login is disabled. Invalid JSON, duplicate users, duplicate passwords or repeated project IDs disable the dashboard. Use an empty array to disable all accounts.

On Hetzner, put the JSON on one line in `/var/lib/halt9000-keys/dashboard.env`. Use a root-owned file with mode `0600`. Quote the JSON with single quotes. Restart `halt9000.service`. On Kubernetes, inject the variable from a Secret and restart the collector pods. Remove old shared credentials when switching to separate logins.

### Single login

If `DASHBOARD_USERS` is unset, use `DASHBOARD_PASSWORD` for the `admin` password and `DASHBOARD_PROJECTS` for the project map, such as `{"Store":["shop","checkout"]}`. Use a random password of at least 24 characters.

### Explore reports

The theme follows your device until you select the sun or moon in the header. A cookie saves that choice for one year.

Open **Filters** to choose a site, file type, initiator or destination. Use **×** to remove one filter. **Clear all filters** resets the search and time range while keeping your project, sort order and refresh setting. An orange shield marks a destination with at least one blocked report.

The refresh menu in the header updates every chart together. Choose **Off**, **5 sec**, **1 min**, **5 min** or **15 min**. The URL keeps the setting. Use the circular arrow to refresh now.

The timeline groups the last 24 hours of reports by type and selects the latest hour with activity. The global range updates all four charts. The latest active hour uses five-minute bars. **Last 24 hours** uses hourly bars. Select a bar in the day view to inspect that hour. The flow chart lists every source. Select a site, type or source to see its connections. The two donuts show the shares by origin and resource type. Remove individual filters or use Back. Select a report group to open its summary and bookmark it. Page paths are off by default.

### Attempted resources

By default, the collector stores only origins. To keep the attempted resource path for selected projects, set `CSP_PATH_PROJECTS=shop,checkout` in the same environment and restart the collector. Only enable this for sites where you can store paths. They may contain private identifiers.

Select a domain under **Requested from**. Select a path to filter all charts by that file. Credentials, queries and fragments are removed. A domain alone means no path was saved. Earlier reports cannot be backfilled. A policy report does not confirm a successful download.


### Investigate a report

- Select a site in the flow to see reported pages. Select a page to filter the dashboard. Expanded report groups also link to the page. Set `CSP_PAGE_PROJECTS=shop,checkout` to store document paths for new reports on those registered sites. Restart the collector. Keep this off if paths contain private data. Wildcard tests always omit document paths.
- **Resource details** opens when you select a destination. It shows the page, initiator, rule and first and last report in the selected interval. Missing paths cannot be recovered.

When a browser includes its policy, the collector groups similar policies by a short identifier. It ignores reporting endpoints and normalizes nonces. It saves the applicable directive name and simple values such as `'self'` or `'none'`. It discards the raw policy. Reports are unverified. These identifiers cannot prove what was deployed.

### Group providers

Set `DASHBOARD_PROVIDERS` to a JSON object and restart the collector. Use the same collector IDs as in `DASHBOARD_USERS`. Assign the same name to each origin that belongs to a provider.

```json
{
  "shop": {
    "https://images.example.org": "Media hosting",
    "https://cdn.example.org": "Media hosting"
  }
}
```

Select a grouped provider in the flow to see its domains. Open **Providers** in the header to filter by provider or inspect unassigned external origins. Matches use the exact origin, including scheme and port. The dashboard reads assignments from configuration. Keep a single mapping for each origin within a project.

**Providers** lists every configured provider for the project, plus external origins reported in the past 24 hours that have no provider yet. **Last seen** shows the latest report in that period. Add a description to each provider, up to 500 characters. Nö! saves it in the collector database. A reported attempt cannot establish data transfer or certification.
