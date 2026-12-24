#!/usr/bin/env bash
# One-time installation on a fresh CX23. Run from the repository root.
set -euo pipefail

ip=$(tofu -chdir="${1:-infra}" output -raw ipv4)
target="root@$ip"
files=$(mktemp -d)
trap 'rm -rf "$files"' EXIT
keys="$files/var/lib/halt9000-keys"
(umask 022; mkdir -p "$files/var/lib")
bash infra/configure.sh "$keys"
source "$keys/host.env"
HALT9000_OPERATOR_KEY=$(cut -d' ' -f1,2 infra/operator.pub)
printf 'HALT9000_OPERATOR_KEY="%s"\n' "$HALT9000_OPERATOR_KEY" >> "$keys/host.env"
export HALT9000_DOMAIN HALT9000_GIT_URL HALT9000_OPERATOR_KEY
host=${HALT9000_GIT_URL#git@}
repo=${host#*:}
host=${host%%:*}
repo=${repo%.git}
echo "Installing $HALT9000_DOMAIN from $HALT9000_GIT_URL"
ssh_args=(-o StrictHostKeyChecking=yes -o IdentitiesOnly=yes -i "$PWD/infra/operator.pub")

# Keep the destructive step separate from normal OpenTofu plans and Comin updates.
ssh "${ssh_args[@]}" "$target" 'set -eu
  hostname
  lsblk -o NAME,SIZE,SERIAL,MOUNTPOINTS
  if test -e /etc/NIXOS || test -d /var/lib/halt9000; then
    echo "HALT9000 or NixOS is already installed. Use Comin for updates." >&2
    exit 1
  fi
  test -b /dev/sda
  test "$(findmnt -rn -o SOURCE /)" = /dev/sda1'

nix eval --impure --raw .#nixosConfigurations.halt9000-bootstrap.config.system.build.toplevel.drvPath >/dev/null
read -r -p "All data on $ip /dev/sda will be lost. Type '$ip /dev/sda' to install: " confirm
[[ $confirm == "$ip /dev/sda" ]] || exit 1

nixos-anywhere --flake .#halt9000-bootstrap --target-host "$target" \
  --option pure-eval false --extra-files "$files" \
  --ssh-option "IdentityFile=$PWD/infra/operator.pub" --copy-host-keys \
  --build-on remote --phases kexec,disko,install

# Generate the deploy key on the mounted root volume. Only its public half leaves the host.
public_key=$(ssh "${ssh_args[@]}" "$target" 'set -eu
  test "$(findmnt -rn -o SOURCE /mnt)" = /dev/sda3
  dir=/mnt/var/lib/halt9000-keys
  install -d -m 700 "$dir"
  ssh-keygen -q -t ed25519 -N "" -C halt9000-comin -f "$dir/github"
  cat "$dir/github.pub"')
gh api --hostname "$host" --method POST "repos/$repo/keys" -f title="HALT9000 Comin ($ip)" \
  -f key="$public_key" -F read_only=true --jq '{id,title,read_only}'
ssh "${ssh_args[@]}" "$target" 'sync && systemctl reboot --no-block'
