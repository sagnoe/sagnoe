#!/usr/bin/env bash
# Called from the Rust browser harness, inside the disposable kind cluster only.
set -euo pipefail
db=$1 site=$2 port=$3
name=${HALT9000_TEST_CLUSTER:?}
[[ $name =~ ^halt9000-[0-9a-f]{10}$ && -f ${KUBECONFIG:?} ]]
cluster() { kubectl --context "kind-$name" -n halt9000 "$@"; }
node="$name-control-plane"
[[ $(cluster get nodes -o jsonpath='{.items[0].metadata.name}') == "$node" ]]
work=$(dirname "$db")
dir=../runtime/kubernetes
cp "$dir/collector.yaml" "$work/"
sed -e "s/newTag: local/newTag: $name/" -e 's/PROJECT_ID=demo/PROJECT_ID=shop/' \
  -e "s|SITE_ORIGIN=https://example.org|SITE_ORIGIN=$site|" "$dir/kustomization.yaml" >"$work/kustomization.yaml"
cp fixtures/dashboard.json "$work/dashboard.json"
cat >>"$work/kustomization.yaml" <<'YAML'
secretGenerator:
  - name: dashboard-test
    files:
      - DASHBOARD_USERS=dashboard.json
patches:
  - patch: |-
      apiVersion: apps/v1
      kind: Deployment
      metadata:
        name: halt9000
      spec:
        template:
          spec:
            terminationGracePeriodSeconds: 2
            containers:
              - name: collector
                env:
                  - name: DASHBOARD_USERS
                    valueFrom:
                      secretKeyRef:
                        name: dashboard-test
                        key: DASHBOARD_USERS
                  - name: LOG_COUNTS
                    value: "1"
YAML
cluster apply -k "$work" >&2
cluster rollout status deployment/halt9000 --timeout=100s >&2
volume=$(cluster get pvc reports -o jsonpath='{.spec.volumeName}')
data=$(cluster get pv "$volume" -o jsonpath='{.spec.hostPath.path}{.spec.local.path}')
[[ $data == /* && $data == *"$volume"* ]]
kubectl --context "kind-$name" -n halt9000 port-forward --address 127.0.0.1 service/halt9000 "$port:443" >&2 &
forward=$!
trap 'kill "$forward" "${logs:-}" 2>/dev/null || true' EXIT
curl -fsS --cacert fixtures/ca.pem --retry-connrefused --retry 5 --max-time 5 \
  "https://127.0.0.1:$port/readyz" | grep -Fx ok >&2
echo ready
kubectl --context "kind-$name" -n halt9000 logs -f deployment/halt9000 -c collector &
logs=$!
read -r _ || true
kill "$forward" "$logs" 2>/dev/null || true
wait "$forward" "$logs" 2>/dev/null || true
trap - EXIT

# Stop the writer before copying the file and any uncheckpointed WAL from kind.
cluster delete deployment halt9000 --cascade=foreground --timeout=45s >&2
docker cp "$node:$data/collector.duckdb" "$db"
if docker exec "$node" test -f "$data/collector.duckdb.wal"; then
  docker cp "$node:$data/collector.duckdb.wal" "$db.wal"
fi
cluster delete pvc reports --timeout=30s >&2
