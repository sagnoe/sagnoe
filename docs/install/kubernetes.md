# Install on Kubernetes

Run one Nö! pod behind a cluster service. A persistent volume holds DuckDB. To try it on your computer, use **Overview → Try it locally**.

## Before you start

- A copy of the repository, Docker and `kubectl` with access to your cluster.
- A registry your nodes can pull from and a default storage class.
- A TLS certificate and private key for your collector hostname.
- The HTTPS origin of the site that sends reports.

## 1. Build the image

Run this from the repository root. Replace the registry, version and platform. Use `linux/arm64` for ARM nodes.

```sh
export IMAGE=registry.example.org/team/halt9000
export TAG=1
docker buildx build --platform linux/amd64 --push \
  -f runtime/kubernetes/Dockerfile -t "$IMAGE:$TAG" .
```

## 2. Configure the collector

In `runtime/kubernetes/kustomization.yaml`, set `newName` to the image name and `newTag` to its tag. Set `PROJECT_ID` to a short name and `SITE_ORIGIN` to your site's origin, such as `https://shop.example.org`. Omit paths and trailing slashes.

Check the context. The next steps create a namespace called `halt9000`.

```sh
kubectl config get-contexts
export CONTEXT=your-cluster
kubectl --context "$CONTEXT" apply -f runtime/kubernetes/namespace.yaml
```

## 3. Install the certificate

Use files outside the repository. Replace both paths.

```sh
kubectl --context "$CONTEXT" -n halt9000 create secret tls halt9000-tls \
  --cert=/path/to/fullchain.pem --key=/path/to/privkey.pem \
  --dry-run=client -o yaml | kubectl --context "$CONTEXT" -n halt9000 apply --server-side -f -
```

## 4. Start the collector

```sh
kubectl --context "$CONTEXT" apply -k runtime/kubernetes
kubectl --context "$CONTEXT" -n halt9000 rollout status deployment/halt9000
```

DuckPack applies the schema before the collector starts. Keep one replica. Updates stop the old pod first, so collection pauses briefly.

## 5. Check the installation

Forward the service to your computer. Leave this command running.

```sh
kubectl --context "$CONTEXT" -n halt9000 port-forward service/halt9000 8443:443
```

In another terminal, use the hostname on your certificate. Both calls should print `ok`.

```sh
host=reports.example.org
curl -fsS --resolve "$host:8443:127.0.0.1" "https://$host:8443/livez"
curl -fsS --resolve "$host:8443:127.0.0.1" "https://$host:8443/readyz"
```

## Configuration

| Setting | Purpose |
| --- | --- |
| `halt9000:443` | Cluster service in the `halt9000` namespace. For public access, route TCP port 443 to it with TLS passthrough and point your DNS at that address. |
| `PROJECT_ID` | The report path is `/<project-id>/reports`. |
| `SITE_ORIGIN` | The sending site's HTTPS origin. Use a new project ID for a different site. |
| `reports` | Persistent volume claim. Size it before installation. Deleting the namespace can also delete the data. |
| `halt9000-tls` | After renewing the certificate, update the Secret and restart the deployment. |
