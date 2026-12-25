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

The dashboard is off by default. Set these variables on the collector. Keep them out of Git.

- `DASHBOARD_PASSWORD` holds a unique random password of at least 24 characters.
- `DASHBOARD_PROJECTS` maps each display name to the project IDs it can show. For example, use `{"Store":["shop","checkout"]}`.

On Hetzner, put both values in `/var/lib/halt9000-keys/dashboard.env`. Use a root-owned file with mode `0600`. Quote the JSON with single quotes. Restart `halt9000.service`. On Kubernetes, inject the values from a Secret.

Open the collector over HTTPS. Sign in as `admin`. This single login can see every selected project. The server updates its shared snapshot every five seconds. The refresh menu updates every chart together. Choose **Off**, **5 sec**, **1 min**, **5 min** or **15 min**. Your browser remembers the setting. Use the arrow to refresh now.

The timeline groups the last 24 hours of reports by type and selects the latest hour with activity. The global range updates all four charts. The latest active hour uses five-minute bars. **Last 24 hours** uses hourly bars. Select a bar in the day view to inspect that hour. The flow chart lists every source. Select a site, type or source to see its connections. The two donuts show the shares by origin and resource type. Use the breadcrumbs to step back. The collector discards page paths.

### Attempted resources

By default, the collector stores only origins. To keep the attempted resource path for selected projects, set `CSP_PATH_PROJECTS=shop,checkout` in the same environment and restart the collector. Only enable this for sites where you can store paths. They may contain private identifiers.

Select a site, type or source. The right column shows the attempted path when the browser supplied one. Select a path to see its origin. Credentials, queries and fragments are removed. A domain alone means no path was saved. Earlier reports cannot be backfilled. A policy report does not confirm a successful download.
