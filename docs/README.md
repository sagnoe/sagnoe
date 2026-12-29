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

The refresh menu updates every chart together. Choose **Off**, **5 sec**, **1 min**, **5 min** or **15 min**. Your browser remembers the setting. Use the arrow to refresh now.

The timeline groups the last 24 hours of reports by type and selects the latest hour with activity. The global range updates all four charts. The latest active hour uses five-minute bars. **Last 24 hours** uses hourly bars. Select a bar in the day view to inspect that hour. The flow chart lists every source. Select a site, type or source to see its connections. The two donuts show the shares by origin and resource type. Use the breadcrumbs to step back. The collector discards page paths.

### Attempted resources

By default, the collector stores only origins. To keep the attempted resource path for selected projects, set `CSP_PATH_PROJECTS=shop,checkout` in the same environment and restart the collector. Only enable this for sites where you can store paths. They may contain private identifiers.

Select a site, type or source. The right column shows the attempted path when the browser supplied one. Select a path to see its origin. Credentials, queries and fragments are removed. A domain alone means no path was saved. Earlier reports cannot be backfilled. A policy report does not confirm a successful download.
