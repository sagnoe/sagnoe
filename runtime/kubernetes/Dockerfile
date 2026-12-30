FROM rust:1.99.1-slim-trixie@sha256:f6c4a35d21dbb3c89d7a8d056c193e94fc09037f2b58dd858b09c39a47dd02d7 AS build
RUN apt-get update && apt-get install -y --no-install-recommends \
    cmake curl g++ jq perl && rm -rf /var/lib/apt/lists/*

# Share the DuckDB library and CLI pins with Nix.
WORKDIR /deps
COPY nix/duckdb.json ./
RUN set -eu; \
    system="$(uname -m)-linux"; \
    jq -e --arg system "$system" '.[$system] + {version}' duckdb.json > db.json; \
    base="https://github.com/duckdb/duckdb/releases/download/v$(jq -r .version db.json)"; \
    platform=$(jq -r .platform db.json); \
    curl -fsSL --retry 3 "$base/duckdb-cli-$platform.tar.gz" -o cli.tgz; \
    curl -fsSL --retry 3 "$base/duckdb-shared-libs-$platform.tar.gz" -o lib.tgz; \
    echo "$(jq -r .cli db.json)  cli.tgz" | sha256sum -c -; \
    echo "$(jq -r .lib db.json)  lib.tgz" | sha256sum -c -; \
    tar -xzf cli.tgz duckdb; tar -xzf lib.tgz; rm cli.tgz lib.tgz

# DuckPack's Linux ARM64 wheel lacks a DuckDB symbol. Use the native CLI.
ARG TARGETARCH
RUN set -eu; \
    case "$TARGETARCH" in \
      amd64) sha=8d203641e8fbbf437a5fac977aebbc6c9071bc1ece20145c77cbbed9c2989b40 ;; \
      arm64) sha=6595de076bc09cf0b2744330b08b1934653d7e7b0e776dd255792b692f8a974e ;; \
      *) exit 1 ;; \
    esac; \
    curl -fsSL --retry 3 "https://github.com/Benjas86/duckpack/releases/download/v0.3.7/duckpack-linux-$TARGETARCH" -o duckpack; \
    echo "$sha  duckpack" | sha256sum -c -; chmod 755 duckpack; ./duckpack --version

WORKDIR /build
ENV DUCKDB_LIB_DIR=/deps DUCKDB_INCLUDE_DIR=/deps
COPY Cargo.toml Cargo.lock ./
COPY src/ src/
COPY dashboard/dist/ dashboard/dist/
COPY dashboard/index.html dashboard/home.html dashboard/
COPY docs/ docs/
RUN cargo build --locked --release --bin halt9000 && strip -o /deps/halt9000 target/release/halt9000 \
    && rm -rf target "$CARGO_HOME/registry"

FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979
RUN apt-get update && apt-get install -y --no-install-recommends \
    libstdc++6 && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY --from=build /deps/libduckdb.so /usr/lib/
COPY --from=build /deps/duckdb /deps/duckpack /deps/halt9000 /usr/local/bin/
COPY duckpack.toml runtime/apply-schema.sh runtime/kubernetes/init.sh ./
COPY tables/schema.sql tables/
ENV DB=/data/collector.duckdb HOME=/tmp
USER 10001:10001
ENTRYPOINT ["/usr/local/bin/halt9000"]
