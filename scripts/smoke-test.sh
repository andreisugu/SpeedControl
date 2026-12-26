#!/usr/bin/env bash
# Smoke-test a built SpeedControl plugin against a real, pinned Pumpkin release.
#
# Boots an isolated loopback-only Pumpkin server on a free ephemeral port, verifies
# the plugin loads and generates config/schema, then exercises the live `/speed reload`
# console command. The downloaded release binary is verified against checksums.sha256.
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
DEFAULT_WASM_TARGET="$(sed -nE 's/^targets[[:space:]]*=[[:space:]]*\["([^"]+)".*/\1/p' "$ROOT_DIR/rust-toolchain.toml" | head -n 1)"
: "${DEFAULT_WASM_TARGET:?failed to read target from rust-toolchain.toml}"
WASM_PATH="${1:-$ROOT_DIR/target/$DEFAULT_WASM_TARGET/release/SpeedControl.wasm}"
PUMPKIN_VERSION="${PUMPKIN_VERSION:-0.3.1+26.4.1-26.70}"
PUMPKIN_ASSET="${PUMPKIN_ASSET:-pumpkin-X64-Linux}"
CACHE_DIR="${PUMPKIN_CACHE_DIR:-${RUNNER_TEMP:-${TMPDIR:-/tmp}}/pumpkin-smoke-cache}"
PUMPKIN_BIN="${PUMPKIN_BIN:-$CACHE_DIR/${PUMPKIN_VERSION}-${PUMPKIN_ASSET}}"

for cmd in curl python3 script; do
    command -v "$cmd" >/dev/null 2>&1 || {
        echo "error: required tool missing: $cmd" >&2
        exit 1
    }
done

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

free_tcp_port() {
    python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()'
}

strip_ansi_file() {
    LC_ALL=C sed -e 's/\x1B\[[0-9;]*[A-Za-z]//g' -e 's/\r$//' "$1" > "$2"
}

if [[ ! -s "$WASM_PATH" ]]; then
    echo "error: plugin WASM not found or empty: $WASM_PATH" >&2
    exit 1
fi
WASM_PATH="$(cd "$(dirname "$WASM_PATH")" && pwd)/$(basename "$WASM_PATH")"

if [[ ! -x "$PUMPKIN_BIN" ]]; then
    mkdir -p "$(dirname "$PUMPKIN_BIN")"
    encoded_version="${PUMPKIN_VERSION//+/%2B}"
    base_url="https://github.com/Pumpkin-MC/Pumpkin/releases/download/${encoded_version}"
    checksums_file="${PUMPKIN_BIN}.checksums.sha256"

    if [[ ! -s "$checksums_file" ]]; then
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
PUMPKIN_BIN="$(cd "$(dirname "$PUMPKIN_BIN")" && pwd)/$(basename "$PUMPKIN_BIN")"

work_dir="$(mktemp -d "${TMPDIR:-/tmp}/speedcontrol-smoke.XXXXXX")"
server_dir="$work_dir/server"
raw_log="$work_dir/server.raw.log"
clean_log="$work_dir/server.log"
fifo="$work_dir/console.fifo"
server_pid=""
console_open=false

# shellcheck disable=SC2329 # invoked indirectly by trap
cleanup() {
    if [[ "$console_open" == true ]]; then
        exec 9>&- 2>/dev/null || true
    fi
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
trap cleanup EXIT INT TERM

wait_log() {
    local desc="$1"
    local needle="$2"
    local timeout_s="${3:-45}"
    for _ in $(seq 1 $((timeout_s * 5))); do
        strip_ansi_file "$raw_log" "$clean_log"
        if grep -qF -- "$needle" "$clean_log" 2>/dev/null; then
            echo "  ok: $desc"
            return 0
        fi
        if grep -qE 'Failed to load plugin|Permission denied for plugin' "$clean_log" 2>/dev/null; then
            echo "FAIL: plugin failed to load or was denied permissions" >&2
            tail -n 80 "$clean_log" >&2
            exit 1
        fi
        if ! kill -0 "$server_pid" 2>/dev/null; then
            break
        fi
        sleep 0.2
    done
    strip_ansi_file "$raw_log" "$clean_log"
    echo "FAIL: timed out waiting for '$needle' ($desc)" >&2
    tail -n 80 "$clean_log" >&2
    exit 1
}

mkdir -p "$server_dir/plugins"
cp "$WASM_PATH" "$server_dir/plugins/SpeedControl.wasm"
JAVA_PORT="$(free_tcp_port)"

# Seed a legacy v2 config so the real host load also verifies config migration to v3.
mkdir -p "$server_dir/plugins/data/SpeedControl"
cat > "$server_dir/plugins/data/SpeedControl/config.json" <<'JSON'
{
  "version": 2,
  "max_fly_speed_multiplier": 7.5,
  "max_walk_speed_multiplier": 4.0,
  "max_swim_speed_multiplier": 1.5,
  "max_sneak_speed_multiplier": 3.33,
  "max_mount_speed_multiplier": 10.0,
  "max_mining_speed_multiplier": 10.0,
  "mining_reference_speed": 8.0
}
JSON

# Loopback-only, free ephemeral port, Bedrock/LAN/telemetry disabled; pre-approve
# SpeedControl's exact permissions via Pumpkin 0.3.1+ configuration.
cat > "$server_dir/pumpkin.toml" <<TOML
[networking.java]
enabled = true
address = "127.0.0.1:${JAVA_PORT}"
online_mode = false

[networking.bedrock]
enabled = false

[networking.query]
enabled = false

[networking.management]
enabled = false

[networking.lan_broadcast]
enabled = false

[plugins]
enabled = true
ask_permission_confirmation = false
allow_unsigned = true

[plugins.overrides.SpeedControl]
allowed_permissions = ["fs.read.data", "fs.write.data"]

[update_checker]
enabled = false

[telemetry]
enabled = false
TOML

mkfifo "$fifo"
exec 9<>"$fifo"
console_open=true
: > "$raw_log"

echo "Starting Pumpkin $PUMPKIN_VERSION on 127.0.0.1:${JAVA_PORT}..."
(
    cd "$server_dir"
    exec script -qec "$PUMPKIN_BIN" /dev/null
) <"$fifo" >"$raw_log" 2>&1 &
server_pid=$!

wait_log "Pumpkin server reached console" "Server is now running" 60
wait_log "SpeedControl loaded" "Loaded SpeedControl" 15

config_path="$server_dir/plugins/data/SpeedControl/config.json"
schema_path="$server_dir/plugins/data/SpeedControl/schema.json"
if [[ ! -s "$config_path" || ! -s "$schema_path" ]]; then
    echo "FAIL: SpeedControl did not generate config.json and schema.json" >&2
    exit 1
fi

python3 - "$config_path" "$schema_path" <<'PY'
import json
import sys

with open(sys.argv[1], encoding="utf-8") as config_file:
    config = json.load(config_file)
assert config.get("version") == 3, f"unexpected config version: {config.get('version')}"
assert config.get("max_fly_speed_multiplier") == 7.5, "legacy max_fly_speed_multiplier was not preserved"
assert config.get("max_walk_speed_multiplier") == 4.0, "legacy max_walk_speed_multiplier was not preserved"
assert config.get("walk_fov_effect") is False, f"unexpected walk_fov_effect default: {config.get('walk_fov_effect')}"

with open(sys.argv[2], encoding="utf-8") as schema_file:
    schema = json.load(schema_file)
assert isinstance(schema, dict) and schema, "generated schema.json is empty"
PY
echo "  ok: legacy config.json migrated to v3 and schema.json generated and valid"

printf '/speed reload\n' >&9
wait_log "SpeedControl /speed reload command executed" "Plugin configuration reloaded successfully." 15
wait_log "SpeedControl config reload logged" "Plugin configuration hot-reloaded by administrator" 15

printf 'stop\n' >&9 || true
exec 9>&-
console_open=false
for _ in $(seq 1 100); do
    kill -0 "$server_pid" 2>/dev/null || break
    sleep 0.2
done
if kill -0 "$server_pid" 2>/dev/null; then
    kill -TERM "$server_pid" 2>/dev/null || true
    sleep 1
    kill -KILL "$server_pid" 2>/dev/null || true
fi
wait "$server_pid" 2>/dev/null || true
server_pid=""

strip_ansi_file "$raw_log" "$clean_log"
if grep -qE 'Failed to load plugin|Permission denied for plugin' "$clean_log"; then
    echo "FAIL: plugin load error detected" >&2
    tail -n 80 "$clean_log" >&2
    exit 1
fi

echo "PASS: SpeedControl loaded, generated config/schema, and executed /speed reload on Pumpkin $PUMPKIN_VERSION"
