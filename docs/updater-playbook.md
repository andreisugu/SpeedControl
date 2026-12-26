# SpeedControl — Autonomous Updater's Playbook

> **Living Document Rule:** Whenever an upgrade uncovers a new quirk or invariant, append it to
> the **Pitfall Registry** (Section 7) before finishing. This playbook is the canonical
> autonomous-update contract for SpeedControl; follow it end-to-end when handling an
> `upstream-release` issue or bumping any Pumpkin, plugin API, Rust toolchain, or dependency pin.

---

## 0. Definition of "Done" & Hard Integrity Invariants

An upgrade is **NOT done** when it merely compiles or when native unit tests pass. It is done only
when every applicable item below is proven with real command output:

1. Pins and coupled toolchain/CI files are updated accurately (never hand-edit generated blocks).
2. All static, lint, unit, security, and self-check gates pass.
3. **Real headless Pumpkin server verification passes** against the actual pinned host release
   (load, config/schema generation, and live `/speed reload` command — never mocks alone).
4. State-migration/upgrade checks pass whenever config schema, persistence, or runtime behavior
   changed (previous config/persistence shape still loads or migrates cleanly).
5. Derived documentation surfaces are regenerated and in sync:
   `MARKETPLACE.md`, `WORKFLOW.md`, and `README.md` generated blocks.
6. Upstream watcher self-check passes:
   `python3 -B scripts/check-upstream.py --dry-run` reports the upgraded upstream(s) as
   **Up to date** with zero errors.
7. Every required GitHub Actions check is green on `main` (routed through a **Branch + PR**
   whenever any required CI check cannot run locally) **before** closing the corresponding
   `upstream-release` issue, with exact commit SHAs and verification evidence.

### Non-Negotiable Anti-Cheating & Test-Integrity Invariant

- **NEVER weaken assertions, delete tests, skip checks, or alter fixtures/expected outputs** to
  make a breaking upstream change pass. If upstream genuinely broke something, report the blocker
  instead of shipping a hack.
- **NEVER ship fake stubs or silent no-ops** to pretend a new API is implemented. Unsupported
  speed types must continue to fail fast with an explicit error.
- **Supply-chain integrity:** Download host/runtime binaries and dependencies only from official
  sources (`github.com/Pumpkin-MC/Pumpkin` releases with `checksums.sha256`, crates.io, official
  registries). Mandatory SHA-256 verification; never disable TLS (`curl -k`) or bypass checksums.
- **Never log, commit, or paste secrets** (`PUMPKIN_MARKET_TOKEN`, local `~/.config/chaonius`
  tokens, etc.). Never add AI commit trailers/attribution.

---

## 1. Pre-Flight Check & Intake Protocol

### 1.0 Pre-Flight Environment & Git Hygiene (Run BEFORE Editing Anything)

1. **Clean tree and sync check:**
   ```bash
   git status -s
   git fetch origin
   git status -sb
   git pull --ff-only origin main
   ```
   - Abort and report if there are unrelated uncommitted edits.
   - `.github/workflows/storefront-sync.yml` can auto-commit generated doc blocks to `main`;
     always fetch/rebase before editing.
2. **Local toolchain audit:**
   ```bash
   for cmd in rustc cargo python3 shellcheck gh script curl; do
     printf '%-12s %s\n' "$cmd" "$(command -v "$cmd" || echo MISSING)"
   done
   rustc --version
   rustup target list --installed | grep -F wasm32-wasip3 || echo "wasm32-wasip3: MISSING"
   rustup component list --installed | grep -E 'clippy|rustfmt' || true
   gh auth status || true
   ```
   - Record which required CI gates cannot run locally (e.g. Windows native tests, GitHub-hosted
     service behavior, Market write scopes).
   - **Rule:** If ANY required CI check cannot be run locally, use **Branch + PR mode**
     (Section 6), never push directly to `main`.

### 1.1 Intake, Batching & Non-Spam Blocker Policy

List open upstream release issues:
```bash
gh issue list -R andreisugu/SpeedControl --label upstream-release --state open \
  --json number,title,labels,url,createdAt
```

Read each issue (`gh issue view <num> -R andreisugu/SpeedControl --json title,body,labels,comments`)
and triage:

| Issue Type | Action Policy |
| :--- | :--- |
| **Pumpkin host full release** (`upstream:pumpkin`, e.g. `0.3.1+26.4.1-26.70` on current MC line) | Test the current WASM against the new tag and update `PUMPKIN_VERSION` promptly if compatible. |
| **`pumpkin-plugin-api` full release** (`upstream:pumpkin-api` on crates.io) | Update `pumpkin-plugin-api` in `Cargo.toml`/`Cargo.lock`, adapt code for WIT/API changes, test and release if needed. |
| **Beta → Stable graduation / same MC line** | Update immediately and remove temporary caveats from docs. |
| **New Minecraft line** | Check full-stack Pumpkin readiness first; do not bump the host pin blindly if plugin API/loader is not ready. |
| **Genuinely blocked** | Leave `main` clean and green; see Section 5. |

- **Strict Prerelease Rule:** Never replace a stable pin with a prerelease (`-alpha`, `-beta`,
  `-rc`, `-SNAPSHOT`, `nightly`, `canary`, `-dev`) unless the owner explicitly requests it.
- **Non-spam blocker comment rule:** Before commenting on a held issue, read existing comments
  (`gh issue view <num> ... --json comments`). Only add a comment when the blocker state
  materially changed.
- **Mixed batches:** Never let a blocked issue stall unblocked updates; ship unblocked fixes
  independently.

---

## 2. Canonical Pin, Toolchain & CI Co-Change Map

### 2.1 Platform & API Pins

| Upstream / Surface | Source-of-Truth Pin | Coupled / Metadata Files | Generated / Synced Files |
| :--- | :--- | :--- | :--- |
| **PumpkinMC host** | `scripts/smoke-test.sh` (`PUMPKIN_VERSION="${PUMPKIN_VERSION:-...}"`) | `README.md`, `MARKETPLACE.md`, `WORKFLOW.md`; code/tests if host behavior changed | Marker blocks via `./scripts/generate-storefronts.sh`; release smoke test |
| **pumpkin-plugin-api** | `Cargo.toml` (`pumpkin-plugin-api = "0.3.0"`) + `Cargo.lock` (crates.io registry package `0.3.0+26.4-26.70`) | `src/` code/tests if WIT/SDK signatures changed; generated docs compatibility block | Marker blocks via `./scripts/generate-storefronts.sh` |
| **SpeedControl version** | `Cargo.toml` package `version` | `Cargo.lock` top package version, release tag `vX.Y.Z`, generated docs intro/current-build blocks | `MARKETPLACE.md`, `README.md`, GitHub release, Pumpkin Market version |
| **Plugin config schema** | `src/config.rs` (`CONFIG_VERSION`) + migration logic | `src/config.rs` tests, `src/commands.rs` defaults, docs config sample, live config migration | Persisted `config.json` auto-migration on load |
| **Persistence format** | `src/persistence.rs` (`PlayerSpeedData` with `serde(default)`) | UUID key format `{high:016x}{low:016x}`, legacy JSON compatibility tests | `saved_speeds.json` |

### 2.2 Coupled Toolchain, Build & CI Pins (Do NOT Miss These!)

| Toolchain / Driver | Coupled Locations That Must Move Together | Enforcement |
| :--- | :--- | :--- |
| **Rust toolchain & WASM target** | `rust-toolchain.toml` (`channel`, `targets`), `Cargo.toml` (`rust-version`), `.github/workflows/ci.yml` (`RUST_TOOLCHAIN`, `WASM_TARGET`) | `scripts/check-repo.sh` + CI grep gate |
| **GitHub Actions pins** | Every `uses:` in `.github/workflows/*.yml` pinned to full 40-char commit SHA | `scripts/check-repo.sh` |
| **Generated docs blocks** | Marker blocks in `MARKETPLACE.md`, `WORKFLOW.md`, `README.md` generated from pins | `./scripts/generate-storefronts.sh --check` in CI and `storefront-sync.yml` |
| **Marketplace publish** | `.github/workflows/ci.yml` release job pinned action + `PUMPKIN_MARKET_TOKEN` Actions secret + `MARKETPLACE.md` metadata | Release job smoke test + dry-run/inspection before publishing |

- **Never hand-edit:** generated marker blocks in `MARKETPLACE.md` / `WORKFLOW.md` / `README.md`;
  `Cargo.lock` (let Cargo update it); GitHub release notes or Market metadata files generated in
  the workflow.
- Edit source pins, then run `./scripts/generate-storefronts.sh` (not `--check`) and verify with
  `--check`.

---

## 3. Upstream Upgrade Recipes

### 3.1 PumpkinMC Host Release (`upstream:pumpkin`)

1. Check out a branch: `git checkout -b chore/upstream-pumpkin-<tag>` (or follow Branch + PR
   gate in Section 6).
2. Inspect release notes / linked PRs for plugin-host changes (WASI/API/permissions/linker).
3. Test the **current** built artifact against the new release before changing pins:
   ```bash
   cargo build --release --locked --target wasm32-wasip3
   PUMPKIN_VERSION='<new-tag>' ./scripts/smoke-test.sh target/wasm32-wasip3/release/SpeedControl.wasm
   ```
4. If compatible, bump `PUMPKIN_VERSION` in `scripts/smoke-test.sh` (source of truth), then run
   `./scripts/generate-storefronts.sh`, `./scripts/check-repo.sh`, and Tier 1/2 checks.
5. If host behavior changed (e.g. permission cache/config format), update smoke-test config,
   `WORKFLOW.md` docs and `build.sh`/`build.ps1` preapproval; add regression coverage where
   possible.
6. Verify config/persistence migration against existing test data when relevant.
7. Commit, open/refresh PR, wait for all CI checks, close the issue with commit SHA and exact
   verification commands.

### 3.2 `pumpkin-plugin-api` Crate Release (`upstream:pumpkin-api`)

1. Check out a branch and update `pumpkin-plugin-api` in `Cargo.toml` / `Cargo.lock` (crates.io
   only; keep the registry dependency — do not reintroduce the git dependency).
2. Inspect WIT/API changes (new/changed signatures, host behavior); adapt code cleanly and keep
   unsupported features fail-fast. Never weaken tests to force a bump green.
3. Update docs/playbook/pitfall registry if behavior or API references changed.
4. Run full Tier 1 + Tier 2 checks against the matching Pumpkin host release; bump
   `PUMPKIN_VERSION` only after verifying the host pairing.
5. Run `./scripts/generate-storefronts.sh` to refresh generated docs blocks.
6. Commit, open/refresh PR, wait for all CI checks, then close the issue with evidence.

### 3.3 Rust Toolchain, Target & Build-Plugin Updates

1. Update `rust-toolchain.toml` (`channel`, components, `targets`) and `Cargo.toml`
   `rust-version` together.
2. Update `RUST_TOOLCHAIN` / `WASM_TARGET` in `.github/workflows/ci.yml` in the same commit.
3. Ensure all Cargo commands in CI use `--locked`; update pinned Action SHAs only with verified
   official commit SHAs.
4. Run `./scripts/check-repo.sh` (enforces pin equality and SHA pins), then full Tier 1/2 checks.
5. Refresh generated docs blocks with `./scripts/generate-storefronts.sh`.

### 3.4 Config Schema & Persistence Migrations

1. Bump `CONFIG_VERSION` in `src/config.rs` only when adding/changing config fields; use
   `#[serde(default)]` so old configs load, migrate `< CONFIG_VERSION` by saving the updated
   defaulted config, and preserve existing user values.
2. Add/update unit tests in `src/config.rs` covering: default validation, old-version migration,
   schema contains new fields, save/load equality.
3. Keep `PlayerSpeedData` persistence backward compatible (`Option<f32>` + `serde(default)`,
   historical UUID key format); add tests for legacy JSON with missing fields.
4. Add a real smoke/migration check when schema changes: seed a previous-version `config.json`
   in a temp data directory, boot the current plugin, and verify migrated `version` and preserved
   values before closing.

---

## 4. Zero-Human-Testing Verification Pyramid

### Tier 1 — Mandatory on EVERY Update

```bash
./scripts/check-repo.sh
./scripts/generate-storefronts.sh --check
python3 -B -m unittest discover -s scripts -p 'test_check_upstream.py' -v
python3 -B scripts/check-upstream.py --dry-run
shellcheck scripts/*.sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --locked -- -D warnings
cargo test --no-default-features --target x86_64-unknown-linux-gnu --locked
cargo test --all-features --target x86_64-unknown-linux-gnu --locked
cargo build --release --locked --target wasm32-wasip3
./scripts/smoke-test.sh target/wasm32-wasip3/release/SpeedControl.wasm
```

- CI also runs cargo-deny, cargo-audit, native Windows tests, and the tag release workflow.
- `scripts/check-repo.sh` enforces toolchain/CI pin equality, SHA-pinned workflows, crates.io
  `pumpkin-plugin-api` source, required governance files, and Python bytecode ignores.

### Tier 2 — Real Headless Pumpkin Server (Mandatory for ANY runtime/platform bump)

```bash
./scripts/smoke-test.sh target/wasm32-wasip3/release/SpeedControl.wasm
```

The smoke script:
- downloads the pinned official Pumpkin release binary and verifies `checksums.sha256`
- binds `127.0.0.1` on a free ephemeral port (no default 25565/19132 conflicts), disables
  Bedrock/LAN/telemetry/update-checker, and pre-approves SpeedControl's exact permissions via
  `[plugins.overrides.SpeedControl] allowed_permissions`
- waits for `Loaded SpeedControl`, verifies `config.json` (schema version 3) and `schema.json`
  are generated and valid
- sends live `/speed reload` on the server console and asserts both the reload log and command
  response
- stops gracefully and fails on load/permission errors

SpeedControl stays self-contained: no StonyPerms/third-party co-load interop is required. For
player-visible behavior changes (movement attributes, mining calibration, mount lifecycle, FOV),
also run a manual live-client check or the live test server procedure in `WORKFLOW.md` and record
the observed result in the PR/issue.

### Tier 3 — State Migration, Rollback & Upgrade-Migration Checks (Mandatory when touching
storage, config schema, or cutting a release)

1. **Existing-state migration:** Seed a previous-release `plugins/data/SpeedControl/config.json`
   and `saved_speeds.json` (e.g. config v2 with custom caps and legacy fly/walk-only JSON), boot
   the new plugin against the existing data directory, verify config auto-migration to current
   `CONFIG_VERSION`, preserved values, and no errors.
2. **Rollback:** Confirm the previous GitHub release artifact can be restored with the previous
   config/data if a release must be rolled back; never hand-edit generated docs/lockfiles.
   Config migration is one-way unless explicitly designed otherwise — document rollback steps in
   the PR/release notes.
3. **Release verification:** After a tag release, download the published assets, verify SHA-256
   against the build, and smoke-test the downloaded WASM against the pinned host release.

---

## 5. Failure-Handling & Rollback Discipline

- **Fixable breaking API change in upstream:** adapt our code cleanly without weakening tests,
  add a targeted regression unit test, pass Tiers 1–3, and append the lesson to Section 7.
- **Genuine upstream regression / blocker (host crash, missing compatibility, broken linker):**
  - Never ship a hack, skip a test, or push broken code to `main`.
  - Leave `main` clean and green; keep the previous pinned host/API version documented.
  - Read the issue's existing comments first; only post a new concise blocker comment when the
    blocker state materially changed, including exact failing command/error.
  - Do not close the issue while blocked; re-check when upstream ships a fix.
- **Rollback:** revert the offending commit or restore the previous release artifact/config pin;
  cut a new patch release if a published artifact is flawed. Do not move a tag that already has
  a published release; mark the broken release clearly and release a new tag. Re-run smoke test
  and migration checks on the rollback target.

---

## 6. Branch + PR Gate, CI Verification & Issue Closure Protocol

### 6.1 Choosing Branch + PR vs Direct Push

- **Use Branch + PR (`chore/...`) — MANDATORY whenever:**
  - Any required CI job cannot run locally (e.g. Windows native tests, GitHub-hosted services), OR
  - The change touches shared CI/workflows, governance, release/publishing, or is a major/API
    bump/upgrade issue.
  - The owner has explicitly requested Branch + PR mode.
  ```bash
  git checkout -b chore/upstream-<scope>
  git add ...
  git commit -m "chore: bump <surface> to <version>"   # NO AI commit trailers!
  git push -u origin HEAD
  gh pr create --title "chore: bump <surface> to <version>" --body "Resolves #<num> ..."
  gh pr checks --watch
  # Merge ONLY after EVERY required CI check is green.
  gh pr merge --squash --delete-branch
  ```
- **Direct push to `main`** is allowed only when every required CI check ran and passed locally
  and `git pull --ff-only origin main` was verified immediately before pushing. Even then confirm
  `gh run list -R andreisugu/SpeedControl --limit 3` goes green before closing issues.

### 6.2 Final Checklist Before Closing Issues

1. `git status` clean, zero stray artifacts, no `__pycache__/`.
2. Re-run `python3 -B scripts/check-upstream.py --dry-run`; bumped upstream prints `Up to date`.
3. No AI commit trailers and no committed/logged secrets/tokens.
4. All required GitHub Actions checks are green on the merged `main` commit (use `gh pr checks --watch`
   for PR-routed changes).
5. Close each resolved issue with exact commit SHA and verification evidence:
   ```bash
   gh issue close <number> -R andreisugu/SpeedControl --comment \
     "Updated to <version> in <commit-sha> (CI green). Verified with unit tests, real Pumpkin host smoke test, and repo self-check."
   ```

---

## 7. Hard-Won Invariants & Pitfall Registry (Living Section)

Append new findings here whenever an upgrade uncovers a new quirk. Do not regress these:

1. **WASI target mismatch (v0.2.0 outage):** Build with `wasm32-wasip3` (WASI 0.3). Current Rust
   `wasm32-wasip2` components import `wasi:io/poll@0.2.x`, which Pumpkin `0.3.x` Wasmtime linker
   does not provide (`component imports instance wasi:io/poll@0.2.12 ... not found in linker`).
   Native tests/`cargo build` do not catch this — always run the real-host smoke test.
2. **Pumpkin 0.3.1 permission change:** Legacy `plugins/permission_cache.json` (`{"entries":...}`)
   is no longer consulted by 0.3.1. Pre-approve via `pumpkin.toml`
   `[plugins.overrides.SpeedControl] allowed_permissions = ["fs.read.data", "fs.write.data"]`
   (or hash-keyed `plugins/permission_cache/loaded/<sha256>.json` written by `build.sh`/`build.ps1`).
   Non-interactive servers otherwise deny plugin loading.
3. **Mining efficiency semantics:** `pumpkin-core` only adds `MINING_EFFICIENCY` when held-item
   base tool speed is `> 1.0` (vanilla parity), so bare hands/non-harvest tools are unaffected.
   The attribute is additive (cannot slow below `1.0x`); SpeedControl recalibrates per
   `BlockDamageEvent` by measuring base speed and normalizing Haste/Conduit Power, Mining
   Fatigue, and airborne penalty to give exact multiplier for correct tools.
4. **Walk FOV formula:** Vanilla client FOV factor is
   `(MOVEMENT_SPEED / abilities.walk_speed + 1) / 2`. Only modifying `MOVEMENT_SPEED` causes
   extreme screen FOV distortion; `walk_fov_effect: false` (default) syncs `abilities.walk_speed`
   with the walk multiplier to cancel plugin FOV, while `true` keeps `0.1` for native
   speed-relative FOV. Config schema v3; older v1/v2 configs auto-migrate.
5. **Attribute hard bounds are real:** Swim is `1.0–1.5x` (`WATER_MOVEMENT_EFFICIENCY` 0..1),
   sneak max `3.33x` (`SNEAKING_SPEED` base 0.3, max 1.0), mining `>= 1.0x` (additive
   `MINING_EFFICIENCY` 0..1024). Reject invalid values with clear messages; never silently clamp
   or fake an effect.
6. **`pumpkin-plugin-api` must stay a crates.io dependency:** `Cargo.toml` uses
   `pumpkin-plugin-api = "0.3.0"` and `Cargo.lock` resolves registry version
   `0.3.0+26.4-26.70`; upstream watcher tracks crates.io index. Do not reintroduce the git
   dependency.
7. **Toolchain/CI drift:** `rust-toolchain.toml`, `Cargo.toml rust-version`, and CI
   `RUST_TOOLCHAIN`/`WASM_TARGET` must move together; CI enforces a `grep` gate. `cargo-deny`
   action container may have an older Rust that doesn't know `wasm32-wasip3`; set
   `CARGO_BUILD_TARGET: x86_64-unknown-linux-gnu` for that action only.
8. **Smoke-test isolation/race:** Never bind default ports `25565`/`19132` in CI smoke tests
   (can collide and hang/leak). Use loopback + free ephemeral port, disable Bedrock/LAN/telemetry,
   use `script`/FIFO for console commands, and wait for `Server is now running` + `Loaded SpeedControl`.
9. **Generated docs drift:** Version/target/host/badge blocks in `MARKETPLACE.md`, `WORKFLOW.md`,
   and `README.md` are generated from `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml`, and
   `scripts/smoke-test.sh`; run `./scripts/generate-storefronts.sh`, never hand-edit marker blocks.
10. **Release/tag hygiene:** Verify the downloaded release asset's SHA-256 and smoke-test it before
    announcing; only publish Market releases from the release workflow/token. Do not move tags
    once a release is published; cut a new patch version and mark the old release if broken.
11. **Upstream watcher correctness:** Track full releases only (SemVer `+build` metadata is not a
    prerelease; reject `nightly`/`canary`/`-dev`/`-alpha`/`-beta`/`-rc`), use hidden immutable
    markers for dedup, isolate check failures, and keep watcher unit tests green.
12. **Repo hygiene:** Ignore Python bytecode (`__pycache__/`, `*.py[cod]`), never commit tokens or
    secrets, never add AI commit trailers, and SHA-pin every GitHub Action.
