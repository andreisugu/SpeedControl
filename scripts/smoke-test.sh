#!/usr/bin/env bash
# Smoke-test a built SpeedControl plugin against a real, pinned Pumpkin release.
#
# Usage:
#   scripts/smoke-test.sh [path/to/SpeedControl.wasm]
#
# Environment overrides:
#   PUMPKIN_VERSION   Pumpkin release tag to test (default: 0.3.1+26.4.1-26.70)
#   PUMPKIN_ASSET     Release binary asset name (default: pumpkin-X64-Linux)
#   PUMPKIN_CACHE_DIR Directory for the downloaded Pumpkin binary
#   PUMPKIN_BIN       Use an already-downloaded Pumpkin binary instead
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WASM_PATH="${1:-$ROOT_DIR/target/wasm32-wasip3/release/SpeedControl.wasm}"
PUMPKIN_VERSION="${PUMPKIN_VERSION:-0.3.1+26.4.1-26.70}"
PUMPKIN_ASSET="${PUMPKIN_ASSET:-pumpkin-X64-Linux}"
CACHE_DIR="${PUMPKIN_CACHE_DIR:-${RUNNER_TEMP:-${TMPDIR:-/tmp}}/pumpkin-smoke-cache}"
PUMPKIN_BIN="${PUMPKIN_BIN:-$CACHE_DIR/${PUMPKIN_VERSION}-${PUMPKIN_ASSET}}"

sha256_file() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{ print $1 }'
    elif command -v shasum >/dev/null 2>&1; then
        shasum -a 256 "$1" | awk '{ print $1 }'
    else
        echo "error: sha256sum or shasum is required" >&2
        return 1
    fi
}

strip_ansi() {
    sed -E "s/$(printf '\033')\\[[0-9;]*[mK]//g"
}

if [[ ! -f "$WASM_PATH" ]]; then
    echo "error: plugin WASM not found: $WASM_PATH" >&2
    exit 1
fi

if [[ ! -x "$PUMPKIN_BIN" ]]; then
    mkdir -p "$(dirname "$PUMPKIN_BIN")"
    encoded_version="${PUMPKIN_VERSION//+/%2B}"
    base_url="https://github.com/Pumpkin-MC/Pumpkin/releases/download/${encoded_version}"
    checksums_file="${PUMPKIN_BIN}.checksums.sha256"

    if [[ ! -f "$checksums_file" ]]; then
        echo "Fetching checksums for Pumpkin $PUMPKIN_VERSION..."
        curl -fsSL --retry 3 "$base_url/checksums.sha256" -o "$checksums_file"
    fi

    expected_sha="$(awk -v asset="$PUMPKIN_ASSET" '$2 == asset { print $1; exit }' "$checksums_file")"
    if [[ -z "$expected_sha" ]]; then
        echo "error: no checksum found for $PUMPKIN_ASSET in $checksums_file" >&2
        exit 1
    fi

    echo "Downloading Pumpkin $PUMPKIN_VERSION ($PUMPKIN_ASSET)..."
    tmp_bin="${PUMPKIN_BIN}.download"
    curl -fsSL --retry 3 "$base_url/$PUMPKIN_ASSET" -o "$tmp_bin"
    chmod +x "$tmp_bin"

    actual_sha="$(sha256_file "$tmp_bin")"
    if [[ "$actual_sha" != "$expected_sha" ]]; then
        echo "error: checksum mismatch for $PUMPKIN_ASSET (expected $expected_sha, got $actual_sha)" >&2
        rm -f "$tmp_bin"
        exit 1
    fi
    mv "$tmp_bin" "$PUMPKIN_BIN"
fi

work_dir="$(mktemp -d "${TMPDIR:-/tmp}/speedcontrol-smoke.XXXXXX")"
server_pid=""
cleanup() {
    if [[ -n "$server_pid" ]] && kill -0 "$server_pid" 2>/dev/null; then
        kill -TERM "$server_pid" 2>/dev/null || true
        for _ in $(seq 1 40); do
            kill -0 "$server_pid" 2>/dev/null || break
            sleep 0.25
        done
        if kill -0 "$server_pid" 2>/dev/null; then
            kill -KILL "$server_pid" 2>/dev/null || true
        fi
        wait "$server_pid" 2>/dev/null || true
    fi
    rm -rf "$work_dir"
}
trap cleanup EXIT

mkdir -p "$work_dir/plugins"
cp "$WASM_PATH" "$work_dir/plugins/SpeedControl.wasm"
# Pumpkin 0.3.1+ pre-approves plugin permissions via configuration; the legacy
# plugins/permission_cache.json file is no longer consulted.
cat > "$work_dir/pumpkin.toml" <<'EOF'
[plugins.overrides.SpeedControl]
allowed_permissions = ["fs.read.data", "fs.write.data"]
EOF

echo "Starting Pumpkin $PUMPKIN_VERSION to load SpeedControl..."
(cd "$work_dir" && exec "$PUMPKIN_BIN") > "$work_dir/server.log" 2>&1 < /dev/null &
server_pid=$!

loaded=false
for _ in $(seq 1 120); do
    if grep -aq "Failed to load plugin" "$work_dir/server.log"; then
        break
    fi
    if grep -aq "Loaded SpeedControl" "$work_dir/server.log"; then
        loaded=true
        break
    fi
    if ! kill -0 "$server_pid" 2>/dev/null; then
        break
    fi
    sleep 0.25
done

if [[ "$loaded" == true && -f "$work_dir/plugins/data/SpeedControl/config.json" && -f "$work_dir/plugins/data/SpeedControl/schema.json" ]]; then
    echo "PASS: SpeedControl loaded on Pumpkin $PUMPKIN_VERSION"
    strip_ansi < "$work_dir/server.log" | grep -aE "Found cached permission decision|Loaded SpeedControl|Failed to load plugin" || true
    exit 0
fi

echo "FAIL: SpeedControl did not load on Pumpkin $PUMPKIN_VERSION" >&2
strip_ansi < "$work_dir/server.log" | tail -100 >&2 || true
exit 1
