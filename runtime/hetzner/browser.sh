#!/usr/bin/env bash
# Boot a clean NixOS guest per case. No cloud account, DNS or public listener.
set -euo pipefail
db=$1 site=$2 port=$3
work=$(dirname "$db")
export SHARED_DIR="$work/exchange" NIX_DISK_IMAGE="$work/test.qcow2"
export QEMU_NET_OPTS="hostfwd=tcp:127.0.0.1:$port-:443"
mkdir "$SHARED_DIR"
cp fixtures/cert.pem fixtures/key.pem "$SHARED_DIR/"
printf 'SITE_ORIGIN=%s\n' "$site" >"$SHARED_DIR/site.env"
printf "DASHBOARD_USERS='%s'\n" "$(tr -d '\n' <fixtures/dashboard.json)" >>"$SHARED_DIR/site.env"
"${HALT9000_TEST_VM:?}" </dev/null >"$work/boot.log" 2>&1 &
vm=$!
cleanup() {
  kill "$vm" "${logs:-}" 2>/dev/null || true
  if [[ ! -s $db ]]; then tail -40 "$work/boot.log" >&2; fi
}
trap cleanup EXIT

url="https://127.0.0.1:$port"
for _ in {1..100}; do
  kill -0 "$vm"
  if curl -fs --max-time 1 --cacert fixtures/ca.pem "$url/readyz" | grep -Fxq ok; then break; fi
  sleep 0.5
done
for path in livez readyz; do
  curl -fsS --max-time 5 --cacert fixtures/ca.pem "$url/$path" | grep -Fx ok >&2
done
echo ready
tail -n +1 -s 0.1 -F "$SHARED_DIR/counts" &
logs=$!
read -r _ || true
touch "$SHARED_DIR/stop"
wait "$vm"
mv "$SHARED_DIR/result.duckdb" "$db"
