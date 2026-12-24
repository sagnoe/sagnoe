# Browser reporting ideas

Collect browser diagnostics without asking site owners to install a JavaScript SDK.

## One collector

Send modern Reporting API batches to `POST /{project_id}/reports`. Give CSP a named endpoint. To collect default reports too, add a `default` entry with the same URL.

```http
Reporting-Endpoints: halt9000="https://reports.example.org/shop/reports"
Content-Security-Policy-Report-Only: script-src 'self'; report-to halt9000
```

The collector checks each envelope separately, stores approved fields for known types and keeps only metadata for unknown types. Each report type can be queried independently using SQL. A site may need additional response headers to enable specific report types.

## Reports worth exploring

| Type | Question it could answer |
| --- | --- |
| `deprecation` | Which script uses an API that browsers may remove? |
| `intervention` | Where did the browser step in to limit disruptive behavior? |
| `permissions-policy-violation` | Which page or frame tried to use a restricted feature such as the camera? |
| `coep` | Which resource failed the cross-origin embedder policy? |
| `coop` | Which window interaction conflicted with the cross-origin opener policy? |
| `crash` | Are visitors experiencing browser crashes on a particular page? |
| `network-error` | Are DNS, TLS or connection failures keeping visitors from reaching the server? |

Browser support varies. Test delivery in real browsers before promising coverage.

## Reporting use cases

Start with the selected project. Let me narrow it to one site.

- **Which page needs attention?** Show the URLs with the most CSP violations first.
- **What caused the violations?** Open a page to see the source and resource type. Distinguish a burst on one load from a recurring problem.
- **Which pages depend on external services?** Compare dependency reports per load and highlight the external share. Keep typical and peak counts in the page detail.
- **Where else does this source appear?** Open a source to see every page that reported it within the selection.

Show only what the capture measured. A dependency-only capture starts with sources. Use sites when paths are missing. Show per-load figures only when the sample includes loads with no reports.

## Where does each page send data?

For each app page, show which external resources it loads and which services receive requests. A script can load from one domain and send data to another.

- Use [CSP reports](https://developer.mozilla.org/en-US/docs/Web/API/CSPViolationReport) to find possible destinations. Confirm actual requests with a [browser network trace](https://developer.chrome.com/docs/devtools/network/reference).
- Use the remote IP to estimate the country of the server the browser reached. Label estimates and show `Unknown` when the location is unclear.
- A [CDN can forward requests elsewhere](https://developers.cloudflare.com/fundamentals/concepts/how-cloudflare-works/). List processing and storage countries separately, with evidence from the provider for that service and configuration.

## External processors

Keep one list of processors per project. Edit a processor’s name, purpose and domains once for all sites in the project.

- Automatically flag new external domains and suggest a matching processor. Show the first report and affected pages.
- Let the owner link a domain to an existing processor, add a new processor or dismiss the suggestion.
- Ask for confirmation before adding a processor. Several domains can belong to the same provider.

## Egress control beyond the browser

Explore outbound network policies for Kubernetes workloads, computers and other devices.

- Show which workload or application contacted each destination. Flag new destinations.
- Preview which connections a proposed policy would block.
- Let the owner enforce the policy and review blocked connections.

## Network Error Logging (NEL)

A failed connection may leave no trace in the server logs. A browser that previously received a NEL policy can report some of these failures. NEL needs its own configuration using `NEL` and the older `Report-To` header. The modern example above does not enable it. Evaluate separately before adding legacy support.

[Reporting API](https://www.w3.org/TR/reporting/) · [Network Error Logging](https://developer.mozilla.org/en-US/docs/Web/HTTP/Guides/Network_Error_Logging)
