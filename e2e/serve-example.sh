#!/usr/bin/env bash
# Run one real server in the foreground. Rust owns its lifetime and temporary directory.
set -euo pipefail
cd "$(dirname "$0")/.."
server=$1
example="$PWD/docs/examples/$2"
tmp=$3
site="127.0.0.1:$4"
collector="127.0.0.1:$5"
app="127.0.0.1:$6"
public="$PWD/docs/examples/site"
tls="$PWD/e2e/fixtures"
export XDG_DATA_HOME="$tmp/data" XDG_CONFIG_HOME="$tmp/config"

# Substitute only installation settings. Keep the actual routing and headers intact.
render() {
    sed -e "s|https://shop.example.org|https://$site|g" \
        -e 's|shop.example.org|127.0.0.1|g' \
        -e "s|reports.example.org|$collector|g" \
        -e "s|http://shop:8080|http://$app|g" \
        -e "s|/etc/ssl/certs/ca-certificates.crt|$tls/ca.pem|g" "$example/$1"
}

case "$server" in
    nginx)
        render nginx.conf > "$tmp/reporting.conf"
        cat > "$tmp/nginx.conf" <<EOF
daemon off;
master_process off;
pid nginx.pid;
error_log stderr;
events {}
http {
    access_log off;
    client_body_temp_path body;
    proxy_temp_path proxy;
    fastcgi_temp_path fastcgi;
    uwsgi_temp_path uwsgi;
    scgi_temp_path scgi;
    server {
        listen $site ssl;
        ssl_certificate "$tls/cert.pem";
        ssl_certificate_key "$tls/key.pem";
        # NGINX verifies DNS names. The collector listens on the loopback IP.
        proxy_ssl_name localhost;
        include reporting.conf;
        root "$public";
        default_type text/html;
    }
}
EOF
        exec nginx -e stderr -p "$tmp/" -c nginx.conf
        ;;
    apache)
        modules="$(dirname "$(command -v httpd)")/../modules"
        # mod_ssl checks the DNS name of the upstream certificate.
        if [ "$2" = proxy ]; then collector="localhost:$5"; fi
        render apache.conf > "$tmp/reporting.conf"
        for name in mpm_event unixd authz_core ssl headers setenvif log_config proxy proxy_http allowmethods dir; do
            echo "LoadModule ${name}_module $modules/mod_$name.so"
        done > "$tmp/modules.conf"
        cat > "$tmp/httpd.conf" <<EOF
ServerRoot "$tmp"
Include modules.conf
Listen $site
ServerName $site
DefaultRuntimeDir "$tmp"
PidFile httpd.pid
ErrorLog /dev/stderr
LogLevel warn
StartServers 1
ServerLimit 1
ThreadsPerChild 8
MaxRequestWorkers 8
DocumentRoot "$public"
DirectoryIndex index.html
<Directory "$public">
    Require all granted
    ForceType text/html
</Directory>
<VirtualHost $site>
    SSLEngine on
    SSLCertificateFile "$tls/cert.pem"
    SSLCertificateKeyFile "$tls/key.pem"
    Include reporting.conf
</VirtualHost>
EOF
        exec httpd -X -f "$tmp/httpd.conf"
        ;;
    traefik)
        render traefik.yml > "$tmp/dynamic.yml"
        cat >> "$tmp/dynamic.yml" <<EOF
tls:
  stores:
    default:
      defaultCertificate:
        certFile: "$tls/cert.pem"
        keyFile: "$tls/key.pem"
EOF
        exec traefik --global.checknewversion=false --global.sendanonymoususage=false \
            --entrypoints.websecure.address="$site" --providers.file.filename="$tmp/dynamic.yml" \
            --providers.file.watch=false --serverstransport.rootcas="$tls/ca.pem"
        ;;
    caddy|frankenphp)
        export HALT_SITE="$site" HALT_COLLECTOR="$collector" HALT_CA="$tls/ca.pem"
        if [ "$server" = frankenphp ]; then
            export EXAMPLE="$example/frankenphp.Caddyfile" PUBLIC_ROOT="$tmp/php"
            mkdir "$PUBLIC_ROOT"
            cp "$public/index.html" "$PUBLIC_ROOT/page.html"
            echo '<?php header("X-Sample: php"); readfile(__DIR__ . "/page.html");' > "$PUBLIC_ROOT/index.php"
        else
            export EXAMPLE="$tmp/site.caddy"
            cat > "$EXAMPLE" <<EOF
import "$example/Caddyfile"
handle {
    root * "$public"
    file_server
}
EOF
        fi
        exec "$server" run --config e2e/fixtures/Caddyfile
        ;;
    *) exit 2 ;;
esac
