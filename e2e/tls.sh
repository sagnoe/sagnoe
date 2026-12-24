#!/usr/bin/env bash
# The browser tests trust this local CA only inside temporary browser profiles.
set -euo pipefail
umask 077
cd "$(dirname "$0")/fixtures"
if [[ -s ca.pem && -s key.pem && -s spki.txt ]] && openssl x509 -in cert.pem -checkend 3600 -noout >/dev/null 2>&1; then
  exit 0
fi
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes \
  -keyout "$dir/ca.key" -out ca.pem -days 7 -subj '/CN=Local browser test CA' \
  -addext 'basicConstraints=critical,CA:TRUE' -addext 'keyUsage=critical,keyCertSign'
openssl req -new -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes \
  -keyout key.pem -out "$dir/request" -subj '/CN=localhost'
cat >"$dir/extensions" <<'EXT'
basicConstraints=critical,CA:FALSE
subjectAltName=DNS:localhost,IP:127.0.0.1
extendedKeyUsage=serverAuth
EXT
openssl x509 -req -in "$dir/request" -CA ca.pem -CAkey "$dir/ca.key" \
  -set_serial 1 -days 6 -extfile "$dir/extensions" -out cert.pem
openssl pkey -in key.pem -pubout -outform DER | openssl dgst -sha256 -binary | openssl base64 >spki.txt
