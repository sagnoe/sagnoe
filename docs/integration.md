# Connect your site

Start with direct delivery. Use your app proxy if you want to keep Nö! on a private network or control uploads at the edge.

## Choose a route

In both setups, the web server adds two response headers to your pages. The browser sends the reports. Your app needs no reporting code.

| Route | Pros and cons |
| --- | --- |
| Direct | **Pros** · One fewer hop. No app cookies. Nö! can limit each client IP if the network preserves it.<br>**Cons** · The collector needs public HTTPS and must handle cross-origin requests. |
| App proxy | **Pros** · The collector can stay private. The proxy can limit each client IP.<br>**Cons** · The proxy handles extra traffic and may receive cookies. Clients share the proxy's IP quota at Nö!. |

**Direct** sends reports to a separate origin. Allow both `OPTIONS` and `POST` through the collector's firewall or gateway. Nö! handles the CORS preflight.

```http
Reporting-Endpoints: halt9000="https://reports.example.org/shop/reports"
Content-Security-Policy-Report-Only: script-src 'self'; report-to halt9000
```

The first header gives the URL the name `halt9000`. The second uses [`report-to halt9000`](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Content-Security-Policy/report-to) to send violations to that URL. You can choose any valid endpoint name. Use the same name in both headers.

**App proxy** sends reports to `/_reports` on the site. Forward the POST to `https://reports.example.org/shop/reports` over verified TLS. Keep the body and content type intact. Avoid redirects and login challenges on this route.

```http
Reporting-Endpoints: halt9000="https://shop.example.org/_reports"
Content-Security-Policy-Report-Only: script-src 'self'; report-to halt9000
```

> **Cookies** belong to the HTTP request. The [Reporting API](https://www.w3.org/TR/reporting-1/#try-delivery) can send them to a same-origin endpoint. Each proxy example removes `Cookie`, `Authorization` and `Proxy-Authorization` before forwarding. Keep those headers and report bodies out of logs. Reports can include full page URLs.

## Set up the site

- [Register the site](testing.md) with its exact HTTPS origin, including any nonstandard port. Use the same origin for both routes.
- Replace `shop.example.org`, `reports.example.org` and the `shop` project in `/shop/reports`.
- Both routes expose a public upload URL. Anyone can submit a forged report. Keep secrets out of the headers and limit uploads by IP.
- Choose one configuration below. Merge existing reporting headers and keep your enforced CSP. Use your system's CA bundle for the proxy.
- The [report-only policy](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Content-Security-Policy-Report-Only) reports inline and third-party scripts while allowing them to run. Adapt it to your app.

## NGINX

Include the file in the HTTPS `server` block. If a location sets its own [`add_header`](https://nginx.org/en/docs/http/ngx_http_headers_module.html#add_header), check that the page still receives both headers.

[Direct · nginx.conf](examples/direct/nginx.conf)

[App proxy · nginx.conf](examples/proxy/nginx.conf)

## Apache

Include the file in the HTTPS `VirtualHost`. Enable `mod_headers`. The proxy also needs `mod_ssl`, `mod_proxy`, `mod_proxy_http` and `mod_allowmethods`. Put the [specific route](https://httpd.apache.org/docs/2.4/mod/mod_proxy.html#proxypassmatch) before any catch-all rule. Use a build with TLS 1.3 support.

[Direct · apache.conf](examples/direct/apache.conf)

[App proxy · apache.conf](examples/proxy/apache.conf)

## Traefik

Use the [file provider](https://doc.traefik.io/traefik/reference/install-configuration/providers/others/file/) with an existing `websecure` entry point and TLS certificate. Replace `http://shop:8080` with your app service. Keep the report route separate from the app's authentication middleware.

[Direct · traefik.yml](examples/direct/traefik.yml)

[App proxy · traefik.yml](examples/proxy/traefik.yml)

## Caddy

[Import](https://caddyserver.com/docs/caddyfile/directives/import) the file inside your HTTPS site block. Put the app in a fallback `handle` block when proxying. Set `HALT_COLLECTOR` and `HALT_SITE` to hostnames with optional ports. `HALT_CA` overrides the CA bundle path.

[Direct · Caddyfile](examples/direct/Caddyfile)

[App proxy · Caddyfile](examples/proxy/Caddyfile)

## FrankenPHP

Save the matching Caddy file above as `Caddyfile` next to `frankenphp.Caddyfile` in a separate directory. Import `frankenphp.Caddyfile` inside the HTTPS site block. Set `PUBLIC_ROOT` to the PHP app's public directory. The [PHP handler](https://frankenphp.dev/docs/config/) serves the app.

[Direct · frankenphp.Caddyfile](examples/direct/frankenphp.Caddyfile)

[App proxy · frankenphp.Caddyfile](examples/proxy/frankenphp.Caddyfile)

## Test the examples

Serve the sample page on a test site with the chosen headers. Its inline script should run. In Chrome, open **DevTools → Application → Reporting API** and check the destination. Delivery can take a few seconds. A `204` confirms storage.

[Sample page · index.html](examples/site/index.html)

Run all ten configurations from the repository root with [Nix](https://nixos.org/download/). The tests start real web servers and use temporary browser profiles and databases. On macOS, install Chrome and Firefox locally. Set `FIREFOX_BIN` if needed.

```sh
nix develop -c just test e2e both samples
```

Replace `samples` with `nginx`, `apache`, `traefik`, `caddy` or `frankenphp` to run one server. The browser tests check the response headers, script execution and saved report. A separate POST checks that the proxy strips credentials. The [runtime tests](testing.md) repeat the scenarios on Kubernetes and the Hetzner service in a NixOS VM.
