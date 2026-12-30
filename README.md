<h1 align="center">Nö!</h1>

<p align="center"><strong>Free. Forever. Made in Germany</strong> 🇩🇪</p>

<p align="center">
  <img src="docs/owl.svg" width="200" alt="Nö! robot owl catching a worm as other requests pass by">
</p>

*"Halt, Stop!" I can't load that.*

Your website loads things you don't know about.
We show you what.
You decide what stays.

## What is it for?

- Discover hidden third-party scripts and trackers.
- Prevent unwanted external connections.
- Protect your visitors' privacy.
- Reduce GDPR risks and unpleasant letters from *Abmahnanwälte*.
- Make Content Security Policies ridiculously simple.

## Get started

Nö! collects browser reports over HTTPS and stores them in DuckDB. Your browser enforces the Content Security Policy you set on your site.

- [Install Nö! on your own server](docs/README.md)
- [Connect your site directly or through a proxy](docs/integration.md)
- [Manage infrastructure and repository settings](infra/README.md)

## Reporting

Open `/dashboard` to explore the last 24 hours. Select a site, resource type or source to filter the reports. Each count represents a browser report. The browser may have blocked the request.

[Enable the dashboard](docs/README.md#reporting) with a private login. Existing installations keep the `halt9000` service, endpoints and data paths.

## Develop locally

Run the checks from the repository root with [Nix](https://nixos.org/download/).

```sh
nix develop
just test
just test https
just test e2e both dashboard
```

The collector serves the home page at `/`, the simulated dashboard at `/demo`, the guide at `/docs/` and private reports at `/dashboard`. Rust renders the pages and filters reports. htmx updates the view and TypeScript draws the charts. After changing the TypeScript or Tailwind classes, run `cd dashboard && npm ci && npm run build` and commit the regenerated `dist` files.
