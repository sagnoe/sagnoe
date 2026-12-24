#!/usr/bin/env bash
# Prepare public host settings only. This never connects to the target server.
set -euo pipefail
umask 077
out=${1:?Pass an empty directory for the host settings}
domain=${HALT9000_DOMAIN:?Set HALT9000_DOMAIN to the public DNS name}
label='[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?'
if [[ ${#domain} -gt 253 || ! $domain =~ ^$label(\.$label)+$ ]]; then
  echo 'Use a lowercase DNS name without a scheme, port or path.' >&2
  exit 1
fi

# gh uses the current repository unless GH_REPO selects another one.
url=$(gh repo view --json sshUrl,viewerPermission --jq 'select(.viewerPermission == "ADMIN") | .sshUrl')
if [[ ! $url =~ ^git@([A-Za-z0-9.-]+):[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+\.git$ ]]; then
  echo 'Select a GitHub repository with admin access for the deploy key.' >&2
  exit 1
fi
host=${BASH_REMATCH[1]}
key=${HALT9000_GIT_HOST_KEY:-$(gh api --hostname "$host" meta --jq '.ssh_keys[] | select(startswith("ssh-ed25519 "))')}
[[ $key =~ ^ssh-ed25519\ [A-Za-z0-9+/=]+$ ]] || { echo 'Expected one ED25519 public host key.' >&2; exit 1; }
printf '%s\n' "$key" | ssh-keygen -lf - >&2

mkdir -p "$out"
set -o noclobber
printf '%s %s\n' "$host" "$key" > "$out/known_hosts"
printf 'HALT9000_DOMAIN=%s\nHALT9000_GIT_URL=%s\n' "$domain" "$url" > "$out/host.env"
