# Nö! infrastructure

For a new server, follow the [installation guide](../docs/README.md). The settings below cover the existing deployment and GitHub repository.

## GitHub repository

Edit the three flags in [github/main.tf](github/main.tf). Run `bash infra/github/settings.sh plan` from the repository root to preview changes. Use `bash infra/github/settings.sh apply` to apply them immediately with your GitHub CLI account.

The [workflow](../.github/workflows/repository.yml) applies changes to these files on pushes to `main`, including local merges. You can also run it manually on `main`.

1. In **Settings → Environments**, create `github`.
2. Choose **Selected branches and tags**. Allow only the branch `main`. Add no tags.
3. Set `REPO_ADMIN_TOKEN` only in this environment. Use a fine-grained token for this repository with **Administration** set to **Read and write**.

Each run reads the current settings from GitHub. It needs no Hetzner credentials or shared state. A commit with `[skip ci]` skips the automatic run.

## Hetzner Cloud

Use `nix develop` in the repository root. Set `HCLOUD_TOKEN` through your password manager. Load the key matching `infra/operator.pub` in your SSH agent and sign in to `gh` with repository admin access. Keep credentials, plans and local state out of Git.

## Host settings

Set the public DNS name in your shell before installation. Use a name you control.

```sh
export HALT9000_DOMAIN=collector.example.org
```

The installer uses the current GitHub repository. Set `GH_REPO` to `owner/repo` or `host/owner/repo` to select a different one. By default, the installer gets the ED25519 host key from that GitHub host's HTTPS metadata API. To pin a verified key yourself, set `HALT9000_GIT_HOST_KEY` to the full `ssh-ed25519 …` public key.

The installer saves two root-only files in `/var/lib/halt9000-keys/` on the server.

- `host.env` holds the SSH public key in `HALT9000_OPERATOR_KEY`, `HALT9000_DOMAIN` and the repository's SSH URL in `HALT9000_GIT_URL`.
- `known_hosts` pins the Git host's public key for Comin.

Comin loads the environment when it starts. [default.nix](../default.nix) evaluates the locked flake with these settings. After editing `host.env`, restart Comin to load the values for the next deployment. A different repository needs its own read-only deploy key authorization. Keep tokens and private keys out of `host.env`.

## Check production

Use a private working directory for imports and server IDs.

```sh
tofu -chdir=infra init -lockfile=readonly
tofu -chdir=infra validate
tofu -chdir=infra plan
```

Review the plan before applying. An empty state can propose new resources. For updates, push to `main` and check `comin status` on the host.

## Health checks

Both public endpoints return `200 OK` with the text `ok` when healthy. No project ID or credentials are needed.

```sh
curl -fsS --max-time 3 "https://$HALT9000_DOMAIN/livez"
curl -fsS --max-time 3 "https://$HALT9000_DOMAIN/readyz"
```

- `/livez` checks that the HTTP server responds.
- `/readyz` checks for a free write slot and verifies the DuckDB schema without writing a report. A failed check or a one-second timeout returns `503`.

## Register the test site

Run this once as root on the installed host after Comin deploys. Starting the service applies the schema. The CLI and collector both use DuckDB 2.x.

⚠️ This briefly stops HTTPS so the CLI can write to the database.

```sh
(
  set -eu
  . /var/lib/halt9000-keys/host.env
  systemctl start halt9000.service
  db=/var/lib/halt9000/collector.duckdb
  test -s "$db"
  trap 'systemctl start halt9000.socket' EXIT
  systemctl stop halt9000.socket halt9000.service
  duckdb -batch -bail "$db" <<SQL
INSERT INTO projects (id, site_origin)
VALUES ('install-check', 'https://$HALT9000_DOMAIN')
ON CONFLICT DO NOTHING;
CHECKPOINT;
SELECT site_origin FROM projects WHERE id = 'install-check';
SQL
)
```

Check that the origin matches the configured HTTPS host. The report endpoint is `/install-check/reports`.

## External DNS

Point both records at the IPv4 address from OpenTofu.

```sh
dig +noall +answer "$HALT9000_DOMAIN" A
dig +noall +answer "*.$HALT9000_DOMAIN" A
```
