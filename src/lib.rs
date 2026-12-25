#![allow(non_snake_case)]

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

pub mod attribute;
pub mod commands;
pub mod config;
pub mod errors;
pub mod events;
pub mod persistence;
pub mod speed_type;

use config::PluginConfig;
use errors::SpeedControlError;
use persistence::{JsonPlayerSpeedStore, PlayerSpeedData, SpeedStore};
use pumpkin_plugin_api::events::{
    BlockDamageEvent, EntityDismountEvent, EntityMountEvent, EventPriority, PlayerJoinEvent,
    PlayerLeaveEvent,
};
use pumpkin_plugin_api::permission::{Permission, PermissionDefault, PermissionLevel};
use pumpkin_plugin_api::{
    Context, Plugin, PluginMetadata,
    command_wit::{ArgumentType, Command, CommandNode},
};

pub struct PluginState {
    pub data_folder: String,
    pub config: PluginConfig,
    pub player_speeds: HashMap<String, PlayerSpeedData>,
    pub store: Option<JsonPlayerSpeedStore>,
}

impl PluginState {
    fn new() -> Self {
        Self {
            data_folder: String::new(),
            config: PluginConfig::default(),
            player_speeds: HashMap::new(),
            store: None,
        }
    }

    fn init(&mut self, data_folder: String) {
        self.data_folder = data_folder;
        if let Err(err) = std::fs::create_dir_all(&self.data_folder) {
            tracing::error!(
                "Failed to create data folder '{}': {}",
                self.data_folder,
                err
            );
        }

        // Initialize config
        self.config = PluginConfig::load(&self.data_folder);

        // Generate config JSON Schema (schema.json) for boundary enforcement
        let schema = schemars::schema_for!(PluginConfig);
        let schema_path = format!("{}/schema.json", self.data_folder);
        match serde_json::to_string_pretty(&schema) {
            Ok(schema_json) => {
                if let Err(err) = std::fs::write(&schema_path, schema_json) {
                    tracing::error!("Failed to save config schema.json: {}", err);
                } else {
                    tracing::info!(
                        "Enforced boundary schema: saved config JSON Schema at '{}'",
                        schema_path
                    );
                }
            }
            Err(err) => {
                tracing::error!("Failed to serialize config JSON Schema: {}", err);
            }
        }

        // Initialize store and load speeds
        let store = JsonPlayerSpeedStore::new(self.data_folder.clone());
        match store.load_speeds() {
            Ok(speeds) => {
                self.player_speeds = speeds;
            }
            Err(err) => {
                tracing::error!(
                    "Failed to load persistent player speeds: {}. Using clean session database.",
                    err
                );
                self.player_speeds = HashMap::new();
            }
        }
        self.store = Some(store);
    }

    pub fn reload_config(&mut self) {
        self.config = PluginConfig::load(&self.data_folder);
    }

    pub fn save_speeds(&self) -> Result<(), SpeedControlError> {
        if let Some(ref store) = self.store {
            store.save_speeds(&self.player_speeds)
        } else {
            Ok(())
        }
    }
}

pub static STATE: LazyLock<Mutex<PluginState>> = LazyLock::new(|| Mutex::new(PluginState::new()));

struct SpeedPlugin;

impl Plugin for SpeedPlugin {
    fn new() -> Self {
        SpeedPlugin
    }

    fn metadata(&self) -> PluginMetadata {
        PluginMetadata {
            name: "SpeedControl".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            authors: vec!["Developer".into()],
            description: "Controls walking, flying, and other speeds with persistence, caps, and diagnostics.".into(),
            dependencies: Vec::new(),
            permissions: vec![
                "fs.read.data".into(),
                "fs.write.data".into(),
            ],
        }
    }

    async fn on_load(&self, context: Context) -> pumpkin_plugin_api::Result<()> {
        let folder = context.get_data_folder();
        tracing::info!("SpeedControl Plugin loading... Data folder: '{}'", folder);

        #[cfg(feature = "development-logs")]
        tracing::debug!("Development Logs feature enabled. Debug traces active.");

        // Initialize state with data folder
        {
            let mut state = STATE.lock().unwrap();
            state.init(folder);
        }

        // Register player join handler
        let _ = context.register_event_handler::<PlayerJoinEvent, _>(
            events::PlayerJoinHandler,
            EventPriority::Normal,
            false,
        );

        // Recalibrate the additive mining bonus for the exact held tool/block on each dig start
        let _ = context.register_event_handler::<BlockDamageEvent, _>(
            events::BlockDamageHandler,
            EventPriority::Normal,
            true,
        );

        // Register mount lifecycle handlers so living mounts keep the stored modifier
        let _ = context.register_event_handler::<EntityMountEvent, _>(
            events::MountHandler,
            EventPriority::Normal,
            false,
        );
        let _ = context.register_event_handler::<EntityDismountEvent, _>(
            events::DismountHandler,
            EventPriority::Normal,
            false,
        );
        let _ = context.register_event_handler::<PlayerLeaveEvent, _>(
            events::PlayerLeaveHandler,
            EventPriority::Normal,
            false,
        );

        // 1. Register Permissions
        let permissions = vec![
            ("SpeedControl:command.speed", "Allows modifying game speeds"),
            ("SpeedControl:command.flyspeed", "Allows setting fly speed"),
            (
                "SpeedControl:command.walkspeed",
                "Allows setting walk speed",
            ),
            (
                "SpeedControl:command.elytraspeed",
                "Allows setting elytra speed",
            ),
            (
                "SpeedControl:command.swimspeed",
                "Allows setting swim speed",
            ),
            (
                "SpeedControl:command.attackspeed",
                "Allows setting combat attack speed",
            ),
            (
                "SpeedControl:command.sneakspeed",
                "Allows setting sneak speed",
            ),
            (
                "SpeedControl:command.mountspeed",
                "Allows setting mount speed",
            ),
            (
                "SpeedControl:command.miningspeed",
                "Allows setting mining speed",
            ),
            (
                "SpeedControl:command.reload",
                "Allows reloading configuration values",
            ),
        ];

        for (node, desc) in permissions {
            context.register_permission(&Permission {
                node: node.to_string(),
                description: desc.to_string(),
                default: PermissionDefault::Op(PermissionLevel::Two),
                children: Vec::new(),
            })?;
        }

        // 2. Build and Register Command Trees
        use commands::{ClearExecutor, InfoExecutor, ReloadExecutor, SpeedExecutor};
        use speed_type::SpeedType;

        // Unified /speed Command
        let mut speed_cmd = Command::new(
            &["speed".to_string(), "spd".to_string()],
            "Modify various speed multipliers",
        );

        let types = vec![
            ("fly", SpeedType::Fly),
            ("walk", SpeedType::Walk),
            ("elytra", SpeedType::Elytra),
            ("swim", SpeedType::Swim),
            ("attack", SpeedType::Attack),
            ("sneak", SpeedType::Sneak),
            ("mount", SpeedType::Mount),
            ("mining", SpeedType::Mining),
        ];

        for (literal_name, speed_type) in types {
            let type_node = CommandNode::literal(literal_name);

            // /speed <type> reset
            let reset_node = CommandNode::literal("reset").execute(SpeedExecutor {
                speed_type,
                has_target: false,
                is_reset: true,
            });

            // /speed <type> reset <target>
            let reset_target_node = CommandNode::argument("target", &ArgumentType::Players)
                .execute(SpeedExecutor {
                    speed_type,
                    has_target: true,
                    is_reset: true,
                });
            let reset_node = reset_node.then(reset_target_node);

            // /speed <type> <multiplier>
            let mult_node =
                CommandNode::argument("multiplier", &ArgumentType::Float((Some(0.0), Some(100.0))))
                    .execute(SpeedExecutor {
                        speed_type,
                        has_target: false,
                        is_reset: false,
                    });

            // /speed <type> <multiplier> <target>
            let mult_target_node =
                CommandNode::argument("target", &ArgumentType::Players).execute(SpeedExecutor {
                    speed_type,
                    has_target: true,
                    is_reset: false,
                });
            let mult_node = mult_node.then(mult_target_node);

            let type_node = type_node.then(reset_node).then(mult_node);
            speed_cmd = speed_cmd.then(type_node);
        }

        // /speed info
        let info_node = CommandNode::literal("info").execute(InfoExecutor { has_target: false });
        // /speed info <target>
        let info_target_node = CommandNode::argument("target", &ArgumentType::Players)
            .execute(InfoExecutor { has_target: true });
        let info_node = info_node.then(info_target_node);
        speed_cmd = speed_cmd.then(info_node);

        // /speed clear
        let clear_node = CommandNode::literal("clear").execute(ClearExecutor { has_target: false });
        // /speed clear <target>
        let clear_target_node = CommandNode::argument("target", &ArgumentType::Players)
            .execute(ClearExecutor { has_target: true });
        let clear_node = clear_node.then(clear_target_node);
        speed_cmd = speed_cmd.then(clear_node);

        // /speed reload
        let reload_node = CommandNode::literal("reload").execute(ReloadExecutor);
        speed_cmd = speed_cmd.then(reload_node);

        #[cfg(feature = "extras")]
        {
            let experimental_node =
                CommandNode::literal("experimental").execute(commands::ExperimentalExecutor);
            speed_cmd = speed_cmd.then(experimental_node);
        }

        context
            .register_command(speed_cmd, "SpeedControl:command.speed".to_string())
            .await;

        // Fly Speed Command (Legacy / Alias support)
        let fly_legacy = Command::new(
            &["flyspeed".to_string(), "fs".to_string()],
            "Set flight speed multiplier",
        );
        let fly_reset = CommandNode::literal("reset").execute(SpeedExecutor {
            speed_type: SpeedType::Fly,
            has_target: false,
            is_reset: true,
        });
        let fly_reset_target =
            CommandNode::argument("target", &ArgumentType::Players).execute(SpeedExecutor {
                speed_type: SpeedType::Fly,
                has_target: true,
                is_reset: true,
            });
        let fly_reset = fly_reset.then(fly_reset_target);

        let fly_mult =
            CommandNode::argument("multiplier", &ArgumentType::Float((Some(0.0), Some(100.0))))
                .execute(SpeedExecutor {
                    speed_type: SpeedType::Fly,
                    has_target: false,
                    is_reset: false,
                });
        let fly_mult_target =
            CommandNode::argument("target", &ArgumentType::Players).execute(SpeedExecutor {
                speed_type: SpeedType::Fly,
                has_target: true,
                is_reset: false,
            });
        let fly_mult = fly_mult.then(fly_mult_target);
        let fly_legacy = fly_legacy.then(fly_reset).then(fly_mult);
        context
            .register_command(fly_legacy, "SpeedControl:command.flyspeed".to_string())
            .await;

        // Walk Speed Command (Legacy / Alias support)
        let walk_legacy = Command::new(
            &["walkspeed".to_string(), "ws".to_string()],
            "Set walking speed multiplier",
        );
        let walk_reset = CommandNode::literal("reset").execute(SpeedExecutor {
            speed_type: SpeedType::Walk,
            has_target: false,
            is_reset: true,
        });
        let walk_reset_target =
            CommandNode::argument("target", &ArgumentType::Players).execute(SpeedExecutor {
                speed_type: SpeedType::Walk,
                has_target: true,
                is_reset: true,
            });
        let walk_reset = walk_reset.then(walk_reset_target);

        let walk_mult =
            CommandNode::argument("multiplier", &ArgumentType::Float((Some(0.0), Some(100.0))))
                .execute(SpeedExecutor {
                    speed_type: SpeedType::Walk,
                    has_target: false,
                    is_reset: false,
                });
        let walk_mult_target =
            CommandNode::argument("target", &ArgumentType::Players).execute(SpeedExecutor {
                speed_type: SpeedType::Walk,
                has_target: true,
                is_reset: false,
            });
        let walk_mult = walk_mult.then(walk_mult_target);
        let walk_legacy = walk_legacy.then(walk_reset).then(walk_mult);
        context
            .register_command(walk_legacy, "SpeedControl:command.walkspeed".to_string())
            .await;

        Ok(())
    }

    async fn on_unload(&self, _context: Context) -> pumpkin_plugin_api::Result<()> {
        tracing::info!("SpeedControl Plugin unloaded.");
        Ok(())
    }
}

pumpkin_plugin_api::register_plugin!(SpeedPlugin);
