#!/usr/bin/env bash
#
# generate-storefronts.sh - sync generated version/target/host/badge blocks in place.
#
# Reads source-of-truth pins directly from Cargo.toml, Cargo.lock, rust-toolchain.toml,
# and scripts/smoke-test.sh, then updates only the marked blocks in MARKETPLACE.md,
# WORKFLOW.md, and README.md. Hand-authored prose outside the markers is untouched.
#
# Usage:
#   scripts/generate-storefronts.sh           # update generated blocks in place
#   scripts/generate-storefronts.sh --check   # exit 1 if any generated block drifts

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
CHECK="false"

case "${1:-}" in
    "")
        ;;
    --check)
        CHECK="true"
        ;;
    -h | --help)
        echo "usage: scripts/generate-storefronts.sh [--check]"
        exit 0
        ;;
    *)
        echo "generate-storefronts: unknown argument $1" >&2
        echo "usage: scripts/generate-storefronts.sh [--check]" >&2
        exit 2
        ;;
esac

python3 - "$REPO_ROOT" "$CHECK" <<'PY'
from __future__ import annotations

import difflib
import re
import sys
from pathlib import Path

root = Path(sys.argv[1])
check = sys.argv[2].lower() == "true"


def fail(message: str) -> None:
    print(f"generate-storefronts: {message}", file=sys.stderr)
    raise SystemExit(1)


def read(rel: str) -> str:
    return (root / rel).read_text(encoding="utf-8")


def require(pattern: str, text: str, what: str, flags: int = 0) -> re.Match[str]:
    match = re.search(pattern, text, flags)
    if not match:
        fail(f"failed to extract {what}")
    return match


cargo = read("Cargo.toml")
cargo_package = require(r"^\[package\]\s*$(.*?)(?=^\[|\Z)", cargo, "Cargo.toml [package]", re.M | re.S).group(1)
speedcontrol_version = require(r'^version\s*=\s*"([^"]+)"', cargo_package, "SpeedControl version", re.M).group(1)
edition = require(r'^edition\s*=\s*"([^"]+)"', cargo_package, "Cargo edition", re.M).group(1)

lock_text = read("Cargo.lock")
plugin_api = require(
    r'^\[\[package\]\]\s*\nname = "pumpkin-plugin-api"\nversion = "([^"]+)"',
    lock_text,
    "pumpkin-plugin-api version from Cargo.lock",
    re.M,
).group(1)

toolchain_text = read("rust-toolchain.toml")
rust_channel = require(r'^channel\s*=\s*"([^"]+)"', toolchain_text, "rust channel", re.M).group(1)
wasm_target = require(r'^targets\s*=\s*\["([^"]+)"', toolchain_text, "wasm target", re.M).group(1)

smoke_text = read("scripts/smoke-test.sh")
host_version = require(
    r'PUMPKIN_VERSION="\$\{PUMPKIN_VERSION:-([^}]+)\}"',
    smoke_text,
    "PUMPKIN_VERSION from scripts/smoke-test.sh",
).group(1)

if "+" not in host_version:
    fail(f"PUMPKIN_VERSION {host_version!r} has no +<MC-version> build metadata")
mc_meta = host_version.split("+", 1)[1]
if "-" not in mc_meta:
    fail(f"PUMPKIN_VERSION {host_version!r} has no Java-Bedrock separator")
mc_java, mc_bedrock_raw = mc_meta.split("-", 1)
mc_bedrock = mc_bedrock_raw if mc_bedrock_raw.startswith("1.") else f"1.{mc_bedrock_raw}"


def badge_escape(value: str) -> str:
    return value.replace("-", "--").replace("+", "%2B").replace(" ", "%20")


host_badge = badge_escape(host_version)
api_badge = badge_escape(plugin_api)

blocks: dict[str, dict[str, str]] = {
    "README.md": {
        "badges": "\n".join(
            [
                f"[![Target](https://img.shields.io/badge/Target-{badge_escape(wasm_target)}-blue.svg)](https://wasi.dev/)",
                f"[![Pumpkin Host](https://img.shields.io/badge/Pumpkin-{host_badge}-f97316.svg)](https://pumpkinmc.org/)",
                f"[![Plugin API](https://img.shields.io/badge/Plugin_API-{api_badge}-ea580c.svg)](https://docs.pumpkinmc.org/plugin-dev/introduction)",
                f"[![Rust](https://img.shields.io/badge/Rust_{edition}-{rust_channel}-000000.svg?logo=rust&logoColor=white)](https://www.rust-lang.org/)",
            ]
        ),
        "versions": (
            f"**Current build:** SpeedControl `{speedcontrol_version}` · plugin API "
            f"`pumpkin-plugin-api {plugin_api}` · Rust `{rust_channel}` (edition `{edition}`) · "
            f"target `{wasm_target}` · verified Pumpkin host `{host_version}` "
            f"(Minecraft `{mc_java}` Java / `{mc_bedrock}` Bedrock)"
        ),
    },
    "MARKETPLACE.md": {
        "intro": (
            f"SpeedControl v{speedcontrol_version} implements **real host levers** for every supported speed type. "
            "No cosmetic-only FOV scaling and no silent no-ops."
        ),
        "compatibility": "\n".join(
            [
                f"- **Plugin API:** `pumpkin-plugin-api {plugin_api}`",
                f"- **Build target:** `{wasm_target}`",
                f"- **Rust toolchain:** `{rust_channel}` (edition `{edition}`)",
                f"- **Verified host:** Pumpkin `{host_version}` (Minecraft `{mc_java}` Java / `{mc_bedrock}` Bedrock)",
            ]
        ),
    },
    "WORKFLOW.md": {
        "toolchain": "\n".join(
            [
                f"Ensure the pinned Rust toolchain (`{rust_channel}`), `rustfmt`, `clippy`, and target `{wasm_target}` are installed:",
                "```bash",
                f"rustup toolchain install {rust_channel} --profile minimal --component rustfmt --component clippy",
                f"rustup target add {wasm_target} --toolchain {rust_channel}",
                "```",
            ]
        ),
        "pins": (
            f"> **Current pins:** Rust `{rust_channel}` · target `{wasm_target}` · plugin API "
            f"`{plugin_api}` · verified Pumpkin host `{host_version}` "
            f"(Minecraft `{mc_java}` Java / `{mc_bedrock}` Bedrock)."
        ),
    },
}


def sync_file(rel: str, file_blocks: dict[str, str]) -> tuple[str, str]:
    original = read(rel)
    updated = original
    for name, content in file_blocks.items():
        begin = f"<!-- BEGIN GENERATED: {name} -->"
        end = f"<!-- END GENERATED: {name} -->"
        if updated.count(begin) != 1 or updated.count(end) != 1:
            fail(f"{rel} must contain exactly one {begin!r} and one {end!r}")
        pattern = re.compile(re.escape(begin) + r".*?" + re.escape(end), re.S)
        updated = pattern.sub(lambda _match, b=begin, c=content, e=end: f"{b}\n{c}\n{e}", updated, count=1)
    return original, updated


drifted = False
for rel, file_blocks in blocks.items():
    original, updated = sync_file(rel, file_blocks)
    if original == updated:
        continue
    if check:
        drifted = True
        print(f"generate-storefronts: drift detected in {rel}", file=sys.stderr)
        diff = difflib.unified_diff(
            original.splitlines(keepends=True),
            updated.splitlines(keepends=True),
            fromfile=f"a/{rel}",
            tofile=f"b/{rel}",
        )
        sys.stderr.writelines(diff)
    else:
        (root / rel).write_text(updated, encoding="utf-8")
        print(f"generate-storefronts: updated {rel}")

if check:
    if drifted:
        print("generate-storefronts: run ./scripts/generate-storefronts.sh to refresh generated blocks", file=sys.stderr)
        raise SystemExit(1)
    print("generate-storefronts: generated blocks are up to date")
PY
