features := if env('DUCKDB_LIB_DIR', '') == '' { '--features embedded' } else { '' }
suite := "cargo test --locked --manifest-path e2e/Cargo.toml " + features + " --test"

# Check formatting, readability and collector tests before each commit.
quick: _format readability
    cargo test --locked {{features}}

_format:
    cargo fmt --all -- --check
    cargo fmt --manifest-path e2e/Cargo.toml -- --check

# Warn above 3/15/5 and fail above 5/25/8 for nesting, cognitive complexity and arguments.
readability: _tls
    #!/bin/sh
    set -eu
    export CARGO_TARGET_DIR="$PWD/target"
    for manifest in Cargo.toml e2e/Cargo.toml; do
        set -- --locked --all-targets --manifest-path "$manifest" {{features}} --
        CLIPPY_CONF_DIR="$PWD/.config/readability" cargo clippy "$@" -W clippy::excessive_nesting -W clippy::cognitive_complexity -W clippy::too_many_arguments
        CLIPPY_CONF_DIR="$PWD" cargo clippy "$@" -D clippy::excessive_nesting -D clippy::cognitive_complexity -D clippy::too_many_arguments
    done

# Evaluate Nix and apply the schema twice to a disposable database.
schema:
    #!/bin/sh
    set -eu
    export HALT9000_DOMAIN=collector.example.test HALT9000_GIT_URL=git@example.test:owner/repo.git
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT
    ssh-keygen -q -t ed25519 -N '' -f "$tmp/operator"
    export HALT9000_OPERATOR_KEY="$(cat "$tmp/operator.pub")"
    nix flake check --impure --no-build --all-systems
    nix-instantiate --eval --strict -A halt9000.config.services.halt9000.domain | grep -Fx '"collector.example.test"'
    out=$(nix build .#duckpack --no-link --print-out-paths)
    cli=$(nix build .#duckdb --no-link --print-out-paths)
    "$out/bin/duckpack" --version | grep -F 'DuckDB engine: v2.'
    "$cli/bin/duckdb" -version | grep '^v2\.'
    for pass in 1 2; do
        PATH="$cli/bin:$out/bin:$PATH" DB="$tmp/schema.duckdb" sh runtime/apply-schema.sh .
    done
    PATH="$cli/bin:$out/bin:$PATH" sh tests/report-ids.sh "$tmp"

_tls:
    bash e2e/tls.sh

_build: _tls
    cargo build --locked {{features}}

# Check HTTPS delivery against a disposable collector.
https: _build
    CARGO_TARGET_DIR="$PWD/target" {{suite}} https

# Run both browsers or select one server with just test e2e both nginx.
[positional-arguments]
e2e browser="both" filter="": _build
    #!/bin/sh
    set -eu
    filter=$2
    case "$1" in
        both) set -- firefox chrome ;;
        firefox|chrome) set -- "$1" ;;
        *) echo "Choose firefox, chrome or both" >&2; exit 2 ;;
    esac
    export CARGO_TARGET_DIR="$PWD/target"
    status=0
    for browser do
        (
            if [ "$browser" = firefox ] && [ -n "${FIREFOX_BIN:-}" ]; then export BROWSER_BIN="$FIREFOX_BIN"; fi
            if [ "$browser" = chrome ]; then
                if [ -n "${CHROME_DRIVER_DIR:-}" ]; then
                    export PATH="$CHROME_DRIVER_DIR:$PATH"
                    export BROWSER_BIN="${CHROME_BIN:?Set CHROME_BIN with CHROME_DRIVER_DIR}"
                elif command -v chromium >/dev/null; then
                    export BROWSER_BIN="$(command -v chromium)"
                fi
            fi
            BROWSER="$browser" {{suite}} reports -- --test-threads=1 "$filter"
        ) || status=1
    done
    exit "$status"

# Measure k6 latency and DuckDB growth. Override RATE, DURATION, BATCH or MEASUREMENTS.
load: _build
    RATE="${RATE:-40}" DURATION="${DURATION:-60s}" BATCH="${BATCH:-20}" MEASUREMENTS="${MEASUREMENTS:-measurements.json}" \
        CARGO_TARGET_DIR="$PWD/target" {{suite}} load -- --nocapture

# Check that the Rust tests catch mutations.
mutants:
    cargo mutants --in-place {{features}} --timeout 60

# Test the Kubernetes runtime on an isolated local Docker cluster.
kubernetes:
    bash runtime/kubernetes/test.sh

# Run the same browser scenarios against either installation, with disposable data.
[positional-arguments]
runtime target: _tls
    #!/bin/sh
    set -eu
    # Keep the tools and VM available across Nix garbage collection until cleanup finishes.
    profiles=$(mktemp -d)
    trap 'rm -rf "$profiles"' EXIT
    nix print-dev-env --profile "$profiles/dev" >/dev/null
    case "$1" in
        kubernetes)
            nix develop .#kubernetes --profile "$profiles/kubernetes" -c bash runtime/kubernetes/test.sh browsers
            ;;
        hetzner)
            vm=$(nix build --out-link "$profiles/vm" --print-out-paths .#browser-vm)
            export HALT9000_TEST_VM="$vm/bin/run-halt9000-test-vm" HALT9000_TEST_RUNTIME=hetzner
            just test https
            just test e2e
            ;;
        *) echo "Choose hetzner or kubernetes" >&2; exit 2 ;;
    esac

# Run all standard suites in sequence. Kubernetes is opt-in.
all: quick schema https load e2e mutants
