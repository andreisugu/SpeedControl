# SpeedControl Plugin Workflow & Debugging Guide

This guide documents the development, compilation, and troubleshooting workflow for the `SpeedControl` WebAssembly plugin, designed to prevent future configuration and WASI permission headaches.

---

## 1. Compilation & Deployment

A unified build and deployment script `build.ps1` is provided in the project root to automate cleaning, compiling, deploying, and pre-approving permissions.

### Prerequisites
<!-- BEGIN GENERATED: toolchain -->
Ensure the pinned Rust toolchain (`1.100.1`), `rustfmt`, `clippy`, and target `wasm32-wasip3` are installed:
```bash
rustup toolchain install 1.100.1 --profile minimal --component rustfmt --component clippy
rustup target add wasm32-wasip3 --toolchain 1.100.1
```
<!-- END GENERATED: toolchain -->

<!-- BEGIN GENERATED: pins -->
> **Current pins:** Rust `1.100.1` · target `wasm32-wasip3` · plugin API `0.3.0+26.4-26.70` · verified Pumpkin host `0.3.1+26.4.1-26.70` (Minecraft `26.4.1` Java / `1.26.70` Bedrock).
<!-- END GENERATED: pins -->

> **Important:** SpeedControl targets the pinned WASI preview 3 target above. Components built for `wasm32-wasip2` with current Rust toolchains import newer `wasi:io/poll@0.2.x` versions than Pumpkin 0.3.x's Wasmtime linker provides, causing `Plugin was built against a different iteration of the API` errors at startup. `scripts/smoke-test.sh` verifies the built WASM against the real pinned Pumpkin release above.

### Standard Build & Deploy (Release)
To compile a release build, deploy it to the Minecraft server's plugins directory, and pre-approve permissions:
```powershell
.\build.ps1
```

### Clean & Deploy (Release)
If you want to clear old build caches and remove redundant/messy target folders (like `target_build`, `build_check`, etc.):
```powershell
.\build.ps1 -Clean
```

### Dev / Debug Build & Deploy
To compile a debug build for faster compilation during development:
```powershell
.\build.ps1 -Dev
```

### Custom Deploy Directory
To deploy to a server in a different path:
```powershell
.\build.ps1 -DeployDir "D:\MinecraftServers\PumpkinServer\plugins"
```

---

## 2. WASI Directory Permissions (Crucial)

WebAssembly plugins run in a sandboxed guest environment. Filesystem operations will fail silently or throw `Operation not permitted (os error 63)` (`ENOTCAPABLE`) unless the appropriate WASI capabilities are requested and approved.

### Metadata Request
In `src/lib.rs`, the plugin metadata MUST request the scoped filesystem permissions:
```rust
fn metadata(&self) -> PluginMetadata {
    PluginMetadata {
        name: "SpeedControl".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        ...
        permissions: vec![
            "fs.read.data".into(),
            "fs.write.data".into(),
        ],
    }
}
```

### Pre-approving Permissions (Pumpkin 0.3.1+)

Pumpkin 0.3.1 replaced the legacy `plugins/permission_cache.json` format with per-binary hash-keyed cache files and explicit permission allow-lists. To bypass the interactive console prompt, add the permissions to `pumpkin.toml`:

```toml
[plugins.overrides.SpeedControl]
allowed_permissions = ["fs.read.data", "fs.write.data"]
```

Pumpkin will also save approvals under `plugins/permission_cache/loaded/<sha256>.json` when answered interactively. The legacy `plugins/permission_cache.json` (`{"entries": {...}}`) is only used by older Pumpkin versions (<= 0.3.0). `build.sh`/`build.ps1` now write the 0.3.1+ cache entry and update the legacy file if present.

---

## 3. Critical Windows & WASI Gotchas

### ⚠️ Gotcha A: Windows Backslash Path Separation in WASI Preopens
- **Problem**: On Windows hosts, `context.get_data_folder()` returns a path with backslashes (e.g., `"plugins\SpeedControl"`).
- **WASI Path Matching**: Wasmtime matches the guest's path prefix *exactly* against the preopened directory string. In the WASM guest's Unix-like environment, backslashes (`\`) are treated as normal characters, not separators.
- **Gotcha**: If you normalize the path string in the guest to use forward slashes (e.g. `"plugins/SpeedControl"`), it will **fail to prefix-match** the preopened directory `"plugins\SpeedControl"`, resulting in `No such file or directory (os error 44)` or `ENOTCAPABLE`.
- **Solution**: Keep the raw, un-normalized path returned by `get_data_folder()` as-is. Formatting paths as `format!("{}/config.json", self.data_folder)` is safe because the prefix matches `"plugins\SpeedControl"`, and the trailing slash is correctly matched by the OS after stripping the preopen prefix.

### ⚠️ Gotcha B: Byte Order Mark (BOM) in Config Files
- **Problem**: Writing/updating permission cache JSON files or `pumpkin.toml` using PowerShell commands (e.g., `Out-File` or `>`) can inject a UTF-8 BOM.
- **Gotcha**: The Pumpkin server's JSON/TOML deserializers do not ignore BOM characters, leading to silent deserialization errors and forcing the server to ignore the cache or config and prompt for permissions.
- **Solution**: Ensure files are saved as standard UTF-8 (without BOM). Let the server auto-save them on first approval, or use scripts that write raw UTF-8 bytes.

---

## 4. Release Publishing

Pushing a `v*` tag runs the release job in `.github/workflows/ci.yml`:

1. Builds the plugin for the pinned WASM target and runs the real Pumpkin host smoke test.
2. Generates release notes from commits since the previous tag and a Market metadata file from `MARKETPLACE.md` (stripping the maintainer-only callout).
3. Uploads `SpeedControl.wasm` and `permission_cache.json` to the GitHub release.
4. Publishes the WASM, version, and release notes to Pumpkin Market listing `8Rpj0azr` via the pinned `damienmillet/pumpkinmc-market-action` action, then syncs the en-US listing description from `MARKETPLACE.md`.
   - Requires the repository Actions secret `PUMPKIN_MARKET_TOKEN` (the release-scoped token from `~/.config/chaonius/pumpkin-market-release.token`).
   - The action is idempotent: retrying a release run skips an already-published version.

The release pipeline uses `plugins:read`, `plugins:update`, and `plugins:versions:upload` on the release key; the read-only and community tokens are not used by CI.

---

## 5. Useful Server Management Commands

When the server is running, administrators can manage plugins using the following subcommands:

- **Unload Plugin**: `/plugin unload SpeedControl`
- **Load Plugin**: `/plugin load SpeedControl.wasm`
- **Enable Hot-Reload**: `/plugin hotreload enable` *(monitors the plugins folder and automatically reloads the WASM when modified)*
- **List Loaded Plugins**: `/plugin list`
- **Reload SpeedConfig manually**: `/speed reload` *(re-reads `config.json` inside the plugin's data folder on the fly)*
