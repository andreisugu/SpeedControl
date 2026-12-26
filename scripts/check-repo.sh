#!/usr/bin/env bash
# Repo self-check for SpeedControl maintenance guards.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

failures=0
ok() {
    printf '  ok: %s\n' "$1"
}
fail() {
    printf 'FAIL: %s\n' "$1" >&2
    failures=$((failures + 1))
}

# 1. Required governance/tooling files.
for required in AGENTS.md docs/updater-playbook.md scripts/generate-storefronts.sh scripts/smoke-test.sh; do
    if [[ -f "$required" ]]; then
        ok "present: $required"
    else
        fail "missing required file: $required"
    fi
done

# 2. Rust toolchain pin map: rust-toolchain.toml <-> Cargo.toml <-> ci.yml.
channel="$(sed -nE 's/^channel[[:space:]]*=[[:space:]]*"([^"]+)".*/\1/p' rust-toolchain.toml | head -n 1)"
target="$(sed -nE 's/^targets[[:space:]]*=[[:space:]]*\["([^"]+)".*/\1/p' rust-toolchain.toml | head -n 1)"
ci_channel="$(sed -nE 's/^[[:space:]]*RUST_TOOLCHAIN:[[:space:]]*"([^"]+)".*/\1/p' .github/workflows/ci.yml | head -n 1)"
ci_target="$(sed -nE 's/^[[:space:]]*WASM_TARGET:[[:space:]]*([^[:space:]#]+).*/\1/p' .github/workflows/ci.yml | head -n 1 | tr -d '"')"
rust_version="$(sed -nE 's/^rust-version[[:space:]]*=[[:space:]]*"([^"]+)".*/\1/p' Cargo.toml | head -n 1)"

if [[ -n "$channel" ]]; then ok "rust-toolchain.toml channel=$channel"; else fail "missing channel in rust-toolchain.toml"; fi
if [[ -n "$target" ]]; then ok "rust-toolchain.toml target=$target"; else fail "missing targets in rust-toolchain.toml"; fi
if [[ "$channel" == "$ci_channel" ]]; then
    ok "CI RUST_TOOLCHAIN matches rust-toolchain.toml ($channel)"
else
    fail "CI RUST_TOOLCHAIN ($ci_channel) != rust-toolchain.toml channel ($channel)"
fi
if [[ "$target" == "$ci_target" ]]; then
    ok "CI WASM_TARGET matches rust-toolchain.toml ($target)"
else
    fail "CI WASM_TARGET ($ci_target) != rust-toolchain.toml target ($target)"
fi
if [[ -n "$rust_version" && "$channel" == "$rust_version"* ]]; then
    ok "Cargo.toml rust-version ($rust_version) covers pinned toolchain ($channel)"
else
    fail "Cargo.toml rust-version ($rust_version) does not cover pinned toolchain ($channel)"
fi

# 3. Every GitHub Actions uses: entry must be pinned to a 40-char commit SHA.
unpinned="$(grep -rnE '^[[:space:]]*(- )?uses:' .github/workflows/*.yml | grep -vE 'uses:[[:space:]]*[^@[:space:]]+@[0-9a-f]{40}([[:space:]]*(#.*)?)?$' || true)"
if [[ -z "$unpinned" ]]; then
    ok "all GitHub Actions uses: entries are SHA-pinned"
else
    fail "unpinned GitHub Actions uses entries:"
    printf '%s\n' "$unpinned" >&2
fi

# 4. pumpkin-plugin-api dependency source must be crates.io (registry) in Cargo.lock.
plugin_api_lock="$(grep -A3 '^name = "pumpkin-plugin-api"' Cargo.lock || true)"
if grep -q 'source = "registry+https://github.com/rust-lang/crates.io-index"' <<<"$plugin_api_lock"; then
    ok "pumpkin-plugin-api resolves from crates.io registry in Cargo.lock"
else
    fail "pumpkin-plugin-api is not resolved from crates.io registry in Cargo.lock"
fi

# 5. Python bytecode ignored.
for pattern in '__pycache__/' '*.py[cod]'; do
    if grep -Fq -- "$pattern" .gitignore; then
        ok ".gitignore includes $pattern"
    else
        fail ".gitignore missing $pattern"
    fi
done

if [[ "$failures" -ne 0 ]]; then
    printf 'check-repo: %d failure(s)\n' "$failures" >&2
    exit 1
fi
printf 'check-repo: OK\n'
