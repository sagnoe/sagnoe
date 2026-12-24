#!/usr/bin/env bash
# Build and test a private, single-node cluster. Never use the caller's kubeconfig.
set -euo pipefail
cd "$(dirname "$0")/../.."
dir=runtime/kubernetes
work=$(mktemp -d)
name="halt9000-$(openssl rand -hex 5)"
image="localhost/halt9000:$name"
export KUBECONFIG="$work/config" KIND_EXPERIMENTAL_PROVIDER=docker

cluster() {
  kubectl --context "kind-$name" --namespace halt9000 "$@"
}
cleanup() {
  if [[ -n ${forward:-} ]]; then kill "$forward" 2>/dev/null || true; fi
  if [[ -f $KUBECONFIG ]]; then kind delete cluster --name "$name"; fi
  docker image rm "$image" >/dev/null 2>&1 || true
  rm -rf "$work"
}
trap cleanup EXIT

case "${DOCKER_HOST:-$(docker context inspect --format '{{.Endpoints.docker.Host}}')}" in
  unix://*) ;;
  *) echo 'Use a local Docker socket.' >&2; exit 1 ;;
esac
docker build -f "$dir/Dockerfile" -t "$image" .
kind create cluster --name "$name" --kubeconfig "$KUBECONFIG" --wait 120s \
  --image kindest/node:v1.36.4@sha256:099e049362a1526b2db71494e1947aae99bd16290d7c895f2b7ea312e3cbfaed
kind load docker-image --name "$name" "$image"
cluster apply -f "$dir/namespace.yaml"
if [[ ${1:-} == browsers ]]; then
  cluster create secret tls halt9000-tls --cert=e2e/fixtures/cert.pem --key=e2e/fixtures/key.pem \
    --dry-run=client -o yaml | cluster apply --server-side -f -
  export HALT9000_TEST_RUNTIME=kubernetes HALT9000_TEST_CLUSTER="$name"
  just test https
  just test e2e
  exit 0
fi
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 1 \
  -subj /CN=localhost -addext subjectAltName=IP:127.0.0.1 \
  -keyout "$work/key.pem" -out "$work/cert.pem"
cluster create secret tls halt9000-tls --cert="$work/cert.pem" --key="$work/key.pem" \
  --dry-run=client -o yaml | cluster apply --server-side -f -
cluster kustomize "$dir" | sed "s|image: localhost/halt9000:local|image: $image|g" | cluster apply -f -

wait_for_collector() {
  if ! cluster rollout status deployment/halt9000 --timeout=120s; then
    cluster get events --sort-by=.lastTimestamp | tail -15
    cluster logs deployment/halt9000 -c schema || true
    cluster logs deployment/halt9000 -c collector || true
    exit 1
  fi
}
wait_for_collector
kubectl --context "kind-$name" -n halt9000 port-forward --address 127.0.0.1 service/halt9000 :443 >"$work/port" 2>&1 &
forward=$!
for _ in {1..100}; do
  port=$(sed -n 's/^Forwarding from 127.0.0.1:\([0-9]*\) .*/\1/p' "$work/port")
  [[ -n $port ]] && break
  sleep 0.1
done
url="https://127.0.0.1:${port:?port-forward failed}"
request() { curl --cacert "$work/cert.pem" --max-time 10 -fsS "$@"; }
for path in livez readyz; do
  request "$url/$path" | grep -Fx ok
  echo "GET /$path passed"
done
status=$(request -o /dev/null -w '%{http_code}' -H 'Content-Type: application/reports+json' \
  --data '[{"type":"deprecation","url":"https://example.org/page","age":42,"body":{}}]' "$url/demo/reports")
[[ $status == 204 ]]
echo 'POST /demo/reports returned 204'
kill "$forward"
wait "$forward" || true
unset forward

# Replace the pod. Verify the row before the new collector locks the database.
cluster patch deployment halt9000 --patch-file /dev/stdin <<'YAML'
spec:
  template:
    spec:
      initContainers:
        - name: schema
          command:
            - /bin/sh
            - -ec
            - |
              sh /app/init.sh
              duckdb -readonly -bail "$DB" <<'SQL'
              SELECT error('Missing or duplicated report') WHERE (
                SELECT count(*) FROM reports WHERE project_id = 'demo'
                AND origin = 'https://example.org' AND type = 'deprecation' AND age = 42
              ) <> 1;
              SQL
YAML
wait_for_collector
echo 'The replacement pod found exactly one saved report.'
