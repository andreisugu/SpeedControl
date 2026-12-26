# ⚡ SpeedControl for Pumpkin Minecraft Server

<p align="center">
  <img src="assets/speedcontrol-icon.svg" alt="SpeedControl app icon" width="180" height="180">
</p>

[![CI](https://github.com/andreisugu/SpeedControl/actions/workflows/ci.yml/badge.svg)](https://github.com/andreisugu/SpeedControl/actions/workflows/ci.yml)
[![Language](https://img.shields.io/badge/Language-Rust-orange.svg)](https://www.rust-lang.org/)
<!-- BEGIN GENERATED: badges -->
[![Target](https://img.shields.io/badge/Target-wasm32--wasip3-blue.svg)](https://wasi.dev/)
[![Pumpkin Host](https://img.shields.io/badge/Pumpkin-0.3.1%2B26.4.1--26.70-f97316.svg)](https://pumpkinmc.org/)
[![Plugin API](https://img.shields.io/badge/Plugin_API-0.3.0%2B26.4--26.70-ea580c.svg)](https://docs.pumpkinmc.org/plugin-dev/introduction)
[![Rust](https://img.shields.io/badge/Rust_2024-1.100.1-000000.svg?logo=rust&logoColor=white)](https://www.rust-lang.org/)
<!-- END GENERATED: badges -->
[![Security](https://img.shields.io/badge/Security-cargo--audit%20%2F%20deny-green.svg)](https://github.com/rustsec/rustsec)
[![License](https://img.shields.io/badge/License-MIT%20%2F%20Apache--2.0-lightgrey.svg)](#license)
[![Discord](https://img.shields.io/badge/Discord-Join_the_community-5865F2?logo=discord&logoColor=white)](https://discord.gg/hMpK3QpXKn)

`SpeedControl` is a high-performance, enterprise-grade WebAssembly (WASM) plugin written in Rust for the [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin) Minecraft server. It offers server administrators fine-grained control over player movement speeds with persistent databases, configurable safety boundaries, auto-generated JSON schemas, structured telemetry, and zero-cost feature flags.

> **Maintainers:** the canonical text for the Pumpkin marketplace listing is maintained in [MARKETPLACE.md](MARKETPLACE.md). The release workflow syncs it to the Market listing automatically on each `v*` tag.

<!-- BEGIN GENERATED: versions -->
**Current build:** SpeedControl `0.2.2` · plugin API `pumpkin-plugin-api 0.3.0+26.4-26.70` · Rust `1.100.1` (edition `2024`) · target `wasm32-wasip3` · verified Pumpkin host `0.3.1+26.4.1-26.70` (Minecraft `26.4.1` Java / `1.26.70` Bedrock)
<!-- END GENERATED: versions -->

---

## ✨ Features

- **🌐 Unified `/speed` Command:** Controls flying, walking, swimming, sneaking, mining, and living-mount speeds under one cohesive command branch, plus diagnostics (`info`), reset, clear, and config reload.
- **🧱 Real Host Levers:** Uses `MOVEMENT_SPEED`, `SNEAKING_SPEED`, `WATER_MOVEMENT_EFFICIENCY`, and `MINING_EFFICIENCY` attribute modifiers from `pumpkin-plugin-api`; flying continues to use the flight ability. Unsupported types (`attack`, `elytra`) fail fast with an explicit message instead of faking an effect.
- **💾 Persistent Speed DB:** Saves custom speeds to a persistent database (`saved_speeds.json`) and seamlessly reapplies them when players join. Older files with only fly/walk entries remain readable.
- **🛡️ Fail-Fast Configuration Validation:** Automatically generates a JSON Schema (`schema.json`) in the data directory on startup. Validates the `config.json` boundaries on load and safely falls back to defaults instead of panicking.
- **🔒 Enterprise Security & Auditing:** Audits dependencies via `cargo-deny` and `cargo-audit` to prevent license leaks (GPL copyleft block) and insecure crates.
- **⚡ Zero-Cost Cargo Feature Flags:** Selectively compile debug logs and experimental subcommands using Rust features, keeping production binaries lightweight.
- **🤖 Modern CI/CD Workflow:** Automatically compiles, formats, and executes unit tests natively across Linux & Windows on every pull request, and publishes production artifacts to GitHub Releases on version tags (`v*`).
- **🔭 Upstream Watch:** A daily scheduled workflow opens labeled issues when `pumpkin-plugin-api` publishes a new full crates.io release (`upstream-release` + `upstream:pumpkin-api`) or PumpkinMC publishes a new host release (`upstream-release` + `upstream:pumpkin`) worth smoke-testing.
- **🛒 Automatic Pumpkin Market Publishing:** On `v*` tag releases, CI uploads the verified WASM, release notes, and synced `MARKETPLACE.md` description to the Market listing via the release-scoped `PUMPKIN_MARKET_TOKEN` Actions secret.

---

## 🛠️ Commands & Permissions

By default, administrative command roots require Minecraft **Op Level 2** (or matching permission nodes via permission management plugins).

| Command | Alias / Subcommand | Description | Permission Node |
| :--- | :--- | :--- | :--- |
| `/speed fly <multiplier> [player]` | `/flyspeed`, `/fs` | Sets creative flight speed multiplier via `abilities.fly_speed` (e.g., `1.5` for 150%) | `SpeedControl:command.flyspeed` |
| `/speed walk <multiplier> [player]` | `/walkspeed`, `/ws` | Sets walking speed multiplier via a `MOVEMENT_SPEED` modifier (e.g., `2.0` for 200%) | `SpeedControl:command.walkspeed` |
| `/speed sneak <multiplier> [player]` | — | Sets sneaking speed multiplier via `SNEAKING_SPEED` (`0.1`–`3.33`) | `SpeedControl:command.sneakspeed` |
| `/speed swim <multiplier> [player]` | — | Sets swimming speed multiplier via `WATER_MOVEMENT_EFFICIENCY` (`1.0`–`1.5`) | `SpeedControl:command.swimspeed` |
| `/speed mining <multiplier> [player]` | — | Sets mining speed multiplier via additive `MINING_EFFICIENCY` bonus (`>= 1.0`); recalibrated per block/tool | `SpeedControl:command.miningspeed` |
| `/speed mount <multiplier> [player]` | — | Sets mount speed multiplier on living mounts (applied on mount, cleaned on dismount) | `SpeedControl:command.mountspeed` |
| `/speed <type> reset [player]` | — | Removes the plugin's modifier/override for that type (vanilla default) | `SpeedControl:command.<type>speed` |
| `/speed info [player]` | — | Displays live attribute/ability values, swim efficiency, mining bonus, and mount status | `SpeedControl:command.speed` |
| `/speed clear [player]` | — | Removes all plugin modifiers for target and deletes their database entry | `SpeedControl:command.speed` |
| `/speed reload` | — | Hot-reloads configuration limits without restarting | `SpeedControl:command.reload` |
| `/speed experimental` | *(with `extras` feature)* | Executes experimental speed logic sub-routines | `SpeedControl:command.speed` |

> [!NOTE]
> `/speed attack` and `/speed elytra` are registered in the command tree for permission compatibility, but fail fast with an explicit "not supported" message. Pumpkin core currently has no effective server/client lever for attack cooldown speed or elytra glide speed (see the table below).

---

## 🧭 Supported Speed Types & Mechanics

| Type | Host lever | Mapping and limits | Effective on |
| :--- | :--- | :--- | :--- |
| **Fly** | `PlayerAbilities.fly_speed` | `raw = 0.05 × multiplier` (vanilla default `0.05`) | Java creative flight |
| **Walk** | `MOVEMENT_SPEED` attribute, id `speedcontrol:walk` | `multiply_total` with delta `multiplier - 1.0`; player base `0.1`, so value is exactly `0.1 × multiplier`. The vanilla client FOV factor is `(MOVEMENT_SPEED / abilities.walk_speed + 1) / 2`; by default `abilities.walk_speed` is synced to `0.1 × multiplier` to cancel the plugin's own FOV distortion while keeping vanilla Speed/Slowness FOV behavior relative. Set `walk_fov_effect: true` to keep `abilities.walk_speed = 0.1`, enabling the client's speed-relative FOV effect `(multiplier + 1) / 2`. | Java (and any synced attribute consumer) |
| **Sneak** | `SNEAKING_SPEED` attribute, id `speedcontrol:sneak` | `add` with delta `0.3 × (multiplier - 1.0)`; base `0.3`, max `1.0`, so exact linear `0.3 × multiplier` up to `3.33x`. | Java client only (Bedrock does not receive this attribute) |
| **Swim** | `WATER_MOVEMENT_EFFICIENCY` attribute, id `speedcontrol:swim` | `add` with value `clamp((multiplier - 1.0) × 2.0, 0, 1)`; maps supported `1.0x`–`1.5x` onto efficiency `0.0`–`1.0`. | Java client only; water physics are nonlinear and saturate near `1.5x` |
| **Mining** | `MINING_EFFICIENCY` attribute, id `speedcontrol:mining` | Recalibrated on every block dig start: measures the player's base mining speed with our modifier removed, normalizes out Haste/Conduit Power, Mining Fatigue, and the airborne penalty, then adds `base_speed × (multiplier - 1.0)`. The resulting speed is exactly `multiplier ×` normal for any correct tool, accounting for tool tier, Efficiency enchantment, and effects. Bare hands and non-harvest tools are unchanged because Pumpkin (matching vanilla) only applies `MINING_EFFICIENCY` when held-item base tool speed is `> 1.0`. Requires `multiplier >= 1.0`. | Java and Bedrock (server-validated block breaking) |
| **Mount** | Vehicle `MOVEMENT_SPEED` attribute, id `speedcontrol:mount` | `multiply_total` with delta `multiplier - 1.0`, applied to the living vehicle on `EntityMountEvent` (and re-applied on join if already riding); removed on `EntityDismountEvent`, leave, clear, or reset. Preserves randomized horse/camel/etc. base speed. | Java living mob mounts (horses, donkeys, pigs, striders, camels); boats/minecarts are rejected as unsupported |
| **Attack** | *(none)* | `ATTACK_SPEED` exists in the protocol but Pumpkin's server cooldown is hardcoded to base `4.0` and never reads the attribute; changing it makes the client indicator disagree with server damage timing. | Rejected fail-fast |
| **Elytra** | *(none)* | Pumpkin core has no elytra glide physics and the vanilla glide path does not read `FLYING_SPEED`; no syncable attribute controls glide speed. | Rejected fail-fast |

Modifiers are added/replaced/removed only by the plugin's own namespaced ids (`speedcontrol:*`); the plugin never calls `reset_attribute` or `reset_all_attributes`, so vanilla, tool, enchantment, and potion modifiers remain intact.

---

## ⚙️ Configuration & Schema Validation

On startup, the plugin creates its data folder (`plugins/SpeedControl`) and generates:

1. **`config.json`** (version 3; version 1 and 2 files are migrated automatically with new fields set to their defaults):
   ```json
   {
     "version": 3,
     "max_fly_speed_multiplier": 10.0,
     "max_walk_speed_multiplier": 10.0,
     "max_swim_speed_multiplier": 1.5,
     "max_sneak_speed_multiplier": 3.33,
     "max_mount_speed_multiplier": 10.0,
     "max_mining_speed_multiplier": 10.0,
     "mining_reference_speed": 8.0,
     "walk_fov_effect": false
   }
   ```
2. **`schema.json`**: An auto-generated JSON Schema derived from the Rust structure, offering autocomplete validation inside modern JSON editors (like VS Code).

If configuration parameters fail validation (e.g., negative caps, non-finite values, or values exceeding the allowed `0.0 < cap <= 100.0` boundary), the loader logs the error and gracefully applies safe defaults to keep the server stable. Per-type representability limits (e.g., sneaking `<= 3.33x`, swimming `1.0x`–`1.5x`, mining `>= 1.0x`) are enforced by the command executor before anything is applied.

`walk_fov_effect` toggles the client's screen FOV effect for walking speed. When `false` (default), SpeedControl cancels the plugin's own FOV distortion so faster walking does not zoom/warp the view. When `true`, `abilities.walk_speed` stays at the vanilla `0.1`, giving the client's speed-relative FOV change `(multiplier + 1) / 2`. Reloading config with `/speed reload` updates online players immediately; `/speed info` shows the current setting.

`mining_reference_speed` is the fallback mining speed used for the initial modifier and validation limits before the first block dig; once a player starts mining, the bonus is recalibrated against that block and held tool. The default is `8.0` (diamond-pickaxe baseline). The add-only `MINING_EFFICIENCY` attribute cannot slow mining, and bare-hand/non-harvest mining is unaffected because Pumpkin only adds the attribute when the tool's base speed for the block is above `1.0`.

Persistent data in `saved_speeds.json` stores optional `fly_multiplier`, `walk_multiplier`, `swim_multiplier`, `sneak_multiplier`, `mount_multiplier`, and `mining_multiplier` fields per player UUID; missing fields in older files deserialize as `None` (no override).

---

## 🧩 Cargo Feature Flags

You can customize compilation features to strip out code and maintain zero-cost binary footprints:

- **`development-logs`**: Enables detailed `tracing::debug` instrumentation during persistence I/O, player join events, and command executors.
- **`extras`**: Enables experimental features (like the `/speed experimental` subcommand executor).

Compile with features:
```bash
cargo build --release --features "extras,development-logs"
```

---

## 🏗️ Local Development & Automation

Local coordination scripts are provided for both Windows (PowerShell) and Linux/macOS (Bash) environments to manage linting, testing, and deployment:

### Windows (PowerShell)
```powershell
# 1. Standard build, copy to target server, and pre-approve WASM permissions
.\build.ps1

# 2. Build with custom feature flags
.\build.ps1 -Features "extras,development-logs"

# 3. Execute quality gates: cargo fmt, clippy, local deny/audit scans, and native tests
.\build.ps1 -Test -Lint

# 4. Clean build outputs, target folders, and duplicate build-checks
.\build.ps1 -Clean

# 5. Full CI Workflow: checks EVERYTHING (fmt, clippy warnings-as-errors, deny, audit, tests under all feature matrices) and builds only on success
.\build.ps1 -CI
```

### Linux & macOS (Bash)
```bash
# 1. Standard build, copy to target server, and pre-approve WASM permissions
./build.sh

# 2. Build with custom feature flags
./build.sh -f "extras,development-logs"

# 3. Execute quality gates: cargo fmt, clippy, local deny/audit scans, and native tests
./build.sh -l -t

# 4. Clean build outputs, target folders, and duplicate build-checks
./build.sh -c

# 5. Full CI Workflow: checks EVERYTHING (fmt, clippy warnings-as-errors, deny, audit, tests under all feature matrices) and builds only on success
./build.sh --ci
```

---

## 🧪 Testing & Mocking

The business logic, attribute/multiplier mapping, persistence, and configuration parsers are fully testable on standard native host architectures.
- **Testing coverage:** Native unit tests cover the pure attribute-modifier math and representability validation (`speed_type.rs`), backward-compatible legacy JSON deserialization, persistence accessors, and an in-memory `SpeedStore` implementation (`persistence.rs`), plus configuration validation, migration, and schema generation (`config.rs`).
- **No Host Imports in Tests:** The `SpeedStore` trait allows tests to exercise persistence logic without touching filesystems or calling Pumpkin's WASM host imports.
- **Real Host Smoke Test:** `scripts/smoke-test.sh` boots a pinned real Pumpkin release on an isolated loopback ephemeral port (Bedrock/LAN/telemetry disabled), verifies plugin load, legacy config migration, config/schema generation, and executes live `/speed reload`. CI runs this for build and release artifacts so native tests cannot hide a WASI linker mismatch.
- **Repo Guards:** `scripts/check-repo.sh`, `scripts/generate-storefronts.sh --check`, upstream watcher unit tests, and `shellcheck scripts/*.sh` all run in CI.
- Run tests natively on your development machine:
  ```bash
  cargo test --target <your-native-host-triple> --all-features --locked
  ```

---

## Community

Setup questions, bug reports, and feature requests are welcome on Discord:
**[discord.gg/hMpK3QpXKn](https://discord.gg/hMpK3QpXKn)**

## 📄 License

This project is dual-licensed under either:
* Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or http://www.apache.org/licenses/LICENSE-2.0)
* MIT license ([LICENSE-MIT](LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.
