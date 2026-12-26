#!/usr/bin/env python3
"""Watch Pumpkin upstream for full plugin API and host releases.

Run daily by .github/workflows/upstream-watch.yml. Opens one separate labeled
GitHub issue per component whenever a **full release** (never draft, prerelease,
nightly, canary, dev, alpha, beta, or rc) appears:

  * `pumpkin-plugin-api` crate on crates.io (vs Cargo.lock)
  * `Pumpkin-MC/Pumpkin` host release on GitHub (vs PUMPKIN_VERSION in scripts/smoke-test.sh)

Every issue embeds an immutable dedup marker (`<!-- speedcontrol-upstream-watch: <key> -->`)
searched via GitHub Search API (with repo-issues fallback) so issues never
duplicate even if titles are edited or >100 historical issues exist.

Usage:
  python3 scripts/check-upstream.py [--dry-run]
"""

from __future__ import annotations

import argparse
import base64
import json
import os
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from dataclasses import dataclass
from pathlib import Path
from typing import Any

UPSTREAM_REPO = "Pumpkin-MC/Pumpkin"
API_BASE = "https://api.github.com"
CRATES_INDEX_URL = "https://index.crates.io/pu/mp/pumpkin-plugin-api"
REPO_ROOT = Path(__file__).resolve().parent.parent
UA = "speedcontrol-upstream-watch/2.0"

MARKER_PREFIX = "speedcontrol-upstream-watch:"
PRERELEASE_RE = re.compile(
    r"(?:^|[._-])(alpha|beta|rc|pre|dev|snapshot|nightly|canary)(?:$|[._\d-])",
    re.IGNORECASE,
)

LABEL_DEFS: dict[str, tuple[str, str]] = {
    "upstream-release": ("0e8a16", "Upstream full release available"),
    "upstream:pumpkin": ("e99695", "PumpkinMC host full release"),
    "upstream:pumpkin-api": ("1d76db", "pumpkin-plugin-api crate full release"),
}


@dataclass(frozen=True)
class Finding:
    dedup_key: str
    title: str
    body: str
    labels: tuple[str, ...]


def is_prerelease(ver: str) -> bool:
    """Return True if a version/tag denotes a prerelease (ignores SemVer +build metadata)."""
    core = ver.strip().split("+", 1)[0]
    if not core:
        return True
    if core.lower() in {"nightly", "canary", "latest", "edge"}:
        return True
    return bool(PRERELEASE_RE.search(core))


def semver_core_key(ver: str) -> tuple[int, ...]:
    """Numeric tuple from the core version (before -pre / +build)."""
    core = ver.strip().lstrip("vV").split("+", 1)[0].split("-", 1)[0]
    return tuple(int(p) for p in re.findall(r"\d+", core))


def full_version_key(ver: str) -> tuple[tuple[int, ...], tuple[int, ...]]:
    """Compare (core_semver, build_metadata_numbers), e.g. 0.3.1+26.4.1-26.70."""
    parts = ver.strip().split("+", 1)
    core = semver_core_key(parts[0])
    meta = tuple(int(p) for p in re.findall(r"\d+", parts[1])) if len(parts) == 2 else ()
    return (core, meta)


def marker_comment(dedup_key: str) -> str:
    return f"<!-- {MARKER_PREFIX} {dedup_key} -->"


def fetch_text(url: str, retries: int = 3) -> str:
    last_err: Exception | None = None
    for attempt in range(retries):
        req = urllib.request.Request(url, headers={"User-Agent": UA})
        try:
            with urllib.request.urlopen(req, timeout=30) as resp:
                return resp.read().decode("utf-8", errors="replace")
        except urllib.error.HTTPError as err:
            if err.code in {429, 500, 502, 503, 504} and attempt + 1 < retries:
                time.sleep(1.5 * (attempt + 1))
                last_err = err
                continue
            raise
        except (urllib.error.URLError, TimeoutError) as err:
            last_err = err
            if attempt + 1 < retries:
                time.sleep(1.5 * (attempt + 1))
                continue
            raise
    raise RuntimeError(f"GET {url} failed after retries: {last_err}")


def http_json(
    url: str,
    method: str = "GET",
    token: str | None = None,
    payload: dict[str, Any] | None = None,
    retries: int = 3,
) -> tuple[int, Any]:
    headers = {
        "Accept": "application/vnd.github+json",
        "User-Agent": UA,
        "X-GitHub-Api-Version": "2022-11-28",
    }
    if token:
        headers["Authorization"] = f"Bearer {token}"
    body = None
    if payload is not None:
        body = json.dumps(payload).encode("utf-8")
        headers["Content-Type"] = "application/json"

    last_err: Exception | None = None
    for attempt in range(retries):
        req = urllib.request.Request(url, data=body, headers=headers, method=method)
        try:
            with urllib.request.urlopen(req, timeout=30) as resp:
                raw = resp.read()
                return resp.status, (json.loads(raw.decode("utf-8")) if raw else None)
        except urllib.error.HTTPError as err:
            if err.code == 404:
                return 404, None
            detail = err.read().decode("utf-8", errors="replace")
            if err.code in {429, 500, 502, 503, 504} and attempt + 1 < retries:
                time.sleep(1.5 * (attempt + 1))
                last_err = err
                continue
            raise RuntimeError(f"HTTP {method} {url} failed ({err.code}): {detail}") from err
        except (urllib.error.URLError, TimeoutError) as err:
            last_err = err
            if attempt + 1 < retries:
                time.sleep(1.5 * (attempt + 1))
                continue
            raise RuntimeError(f"HTTP {method} {url} network error: {err}") from err
    raise RuntimeError(f"HTTP {method} {url} failed after retries: {last_err}")


def pinned_crate_version(repo_root: Path | None = None) -> str:
    root = repo_root or REPO_ROOT
    lock_text = (root / "Cargo.lock").read_text(encoding="utf-8")
    m = re.search(r'name = "pumpkin-plugin-api"\nversion = "([^"]+)"', lock_text)
    if not m:
        raise RuntimeError("Could not find pumpkin-plugin-api in Cargo.lock")
    return m.group(1)


def pinned_host_version(repo_root: Path | None = None) -> str:
    root = repo_root or REPO_ROOT
    smoke_text = (root / "scripts" / "smoke-test.sh").read_text(encoding="utf-8")
    m = re.search(r'PUMPKIN_VERSION="\$\{PUMPKIN_VERSION:-([^}]+)\}"', smoke_text)
    if not m:
        raise RuntimeError("Could not find PUMPKIN_VERSION in scripts/smoke-test.sh")
    return m.group(1)


def parse_crates_index(index_text: str) -> list[dict[str, Any]]:
    return [json.loads(line) for line in index_text.splitlines() if line.strip()]


def evaluate_crate(
    pinned: str,
    index_rows: list[dict[str, Any]],
    wit_ver: str = "",
    wit_path: str = "",
) -> tuple[Finding | None, str]:
    full_vers = [
        str(r.get("vers", "")).strip()
        for r in index_rows
        if not r.get("yanked")
        and r.get("vers")
        and not is_prerelease(str(r["vers"]))
        and semver_core_key(str(r["vers"]))
    ]
    if not full_vers:
        return None, "(no full crate release)"

    latest = max(full_vers, key=full_version_key)
    pinned_is_pre = is_prerelease(pinned)
    newer = full_version_key(latest) > full_version_key(pinned) or (
        pinned_is_pre and semver_core_key(latest) == semver_core_key(pinned)
    )
    if not newer or latest == pinned:
        return None, latest

    dedup_key = f"pumpkin-api:{latest}"
    title = f"Upstream pumpkin-plugin-api full release available: {latest}"
    body = (
        f"A newer full release of **`pumpkin-plugin-api`** is available on crates.io.\n\n"
        f"- **Pinned in `Cargo.lock`:** `{pinned}`\n"
        f"- **Latest full release:** [`{latest}`](https://crates.io/crates/pumpkin-plugin-api/{urllib.parse.quote(latest, safe='')})\n"
        + (f"- **Upstream WIT package:** `pumpkin:plugin@{wit_ver}` (`{wit_path}`)\n" if wit_ver else "")
        + "\n### Update checklist\n"
        f"1. Update `pumpkin-plugin-api` in `Cargo.toml` / `Cargo.lock` and verify against the matching Pumpkin host release.\n"
        f"2. Run `cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features --locked -- -D warnings`, `cargo test --no-default-features --target <host> --locked` / `--all-features`, `cargo build --release --locked --target wasm32-wasip3`, and `./scripts/smoke-test.sh`.\n"
        f"3. Run `./scripts/generate-storefronts.sh` (or `--check`) and `./scripts/check-repo.sh`.\n\n"
        f"{marker_comment(dedup_key)}\n"
    )
    return Finding(dedup_key, title, body, ("upstream-release", "upstream:pumpkin-api")), latest


def evaluate_host(pinned: str, releases: list[dict[str, Any]]) -> tuple[Finding | None, str]:
    candidates: list[dict[str, str]] = []
    for rel in releases:
        if rel.get("draft") or rel.get("prerelease"):
            continue
        tag = str(rel.get("tag_name", "")).strip()
        if not tag or is_prerelease(tag) or not semver_core_key(tag):
            continue
        candidates.append(
            {
                "tag": tag,
                "url": str(rel.get("html_url", "")),
                "published_at": str(rel.get("published_at", "")),
            }
        )
    if not candidates:
        return None, "(no full release)"

    latest = max(candidates, key=lambda r: full_version_key(r["tag"]))
    tag = latest["tag"]
    pinned_is_pre = is_prerelease(pinned)
    newer = full_version_key(tag) > full_version_key(pinned) or (
        pinned_is_pre and semver_core_key(tag) == semver_core_key(pinned)
    )
    if not newer or tag == pinned:
        return None, tag

    dedup_key = f"pumpkin:{tag}"
    title = f"Upstream PumpkinMC full release available: {tag}"
    body = (
        f"A newer full release of **PumpkinMC** is published on GitHub.\n\n"
        f"- **Pinned in `scripts/smoke-test.sh`:** `{pinned}`\n"
        f"- **Latest full release:** [{tag}]({latest['url']}) (published `{latest['published_at']}`)\n\n"
        f"### Update checklist\n"
        f"1. Test the current WASM component against `{tag}`:\n"
        f"   ```bash\n"
        f"   PUMPKIN_VERSION='{tag}' ./scripts/smoke-test.sh\n"
        f"   ```\n"
        f"2. If compatible, bump `PUMPKIN_VERSION` in `scripts/smoke-test.sh` and refresh generated docs (`./scripts/generate-storefronts.sh`).\n"
        f"3. Run `./scripts/check-repo.sh` and `./scripts/smoke-test.sh`.\n\n"
        f"{marker_comment(dedup_key)}\n"
    )
    return Finding(dedup_key, title, body, ("upstream-release", "upstream:pumpkin")), tag


def latest_wit_version(token: str | None) -> tuple[str, str]:
    status, entries = http_json(
        f"{API_BASE}/repos/{UPSTREAM_REPO}/contents/crates/pumpkin-plugin-wit", token=token
    )
    if status != 200 or not isinstance(entries, list):
        return "", ""
    wit_dirs = sorted(
        (e["name"] for e in entries if e.get("type") == "dir" and re.fullmatch(r"v\d+\.\d+", e["name"])),
        key=semver_core_key,
        reverse=True,
    )
    for wit_dir in wit_dirs:
        wit_path = f"crates/pumpkin-plugin-wit/{wit_dir}/plugin.wit"
        st, data = http_json(f"{API_BASE}/repos/{UPSTREAM_REPO}/contents/{wit_path}", token=token)
        if st == 200 and isinstance(data, dict) and data.get("content"):
            text = base64.b64decode(data["content"]).decode("utf-8", errors="replace")
            m = re.search(r"package\s+pumpkin:plugin@([^;\s]+)\s*;", text)
            if m:
                return m.group(1), wit_path
    return "", ""


def ensure_label(repo: str, token: str, name: str) -> None:
    color, desc = LABEL_DEFS.get(name, ("1d76db", "Upstream release notification"))
    enc = urllib.parse.quote(name, safe="")
    status, _ = http_json(f"{API_BASE}/repos/{repo}/labels/{enc}", token=token)
    if status == 404:
        http_json(
            f"{API_BASE}/repos/{repo}/labels",
            method="POST",
            token=token,
            payload={"name": name, "color": color, "description": desc},
        )


def issue_exists(repo: str, token: str, finding: Finding) -> bool:
    marker_phrase = f"{MARKER_PREFIX} {finding.dedup_key}"
    query = urllib.parse.quote(f'repo:{repo} is:issue "{marker_phrase}"', safe="")
    try:
        status, data = http_json(f"{API_BASE}/search/issues?q={query}&per_page=5", token=token)
        if status == 200 and isinstance(data, dict) and int(data.get("total_count", 0)) > 0:
            return True
    except RuntimeError as exc:
        print(f"WARN: GitHub search dedup fell back to repo issues scan: {exc}", file=sys.stderr)

    marker_html = marker_comment(finding.dedup_key)
    enc_label = urllib.parse.quote(finding.labels[-1], safe="")
    status, issues = http_json(
        f"{API_BASE}/repos/{repo}/issues?state=all&labels={enc_label}&per_page=100",
        token=token,
    )
    if status != 200 or not isinstance(issues, list):
        return False
    for issue in issues:
        if marker_html in str(issue.get("body") or ""):
            return True
        if str(issue.get("title") or "") == finding.title:
            return True
    return False


def report_finding(repo: str, token: str, finding: Finding, dry_run: bool) -> None:
    label_list = ", ".join(finding.labels)
    if dry_run:
        print(f"[dry-run] Would open issue [{label_list}] ({finding.dedup_key}): {finding.title}")
        return
    for label in finding.labels:
        ensure_label(repo, token, label)
    if issue_exists(repo, token, finding):
        print(f"Issue already exists ({finding.dedup_key}): {finding.title}")
        return
    http_json(
        f"{API_BASE}/repos/{repo}/issues",
        method="POST",
        token=token,
        payload={
            "title": finding.title,
            "body": (
                "> **Autonomous Updater Playbook:** Follow [`docs/updater-playbook.md`](docs/updater-playbook.md) "
                "end-to-end (pre-flight, pin map, upgrade recipes, verification tiers, rollback, and pitfall registry updates).\n\n"
                + finding.body
            ),
            "labels": list(finding.labels),
        },
    )
    print(f"Opened issue [{label_list}] ({finding.dedup_key}): {finding.title}")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="Watch PumpkinMC host and plugin API full releases.")
    parser.add_argument("--dry-run", action="store_true", help="Print findings without creating GitHub issues.")
    args = parser.parse_args(argv)

    token = os.environ.get("GITHUB_TOKEN") or None
    repo = os.environ.get("GITHUB_REPOSITORY", "andreisugu/SpeedControl")

    pinned_crate = pinned_crate_version()
    pinned_host = pinned_host_version()

    findings: list[Finding] = []
    errors: list[str] = []

    # Optional informational WIT context (never fails the run on its own)
    wit_ver, wit_path = "", ""
    try:
        wit_ver, wit_path = latest_wit_version(token)
    except Exception as exc:
        print(f"WARN: Optional WIT lookup skipped: {exc}", file=sys.stderr)

    # 1. pumpkin-plugin-api crate (crates.io full releases only)
    try:
        rows = parse_crates_index(fetch_text(CRATES_INDEX_URL))
        f_crate, latest_crate = evaluate_crate(pinned_crate, rows, wit_ver=wit_ver, wit_path=wit_path)
        print(f"pumpkin-plugin-api  pinned={pinned_crate}  latest_full={latest_crate}")
        if wit_ver:
            print(f"Upstream WIT        package=pumpkin:plugin@{wit_ver} ({wit_path})")
        if f_crate:
            findings.append(f_crate)
    except Exception as exc:
        errors.append(f"pumpkin-plugin-api: {exc}")
        print(f"ERROR: pumpkin-plugin-api check failed: {exc}", file=sys.stderr)

    # 2. Pumpkin host release (GitHub non-draft, non-prerelease releases)
    try:
        status, releases = http_json(
            f"{API_BASE}/repos/{UPSTREAM_REPO}/releases?per_page=20", token=token
        )
        if status != 200 or not isinstance(releases, list):
            raise RuntimeError(f"GitHub releases returned HTTP {status}")
        f_host, latest_host = evaluate_host(pinned_host, releases)
        print(f"PumpkinMC host      pinned={pinned_host}  latest_full={latest_host}")
        if f_host:
            findings.append(f_host)
    except Exception as exc:
        errors.append(f"PumpkinMC host: {exc}")
        print(f"ERROR: PumpkinMC host check failed: {exc}", file=sys.stderr)

    if findings:
        for finding in findings:
            report_finding(repo, token or "", finding, dry_run=args.dry_run)
    else:
        print("Up to date (no new full releases).")

    if errors:
        print(f"Upstream watch completed with {len(errors)} check error(s):", file=sys.stderr)
        for err in errors:
            print(f"  - {err}", file=sys.stderr)
        return 1

    return 0


if __name__ == "__main__":
    sys.exit(main())
