#!/usr/bin/env python3
"""Watch Pumpkin upstream for plugin API bumps and new releases.

Run daily by .github/workflows/upstream-watch.yml. Opens a GitHub issue with a
dedicated label when either:
  * upstream's `pumpkin:plugin@...` WIT API version differs from the version at
    the `pumpkin-plugin-api` revision pinned in Cargo.lock, or
  * Pumpkin's latest GitHub release differs from the host version pinned in
    scripts/smoke-test.sh.

Existing issues (open or closed) with the same title are treated as already
reported; close an issue after updating SpeedControl to receive a new one on
the next upstream bump.

Usage:
  python3 scripts/check-upstream.py [--dry-run]

Environment:
  GITHUB_TOKEN       GitHub token with issues:write for the target repo
                     (optional for --dry-run, recommended for API rate limits)
  GITHUB_REPOSITORY  Target repository, e.g. andreisugu/SpeedControl
"""

from __future__ import annotations

import base64
import json
import os
import re
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Any

UPSTREAM_REPO = "Pumpkin-MC/Pumpkin"
API_BASE = "https://api.github.com"
REPO_ROOT = Path(__file__).resolve().parent.parent
DRY_RUN = "--dry-run" in sys.argv[1:]


def github_request(
    method: str,
    url: str,
    token: str | None = None,
    payload: dict[str, Any] | None = None,
) -> tuple[int, Any]:
    headers = {
        "Accept": "application/vnd.github+json",
        "User-Agent": "speedcontrol-upstream-watch",
        "X-GitHub-Api-Version": "2022-11-28",
    }
    if token:
        headers["Authorization"] = f"Bearer {token}"
    body = None
    if payload is not None:
        body = json.dumps(payload).encode("utf-8")
        headers["Content-Type"] = "application/json"

    request = urllib.request.Request(url, data=body, headers=headers, method=method)
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            raw = response.read()
            return response.status, (json.loads(raw.decode("utf-8")) if raw else None)
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return 404, None
        detail = error.read().decode("utf-8", errors="replace")
        raise RuntimeError(f"GitHub API {method} {url} failed ({error.code}): {detail}") from error


def pinned_plugin_api_rev() -> str:
    lock_text = (REPO_ROOT / "Cargo.lock").read_text(encoding="utf-8")
    match = re.search(
        r'name = "pumpkin-plugin-api"\n'
        r'version = "[^"]+"\n'
        r'source = "git\+https://github\.com/Pumpkin-MC/Pumpkin#([0-9a-f]{40})"',
        lock_text,
    )
    if not match:
        raise RuntimeError("Could not find pinned pumpkin-plugin-api git revision in Cargo.lock")
    return match.group(1)


def pinned_host_version() -> str:
    smoke_text = (REPO_ROOT / "scripts" / "smoke-test.sh").read_text(encoding="utf-8")
    match = re.search(r'PUMPKIN_VERSION="\$\{PUMPKIN_VERSION:-([^}]+)\}"', smoke_text)
    if not match:
        raise RuntimeError("Could not find PUMPKIN_VERSION default in scripts/smoke-test.sh")
    return match.group(1)


def version_key(version: str) -> tuple[int, ...]:
    return tuple(int(part) for part in re.findall(r"\d+", version))


def latest_plugin_api(token: str | None, ref: str | None = None) -> tuple[str, str, str]:
    """Returns (api_version, wit_directory, wit_path) for the upstream WIT tree."""
    ref_query = f"?ref={urllib.parse.quote(ref)}" if ref else ""
    status, entries = github_request(
        "GET",
        f"{API_BASE}/repos/{UPSTREAM_REPO}/contents/crates/pumpkin-plugin-wit{ref_query}",
        token=token,
    )
    if status != 200 or not isinstance(entries, list):
        raise RuntimeError(f"Could not list pumpkin-plugin-wit at ref {ref or 'default branch'}")

    wit_dirs = sorted(
        (
            entry["name"]
            for entry in entries
            if entry.get("type") == "dir" and re.fullmatch(r"v\d+\.\d+", entry["name"])
        ),
        key=version_key,
        reverse=True,
    )
    if not wit_dirs:
        raise RuntimeError("No versioned WIT directories found in crates/pumpkin-plugin-wit")

    for wit_dir in wit_dirs:
        wit_path = f"crates/pumpkin-plugin-wit/{wit_dir}/plugin.wit"
        ref_suffix = f"?ref={urllib.parse.quote(ref)}" if ref else ""
        status, file_data = github_request(
            "GET",
            f"{API_BASE}/repos/{UPSTREAM_REPO}/contents/{wit_path}{ref_suffix}",
            token=token,
        )
        if status != 200 or not isinstance(file_data, dict):
            continue
        content = base64.b64decode(file_data["content"]).decode("utf-8", errors="replace")
        match = re.search(r"package\s+pumpkin:plugin@([^;\s]+)\s*;", content)
        if match:
            return match.group(1), wit_dir, wit_path

    raise RuntimeError("Could not find package pumpkin:plugin@<version> declaration in plugin.wit")


def latest_release(token: str | None) -> dict[str, str] | None:
    status, release = github_request(
        "GET",
        f"{API_BASE}/repos/{UPSTREAM_REPO}/releases/latest",
        token=token,
    )
    if status == 404 or not release:
        return None
    return {
        "tag": release["tag_name"],
        "url": release["html_url"],
        "published_at": release.get("published_at") or "",
    }


def existing_issue_titles(target_repo: str, token: str | None) -> set[str]:
    titles: set[str] = set()
    page = 1
    while page <= 5:
        status, issues = github_request(
            "GET",
            f"{API_BASE}/repos/{target_repo}/issues?state=all&per_page=100&page={page}",
            token=token,
        )
        if status != 200 or not isinstance(issues, list):
            break
        for issue in issues:
            if "pull_request" not in issue:
                titles.add(issue["title"])
        if len(issues) < 100:
            break
        page += 1
    return titles


def ensure_label(target_repo: str, token: str | None, name: str, color: str, description: str) -> None:
    encoded = urllib.parse.quote(name, safe="")
    status, _ = github_request(
        "GET",
        f"{API_BASE}/repos/{target_repo}/labels/{encoded}",
        token=token,
    )
    if status == 200:
        return
    if DRY_RUN:
        print(f"[dry-run] Would create label {name!r}")
        return
    github_request(
        "POST",
        f"{API_BASE}/repos/{target_repo}/labels",
        token=token,
        payload={"name": name, "color": color, "description": description},
    )


def open_issue(
    target_repo: str,
    token: str | None,
    title: str,
    body: str,
    labels: list[str],
    existing_titles: set[str],
) -> None:
    if title in existing_titles:
        print(f"Already reported: {title}")
        return
    if DRY_RUN:
        print(f"[dry-run] Would open issue: {title}")
        return
    for name, color, description in LABELS:
        if name in labels:
            ensure_label(target_repo, token, name, color, description)
    status, issue = github_request(
        "POST",
        f"{API_BASE}/repos/{target_repo}/issues",
        token=token,
        payload={"title": title, "body": body, "labels": labels},
    )
    if status != 201 or not isinstance(issue, dict):
        raise RuntimeError(f"Failed to open issue {title!r}")
    print(f"Opened issue: {issue['html_url']}")


LABELS = [
    ("upstream", "5319e7", "Upstream Pumpkin compatibility tracking"),
    ("upstream-plugin-api", "d93f0b", "Pumpkin plugin API (WIT) changed upstream"),
    ("upstream-release", "fbca04", "New Pumpkin release published upstream"),
]


def main() -> int:
    target_repo = os.environ.get("GITHUB_REPOSITORY", "andreisugu/SpeedControl")
    token = os.environ.get("GITHUB_TOKEN") or None
    if not token and not DRY_RUN:
        print("error: GITHUB_TOKEN is required unless --dry-run is used", file=sys.stderr)
        return 1

    pinned_rev = pinned_plugin_api_rev()
    pinned_api, pinned_dir, _ = latest_plugin_api(token, pinned_rev)
    latest_api, latest_dir, latest_wit_path = latest_plugin_api(token)
    pinned_host = pinned_host_version()
    release = latest_release(token)

    print(f"Pinned plugin API: {pinned_api} ({pinned_dir} at {pinned_rev[:12]})")
    print(f"Latest plugin API: {latest_api} ({latest_dir}, {latest_wit_path})")
    print(f"Pinned host smoke-test version: {pinned_host}")
    print(f"Latest Pumpkin release: {release['tag'] if release else 'none'}")

    existing_titles: set[str] | None = None
    if pinned_api != latest_api:
        existing_titles = existing_issue_titles(target_repo, token)
        title = f"[Upstream] Pumpkin plugin API bumped to {latest_api}"
        body = (
            "## Upstream plugin API bump detected\n\n"
            f"- **Pinned dependency revision:** `{pinned_rev}`\n"
            f"- **Pinned WIT API:** `pumpkin:plugin@{pinned_api}` (`{pinned_dir}`)\n"
            f"- **Latest upstream WIT API:** `pumpkin:plugin@{latest_api}` "
            f"([`{latest_wit_path}`](https://github.com/{UPSTREAM_REPO}/blob/master/{latest_wit_path}))\n\n"
            "## Checklist\n\n"
            "- [ ] Update the `pumpkin-plugin-api` dependency / `Cargo.lock` to the new upstream revision\n"
            "- [ ] Update code, tests, and docs for the plugin API changes\n"
            "- [ ] Run `cargo fmt`, Clippy, unit tests, and `scripts/smoke-test.sh` against a matching Pumpkin release\n"
            "- [ ] Tag/publish the updated SpeedControl release and update `MARKETPLACE.md`\n\n"
            f"Pinned API details are read from [`Cargo.lock`](https://github.com/{target_repo}/blob/main/Cargo.lock); "
            "this issue is generated by `scripts/check-upstream.py`."
        )
        open_issue(
            target_repo,
            token,
            title,
            body,
            ["upstream", "upstream-plugin-api"],
            existing_titles,
        )

    if release and release["tag"] != pinned_host:
        if existing_titles is None:
            existing_titles = existing_issue_titles(target_repo, token)
        title = f"[Upstream] Pumpkin release {release['tag']}"
        body = (
            "## New Pumpkin release detected\n\n"
            f"- **Latest release:** [{release['tag']}]({release['url']})"
            + (f" (published {release['published_at']})" if release["published_at"] else "")
            + "\n"
            f"- **Currently pinned smoke-test host:** `{pinned_host}` "
            "in [`scripts/smoke-test.sh`](https://github.com/"
            f"{target_repo}/blob/main/scripts/smoke-test.sh)\n\n"
            "A new host release is worth checking even when the plugin API version did not change, "
            "because Wasmtime/linker or host behavior can change independently of WIT.\n\n"
            "## Checklist\n\n"
            f"- [ ] Bump `PUMPKIN_VERSION` in `scripts/smoke-test.sh` to `{release['tag']}`\n"
            "- [ ] Run `scripts/smoke-test.sh target/wasm32-wasip3/release/SpeedControl.wasm` and CI smoke tests\n"
            "- [ ] Confirm SpeedControl loads and fix any host/linker/API changes\n"
            "- [ ] Tag/publish a SpeedControl release if any changes were needed\n\n"
            "This issue is generated by `scripts/check-upstream.py`."
        )
        open_issue(
            target_repo,
            token,
            title,
            body,
            ["upstream", "upstream-release"],
            existing_titles,
        )

    if pinned_api == latest_api and (release is None or release["tag"] == pinned_host):
        print("Up to date: no upstream API bump or new host release to report.")
    return 0


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except RuntimeError as error:
        print(f"error: {error}", file=sys.stderr)
        raise SystemExit(1) from error
