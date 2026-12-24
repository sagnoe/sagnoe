# Install on Hetzner

Host your own browser report collector on Hetzner Cloud. This guide takes you from an empty project to a working HTTPS endpoint on your domain.

## Before you start

- A copy of Nö! on GitHub with admin access.
- An empty [Hetzner Cloud project](https://console.hetzner.cloud/) and a domain you control.
- [Nix](https://nixos.org/download/) with flakes enabled and [GitHub CLI](https://cli.github.com/) signed in.
- An SSH key loaded in your agent and its public key file.

## 1. Prepare your copy

Replace the repository and domain with your own values.

```sh
export GH_REPO=your-account/halt9000
export HALT9000_DOMAIN=reports.example.org
gh repo clone "$GH_REPO" halt9000
cd halt9000
git switch main
nix develop
```

Copy only your **public key** to `infra/operator.pub`. The installer saves it on the server. Git ignores it.

```sh
cp ~/.ssh/id_ed25519.pub infra/operator.pub
```

## 2. Create the server

Hetzner charges for the server and its public IPv4 address. Set `HCLOUD_TOKEN` to a read/write token for the empty project. Keep the token and OpenTofu state outside Git.

Copy only the files below to a new directory.

```sh
dir="$HOME/halt9000-infra"
mkdir -m 700 "$dir"
cp infra/main.tf infra/operator.pub infra/.terraform.lock.hcl "$dir/"
tofu -chdir="$dir" init -lockfile=readonly
tofu -chdir="$dir" plan -out=new.tfplan
```

Continue only if the plan adds one SSH key and one server and changes nothing else.

```sh
tofu -chdir="$dir" apply new.tfplan
ip=$(tofu -chdir="$dir" output -raw ipv4)
echo "$ip"
```

## 3. Set up DNS

Create two `A` records at your DNS provider. Point both names at the printed IPv4 address. Allow inbound TCP ports `22`, `80` and `443`.

| Name | Example |
| --- | --- |
| Collector | `reports.example.org` |
| Wildcard | `*.reports.example.org` |

Wait until both lookups return the server address.

```sh
dig +short "$HALT9000_DOMAIN" A
dig +short "*.$HALT9000_DOMAIN" A
```

## 4. Install NixOS

In the Hetzner web console, run `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`. Compare the fingerprint with the SSH prompt on your computer before accepting it.

```sh
ssh -o HostKeyAlgorithms=ssh-ed25519 -i infra/operator.pub "root@$ip" \
  'hostname; lsblk -o NAME,SIZE,SERIAL,MOUNTPOINTS'
```

> **The installer erases `/dev/sda`.** Check the IP and disk serial. Proceed only on the new server and only if you accept the [Let’s Encrypt Subscriber Agreement](https://letsencrypt.org/repository/).

```sh
bash runtime/hetzner/install.sh "$dir"
```

The installer creates a read-only GitHub deploy key and reboots the server. Comin deploys `main`. NixOS requests an HTTPS certificate.

## 5. Check the installation

Wait for the first deployment and certificate. Both health checks should print `ok`.

```sh
ssh -i infra/operator.pub "root@$ip" 'comin status'
curl -fsS "https://$HALT9000_DOMAIN/livez"
curl -fsS "https://$HALT9000_DOMAIN/readyz"
```

For updates, push to `main` and check `comin status` again. You only need to run the installer once.

## Configuration

| Variable | Purpose |
| --- | --- |
| `HALT9000_DOMAIN` | The public hostname without `https://` or a path. |
| `GH_REPO` | The GitHub repository in `owner/repo` format. Defaults to the current repository. |
| `HCLOUD_TOKEN` | Your Hetzner Cloud token. Keep it in your password manager. |
| `HALT9000_GIT_HOST_KEY` | Optional verified ED25519 host key. By default the installer gets it from GitHub over HTTPS. |

## Health checks

Both endpoints are public. A healthy response returns `200 OK` with the text `ok`.

| Endpoint | What it checks |
| --- | --- |
| `GET /livez` | The HTTP server responds. |
| `GET /readyz` | The database schema is valid and a write slot is available. |

If `/readyz` returns `503`, the collector is busy or the database check failed or timed out. Check the service logs on the server.

```sh
journalctl -u halt9000.service -n 50
```
