# ⚡ SpeedControl for Pumpkin Server

**SpeedControl** is a high-performance, enterprise-grade movement modifier built specifically for the Pumpkin Minecraft server architecture. Written in Rust and compiled to WebAssembly (WASM), it gives administrators granular control over player movement speeds with a near-zero memory footprint and rock-solid stability.

> **Marketplace listing copy:** This file is the canonical source for the Pumpkin marketplace description. The release workflow syncs it to the Market listing (en-US) on each `v*` tag; update it here for the next release.

---

## 🟢 Critical State & Supported Features

<!-- BEGIN GENERATED: intro -->
SpeedControl v0.2.2 implements **real host levers** for every supported speed type. No cosmetic-only FOV scaling and no silent no-ops.
<!-- END GENERATED: intro -->

> 🛩️ **Fully Working:** Flight, walking, swimming, sneaking, mining, and living-mount speed control, plus persistent saves, database purging, administrative info lookups, and configuration hot-reloading.
>
> 🚫 **Unsupported (Fail-Fast):** Attack cooldown and elytra glide speed. Pumpkin currently exposes no effective server/client lever for these, so the commands return an explicit "not supported" message instead of pretending to work.
>
> 🧱 **Attribute-Backed Movement:** Walking now changes real `MOVEMENT_SPEED`, not just the player's field of view. Swimming, sneaking, and mining use their corresponding movement attributes. Mount speed is applied to the living vehicle and cleaned up automatically when the player dismounts or disconnects.

### Speed Type Support

| Type | Host Lever | Supported Range | Effective On |
| --- | --- | --- | --- |
| **Fly** | `PlayerAbilities.fly_speed` | Configurable, default cap `10.0x` | Java creative flight |
| **Walk** | `MOVEMENT_SPEED` attribute | Configurable, default cap `10.0x`; optional speed-relative FOV effect via `walk_fov_effect` (off by default) | Java clients (synced attribute); Bedrock attribute support is unverified |
| **Swim** | `WATER_MOVEMENT_EFFICIENCY` attribute | `1.0x`–`1.5x` | Java clients; water physics saturate near `1.5x` |
| **Sneak** | `SNEAKING_SPEED` attribute | Up to `3.33x` | Java clients |
| **Mining** | `MINING_EFFICIENCY` attribute | `>= 1.0x`; exact multiplier on correct tools, recalibrated per block | Java and Bedrock (server-side block breaking); bare hands/non-harvest tools are unaffected |
| **Mount** | Living vehicle `MOVEMENT_SPEED` | Configurable, default cap `10.0x` | Java living mounts (horses, donkeys, pigs, striders, camels); boats and minecarts are unsupported |
| **Attack** | None | Rejected | Pumpkin's server cooldown is hardcoded and does not read `ATTACK_SPEED` |
| **Elytra** | None | Rejected | Pumpkin has no elytra glide physics or syncable glide-speed attribute |

Modifiers use the plugin's own namespaced IDs (`speedcontrol:*`) and only replace or remove their own entries. Vanilla, tool, enchantment, and potion modifiers remain intact.

---

## ✨ Features

- **Unified `/speed` Command:** Manage flight, walking, swimming, sneaking, mining, and living-mount speeds from one command branch, with reset, info, clear, and reload subcommands.
- **Optional Walk FOV Effect:** Walking speed changes real movement without warping your screen by default; enable `walk_fov_effect` in `config.json` if you want the vanilla speed-relative FOV change.
- **Persistent Player Database:** Saves per-player multipliers to `saved_speeds.json` and reapplies them when players reconnect. Older files with only fly/walk entries remain readable.
- **Fail-Fast Configuration Validation:** Generates a JSON Schema (`schema.json`) in the plugin data folder for editor autocomplete. Invalid values are logged and safely replaced with defaults instead of crashing the server.
- **Safe Modifier Lifecycle:** Mount modifiers are applied on mount, reapplied on join if already riding, and removed on dismount, disconnect, reset, or clear.
- **Built for Performance:** Rust's memory safety, WASM execution, and zero-cost Cargo feature flags keep overhead off the server's ticking loops.
- **Security Auditing:** CI runs `cargo-deny` and `cargo-audit` on every push to catch license and dependency issues.

---

## 📊 Commands & Permissions

By default, administrative actions require Minecraft **Op Level 2** or the matching permission node listed below.

*Supported commands accept multipliers up to the server-configured cap, subject to each speed type's representable range. Vanilla defaults are **1.0x** (raw walk speed: `0.1`, raw fly speed: `0.05`).*

| Command | Base Alias | Description | Status | Permission Node |
| --- | --- | --- | --- | --- |
| `/speed fly <mult> [player]` | `/flyspeed`, `/fs` | Sets creative flight speed multiplier (e.g., `1.5` for 150%) | 🟢 Working | `SpeedControl:command.flyspeed` |
| `/speed walk <mult> [player]` | `/walkspeed`, `/ws` | Sets walking speed via a real `MOVEMENT_SPEED` modifier | 🟢 Working | `SpeedControl:command.walkspeed` |
| `/speed swim <mult> [player]` | — | Sets swimming efficiency (`1.0`–`1.5`) | 🟢 Working | `SpeedControl:command.swimspeed` |
| `/speed sneak <mult> [player]` | — | Sets sneaking speed (up to `3.33`) | 🟢 Working | `SpeedControl:command.sneakspeed` |
| `/speed mining <mult> [player]` | — | Sets the additive mining efficiency bonus (`>= 1.0`); recalibrated per block/tool | 🟢 Working | `SpeedControl:command.miningspeed` |
| `/speed mount <mult> [player]` | — | Sets living-mount speed; applied on mount and cleaned on dismount | 🟢 Working | `SpeedControl:command.mountspeed` |
| `/speed <type> reset [player]` | — | Removes this plugin's modifier/override for that type | 🟢 Working | *(Matches type node)* |
| `/speed info [player]` | — | Shows live attribute/ability values, swim efficiency, mining bonus, and mount status | 🟢 Working | `SpeedControl:command.speed` |
| `/speed clear [player]` | — | Removes all plugin modifiers and deletes the player's database entry | 🟢 Working | `SpeedControl:command.speed` |
| `/speed reload` | — | Hot-reloads configuration limits without a server restart | 🟢 Working | `SpeedControl:command.reload` |
| `/speed attack <mult> [player]` | — | Rejected: Pumpkin does not apply attack-speed attributes to cooldowns | 🔴 Unsupported | `SpeedControl:command.attackspeed` |
| `/speed elytra <mult> [player]` | — | Rejected: Pumpkin has no elytra glide-speed lever | 🔴 Unsupported | `SpeedControl:command.elytraspeed` |

---

## ⚙️ Configuration

On first run, SpeedControl creates its data folder (`plugins/SpeedControl`) and generates `config.json` plus `schema.json`.

### `config.json`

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

Version 1/2 configurations are migrated automatically. Caps must be finite and within `0.0 < cap <= 100.0`; invalid configuration falls back to safe defaults with a clear log message.

`walk_fov_effect` is a toggle for the client's walking FOV effect. `false` (default) cancels the plugin's own FOV distortion while keeping real movement speed. `true` keeps the vanilla speed-relative FOV change `(multiplier + 1) / 2`. Use `/speed reload` to apply the change to online players.

`mining_reference_speed` is the fallback default (`8.0`, diamond-pickaxe baseline) used before the first block dig and for validation limits. On each dig start, SpeedControl recalibrates the additive `MINING_EFFICIENCY` bonus against the actual base mining speed so correct tools get the configured multiplier. Bare hands and non-harvest tools are unaffected because Pumpkin only applies `MINING_EFFICIENCY` when base tool speed is above `1.0`; mining also cannot be slowed below `1.0x` because the attribute is additive.

Persistent data in `saved_speeds.json` stores optional multipliers per player UUID. Missing fields from older files deserialize as "no override."

---

## 🧩 Compatibility

<!-- BEGIN GENERATED: compatibility -->
- **Plugin API:** `pumpkin-plugin-api 0.3.0+26.4-26.70`
- **Build target:** `wasm32-wasip3`
- **Rust toolchain:** `1.100.1` (edition `2024`)
- **Verified host:** Pumpkin `0.3.1+26.4.1-26.70` (Minecraft `26.4.1` Java / `1.26.70` Bedrock)
<!-- END GENERATED: compatibility -->

---

## 📄 Licensing

SpeedControl is dual-licensed under both the **MIT License** and the **Apache License (Version 2.0)**. This guarantees maximum compliance and protection for corporate networks while remaining completely open-source friendly.
