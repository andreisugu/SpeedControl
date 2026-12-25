# SpeedControl Plugin Architecture & Design Guide

This document describes the architectural layout, modules, and implementation details of the `SpeedControl` WebAssembly Minecraft plugin, focusing on the application of **SOLID** clean design principles.

---

## 1. Architectural Overview

The plugin is structured as a collection of decoupled, highly focused modules under `src/`. Instead of a monolithic `lib.rs`, tasks like configuration handling, persistence, command parsing, and event handling are separated.

```mermaid
graph TD
    lib[lib.rs Entry Point] --> config[config.rs Configuration]
    lib --> persistence[persistence.rs Persistence]
    lib --> commands[commands.rs Commands]
    lib --> events[events.rs Events]
    commands --> speed_type[speed_type.rs Speed Type Mapping]
    events --> speed_type
    commands --> attribute[attribute.rs Host Attribute Glue]
    events --> attribute
    attribute --> speed_type
    events --> persistence
```

---

## 2. Component Directory

| Module | Responsibility |
| :--- | :--- |
| [lib.rs](src/lib.rs) | Plugin lifecycle coordinator. Registers `/speed`, legacy fly/walk commands, permissions, schema generation, and join/mount/dismount/leave event handlers. |
| [config.rs](src/config.rs) | Versioned configuration (`config.json`, schema version 3): per-type caps, `mining_reference_speed`, `walk_fov_effect`, defaults, validation, schema generation, and v1/v2 migration via serde defaults. |
| [persistence.rs](src/persistence.rs) | Manages player speed persistence. Defines `SpeedStore` and `JsonPlayerSpeedStore`, stable UUID key formatting, and backward-compatible `PlayerSpeedData` fields (`fly`, `walk`, `swim`, `sneak`, `mount`, `mining`) with accessors. |
| [speed_type.rs](src/speed_type.rs) | Pure domain logic: `SpeedType` metadata, supported-vs-unsupported gate, attributes, modifier ids, modifier construction (`MultiplyTotal` delta vs additive mappings), and representability validation. Fully unit tested natively. |
| [attribute.rs](src/attribute.rs) | Host-resource glue: converts `Player`/`Entity` to `LivingEntity`, applies/removes only the plugin's namespaced attribute modifiers, reads live attribute values, and resolves players/vehicles for mount events. Never calls `reset_attribute`/`reset_all_attributes`. |
| [commands.rs](src/commands.rs) | Contains command executors representing `/speed` subcommands and alias commands. Enforces support gate, representability limits, config caps, target resolution, persistence updates, and live diagnostics. |
| [events.rs](src/events.rs) | Subscribes to `PlayerJoinEvent` (reapply saved speeds), `BlockDamageEvent` (recalibrate mining bonus for held tool/block), `EntityMountEvent` (apply mount modifier to living vehicle), `EntityDismountEvent` (remove mount modifier), and `PlayerLeaveEvent` (cleanup mount modifier). |

---

## 3. Speed Modifier Architecture

`SpeedType` owns all pure mapping rules so command and event paths stay thin and testable:

- **Attribute-backed types** (`Walk`, `Swim`, `Sneak`, `Mining`, `Mount`) build an `AttributeModifier` with a stable, lowercase, namespaced id (`speedcontrol:<type>`). The host `add-attribute-modifier` replaces any existing modifier with the same id and syncs the attribute to clients; removal deletes only that id.
- **`Walk`/`Mount`** use `MOVEMENT_SPEED` with `MultiplyTotal` and delta `multiplier - 1.0` so entity base speed is preserved. For `Walk`, the plugin also synchronizes the client-facing `abilities.walk_speed` (FOV denominator): by default it matches `0.1 × multiplier` to cancel the plugin's own FOV distortion; with `walk_fov_effect: true` it stays at `0.1` so the vanilla client FOV scales relative to the speed multiplier.
- **Zero-base attributes** (`SNEAKING_SPEED` is additive on base `0.3`; `WATER_MOVEMENT_EFFICIENCY` and `MINING_EFFICIENCY` have base `0.0`) use `Add` with the documented mapping; multiplication would be a no-op for zero-base attributes.
- **Mining calibration:** On `BlockDamageEvent`, the plugin temporarily removes its `MINING_EFFICIENCY` modifier, measures `Player::get_mining_speed`, divides out ambient multipliers (Haste/Conduit Power, Mining Fatigue, airborne penalty) to recover the base tool speed, and applies `base × (multiplier - 1)`. This makes the multiplier exact across tool tiers and Efficiency enchantments. Bare hands/non-harvest tools remain unaffected because pumpkin-core only adds `MINING_EFFICIENCY` when held-item base speed is `> 1.0`.
- **`Fly`** remains ability-backed (`abilities.fly_speed = 0.05 * multiplier`) because creative flight reads abilities, not the `FLYING_SPEED` attribute.
- **Unsupported types** (`Attack`, `Elytra`) fail fast before target resolution with an explicit error; Pumpkin core currently exposes no effective lever for them.
- **Persistence and lifecycle:** Modifiers are not persisted by the host, so saved multipliers are re-applied on join and on mount. The historical UUID key format `{high:016x}{low:016x}` and legacy JSON shape remain unchanged.

---

## 4. SOLID Clean Code Principles

### Single Responsibility Principle (SRP)
*Each module has exactly one reason to change:*
- **`config.rs`** changes only if you modify how configuration is formatted or saved.
- **`persistence.rs`** changes only if the storage mechanism changes (e.g., from local JSON to SQL or key-value storage).
- **`speed_type.rs`** changes only if a new speed category or mapping is registered.
- **`attribute.rs`** changes only if the host attribute/resource integration changes.
- **`commands.rs`** changes only if command validation rules or user outputs change.
- **`events.rs`** changes only if event lifecycle reactions change.

### Open/Closed Principle (OCP)
*Behavior is open for extension but closed for modification:*
- `SpeedType` maps speed categories to names, attributes, scaling modifications, and permissions. A new speed type is added by extending the enum metadata and wiring its pure modifier/validation rules; the command execution structure stays unchanged.

### Liskov Substitution Principle (LSP)
*Subtypes must be substitutable for their base types:*
- Subcommands are modeled using independent structs (`SpeedExecutor`, `InfoExecutor`, `ClearExecutor`, `ReloadExecutor`). All of them implement the generic `CommandHandler` trait defined by the plugin API. They can be registered and executed interchangeably by the command dispatcher without breaking application behavior.

### Interface Segregation Principle (ISP)
*Clients should not depend on interfaces they do not use:*
- The persistence layer is split: command executors write speed preferences through database mutators, while the join-event handlers read values. Standardizing contracts avoids exposing administrative configuration tools (like migration interfaces) to event listeners.

### Dependency Inversion Principle (DIP)
*Depend on abstractions, not concretions:*
- The command layer does not interact directly with concrete file operations. Instead, database queries are abstracted behind the `SpeedStore` trait:
  ```rust
  pub trait SpeedStore {
      fn load_speeds(&self) -> Result<HashMap<String, PlayerSpeedData>, SpeedControlError>;
      fn save_speeds(&self, speeds: &HashMap<String, PlayerSpeedData>) -> Result<(), SpeedControlError>;
  }
  ```
- By depending on the `SpeedStore` trait instead of concrete JSON disk writes, you can swap `JsonPlayerSpeedStore` with an in-memory fake store (for testing) or a remote database client without changing a single line of execution logic in your commands or events.
