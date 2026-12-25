use pumpkin_plugin_api::{
    Player, Server, TextComponent,
    command_wit::{Arg, CommandError, CommandSender, ConsumedArgs, Number},
    commands::CommandHandler,
    common::NamedColor,
};

use crate::STATE;
use crate::attribute::{self, MountStatus};
use crate::persistence::uuid_key_from_parts;
use crate::speed_type::{PLAYER_BASE_WALK_SPEED, SpeedType};

fn unsupported_type_error(speed_type: SpeedType) -> CommandError {
    CommandError::CommandFailed(TextComponent::text(&format!(
        "Pumpkin's plugin API does not support {} speed modifiers yet.",
        speed_type.name()
    )))
}

fn resolve_targets(
    sender: &CommandSender,
    args: &ConsumedArgs,
    has_target: bool,
) -> Result<Vec<Player>, CommandError> {
    let targets = if has_target {
        match args.get_value("target") {
            Arg::Players(players) => players,
            _ => {
                return Err(CommandError::CommandFailed(TextComponent::text(
                    "Invalid target argument!",
                )));
            }
        }
    } else if let Some(player) = sender.as_player() {
        vec![player]
    } else {
        return Err(CommandError::CommandFailed(TextComponent::text(
            "This command must be executed by a player, or target player(s) must be specified.",
        )));
    };

    if targets.is_empty() {
        return Err(CommandError::CommandFailed(TextComponent::text(
            "No target players found (players are offline or selection is empty).",
        )));
    }

    Ok(targets)
}

fn notification_label(speed_type: SpeedType) -> &'static str {
    match speed_type {
        SpeedType::Fly => "flight",
        SpeedType::Walk => "walking",
        SpeedType::Swim => "swimming",
        SpeedType::Sneak => "sneaking",
        SpeedType::Mount => "mount",
        SpeedType::Mining => "mining",
        SpeedType::Elytra => "elytra glide",
        SpeedType::Attack => "attack cooldown",
    }
}

fn send_target_notification(
    sender: &CommandSender,
    player: &Player,
    speed_type: SpeedType,
    multiplier: f32,
) {
    if sender.get_name() != player.get_name() {
        let target_msg = TextComponent::text(&format!(
            "Your {} speed multiplier has been set to: {}",
            notification_label(speed_type),
            multiplier
        ))
        .color_named(NamedColor::Green);
        player.send_system_message(target_msg, false);
    }
}

pub struct SpeedExecutor {
    pub speed_type: SpeedType,
    pub has_target: bool,
    pub is_reset: bool,
}

impl CommandHandler for SpeedExecutor {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        // 0. Check permission
        if !sender
            .has_permission(self.speed_type.permission_node().to_string())
            .await
        {
            return Err(CommandError::PermissionDenied);
        }

        // 1. Validate speed support upfront
        if !self.speed_type.is_supported() {
            return Err(unsupported_type_error(self.speed_type));
        }

        // 2. Determine the multiplier value
        let multiplier: f32 = if self.is_reset {
            1.0
        } else {
            let arg = args.get_value("multiplier");
            match arg {
                Arg::Num(Ok(Number::Float32(val))) => val,
                Arg::Num(Ok(Number::Float64(val))) => val as f32,
                _ => {
                    let err_msg =
                        TextComponent::text("Invalid multiplier number! Use decimals like 1.5");
                    return Err(CommandError::CommandFailed(err_msg));
                }
            }
        };

        #[cfg(feature = "development-logs")]
        tracing::debug!(
            "SpeedExecutor execution context: speed_type={:?}, multiplier={}, has_target={}, is_reset={}",
            self.speed_type,
            multiplier,
            self.has_target,
            self.is_reset
        );

        let (cap, mining_reference_speed, walk_fov_effect) = {
            let state = STATE.lock().unwrap();
            (
                state.config.max_multiplier(self.speed_type),
                state.config.mining_reference_speed,
                state.config.walk_fov_effect,
            )
        };
        let Some(cap) = cap else {
            return Err(unsupported_type_error(self.speed_type));
        };

        // 3. Enforce representable ranges and configured caps
        if let Err(reason) = self
            .speed_type
            .validate_multiplier(multiplier, mining_reference_speed)
        {
            return Err(CommandError::CommandFailed(TextComponent::text(&reason)));
        }
        if multiplier > cap {
            tracing::warn!(
                multiplier,
                limit = cap,
                speed_type = self.speed_type.name(),
                "Multiplier exceeds config speed limit"
            );
            let err = TextComponent::text(&format!(
                "Multiplier exceeds the server cap of {}x for {} speed.",
                cap,
                self.speed_type.name()
            ));
            return Err(CommandError::CommandFailed(err));
        }

        // 4. Resolve target player(s)
        let targets = resolve_targets(&sender, &args, self.has_target)?;

        // Mount speed only exists on living vehicles; fail before changing any target.
        if self.speed_type == SpeedType::Mount && !self.is_reset {
            for player in &targets {
                if matches!(attribute::current_mount(player), MountStatus::Unsupported) {
                    let msg = TextComponent::text(&format!(
                        "{} is riding a non-living mount (boat or minecart); mount speed only supports living mounts such as horses, pigs, striders, and camels.",
                        player.get_name()
                    ));
                    return Err(CommandError::CommandFailed(msg));
                }
            }
        }

        // Lock state to save changes to persistence db
        let mut state = STATE.lock().unwrap();

        // 5. Apply the modifications to the targets
        for player in &targets {
            let id = player.get_id();
            let uuid_str = uuid_key_from_parts(id.high, id.low);
            let saved_value = if self.is_reset {
                None
            } else {
                Some(multiplier)
            };
            state
                .player_speeds
                .entry(uuid_str.clone())
                .or_default()
                .set_multiplier(self.speed_type, saved_value);

            match self.speed_type {
                SpeedType::Fly => {
                    let mut abilities = player.get_abilities();
                    abilities.fly_speed = 0.05 * multiplier;
                    player.set_abilities(abilities);

                    tracing::info!(
                        player_name = player.get_name(),
                        player_uuid = %uuid_str,
                        multiplier,
                        "Set player flying speed"
                    );

                    let sender_msg = TextComponent::text(&format!(
                        "Flight speed multiplier for {} set to: {} (raw speed: {})",
                        player.get_name(),
                        multiplier,
                        abilities.fly_speed
                    ))
                    .color_named(NamedColor::Green);
                    sender.send_message(sender_msg);
                    send_target_notification(&sender, player, self.speed_type, multiplier);
                }
                SpeedType::Walk | SpeedType::Swim | SpeedType::Sneak | SpeedType::Mining => {
                    let applied = if self.is_reset {
                        attribute::clear_player(player, self.speed_type)
                    } else {
                        attribute::apply_player(
                            player,
                            self.speed_type,
                            multiplier,
                            mining_reference_speed,
                        )
                    };
                    if !applied {
                        tracing::warn!(
                            player_name = player.get_name(),
                            player_uuid = %uuid_str,
                            speed_type = self.speed_type.name(),
                            "Player has no living-entity attribute handle; modifier was not applied"
                        );
                    } else if self.speed_type == SpeedType::Walk {
                        attribute::apply_walk_fov(player, multiplier, walk_fov_effect);
                    }

                    let raw = attribute::player_values(player, self.speed_type)
                        .map_or(0.0, |(value, _)| value);
                    let label = match self.speed_type {
                        SpeedType::Walk => "Walking",
                        SpeedType::Swim => "Swimming",
                        SpeedType::Sneak => "Sneaking",
                        SpeedType::Mining => "Mining",
                        _ => unreachable!("attribute branch only handles attribute-backed types"),
                    };
                    let detail = match self.speed_type {
                        SpeedType::Walk => format!("movement speed: {raw:.4}"),
                        SpeedType::Swim => format!("water efficiency: {raw:.2}"),
                        SpeedType::Sneak => format!("sneaking speed: {raw:.4}"),
                        SpeedType::Mining => format!(
                            "efficiency bonus: +{raw:.2} (tools only; recalibrated per block)"
                        ),
                        _ => unreachable!("attribute branch only handles attribute-backed types"),
                    };

                    tracing::info!(
                        player_name = player.get_name(),
                        player_uuid = %uuid_str,
                        multiplier,
                        speed_type = self.speed_type.name(),
                        raw_value = raw,
                        "Set player attribute speed modifier"
                    );

                    let sender_msg = TextComponent::text(&format!(
                        "{label} speed multiplier for {} set to: {multiplier} ({detail})",
                        player.get_name()
                    ))
                    .color_named(NamedColor::Green);
                    sender.send_message(sender_msg);
                    send_target_notification(&sender, player, self.speed_type, multiplier);
                }
                SpeedType::Mount => {
                    if self.is_reset {
                        attribute::clear_current_mount(player);
                    } else {
                        match attribute::current_mount(player) {
                            MountStatus::Living(living) => {
                                attribute::apply_living(
                                    &living,
                                    SpeedType::Mount,
                                    multiplier,
                                    mining_reference_speed,
                                );
                            }
                            MountStatus::None => {}
                            MountStatus::Unsupported => {
                                tracing::warn!(
                                    player_name = player.get_name(),
                                    player_uuid = %uuid_str,
                                    "Mount modifier skipped for non-living vehicle"
                                );
                            }
                        }
                    }

                    tracing::info!(
                        player_name = player.get_name(),
                        player_uuid = %uuid_str,
                        multiplier,
                        "Set player mount speed preference"
                    );

                    let sender_msg = TextComponent::text(&format!(
                        "Mount speed multiplier for {} set to: {multiplier}",
                        player.get_name()
                    ))
                    .color_named(NamedColor::Green);
                    sender.send_message(sender_msg);
                    send_target_notification(&sender, player, self.speed_type, multiplier);
                }
                SpeedType::Attack | SpeedType::Elytra => unreachable!("unsupported types rejected"),
            }
        }

        // Save DB file
        if let Err(err) = state.save_speeds() {
            tracing::error!(
                error = %err,
                "Failed to save speed adjustments to disk"
            );
            return Err(CommandError::CommandFailed(TextComponent::text(
                "Internal error: speed saved successfully in memory but failed to write to disk.",
            )));
        }

        Ok(targets.len() as i32)
    }
}

pub struct InfoExecutor {
    pub has_target: bool,
}

impl InfoExecutor {
    fn send_line(sender: &CommandSender, label: &str, detail: &str) {
        let msg =
            TextComponent::text(&format!("  {label}: {detail}")).color_named(NamedColor::Yellow);
        sender.send_message(msg);
    }
}

impl CommandHandler for InfoExecutor {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let targets = resolve_targets(&sender, &args, self.has_target)?;
        let walk_fov_effect = STATE.lock().unwrap().config.walk_fov_effect;

        for player in &targets {
            let abilities = player.get_abilities();
            let fly_mult = abilities.fly_speed / 0.05;

            let header =
                TextComponent::text(&format!("--- Speed status for {} ---", player.get_name()))
                    .color_named(NamedColor::Gold);
            sender.send_message(header);

            Self::send_line(
                &sender,
                "Flight Speed",
                &format!("{fly_mult:.2}x (raw: {:.4})", abilities.fly_speed),
            );

            match attribute::player_values(player, SpeedType::Walk) {
                Some((value, base)) => {
                    let multiplier = if base > 0.0 { value / base } else { 1.0 };
                    Self::send_line(
                        &sender,
                        "Walking Speed",
                        &format!("{multiplier:.2}x (raw: {value:.4})"),
                    );
                }
                None => Self::send_line(&sender, "Walking Speed", "unavailable"),
            }
            Self::send_line(
                &sender,
                "Walk FOV Effect",
                if walk_fov_effect {
                    "enabled (speed-relative)"
                } else {
                    "disabled"
                },
            );

            match attribute::player_values(player, SpeedType::Swim) {
                Some((efficiency, _)) => {
                    let approx = 1.0 + efficiency * 0.5;
                    Self::send_line(
                        &sender,
                        "Swimming Efficiency",
                        &format!(
                            "{efficiency:.2} (~{approx:.2}x; range 1.0x-1.5x, raw: {efficiency:.4})"
                        ),
                    );
                }
                None => Self::send_line(&sender, "Swimming Efficiency", "unavailable"),
            }

            match attribute::player_values(player, SpeedType::Sneak) {
                Some((value, base)) => {
                    let multiplier = if base > 0.0 { value / base } else { 1.0 };
                    Self::send_line(
                        &sender,
                        "Sneaking Speed",
                        &format!("{multiplier:.2}x (raw: {value:.4})"),
                    );
                }
                None => Self::send_line(&sender, "Sneaking Speed", "unavailable"),
            }

            match attribute::player_values(player, SpeedType::Mining) {
                Some((efficiency, _)) => Self::send_line(
                    &sender,
                    "Mining Efficiency",
                    &format!("+{efficiency:.2} tool speed (tools only; recalibrated per block)"),
                ),
                None => Self::send_line(&sender, "Mining Efficiency", "unavailable"),
            }

            match attribute::current_mount(player) {
                MountStatus::None => {
                    Self::send_line(&sender, "Mount Speed", "not riding");
                }
                MountStatus::Unsupported => {
                    Self::send_line(
                        &sender,
                        "Mount Speed",
                        "unsupported non-living mount (boat/minecart)",
                    );
                }
                MountStatus::Living(living) => {
                    match attribute::living_values(&living, SpeedType::Mount) {
                        Some((value, base)) if base > 0.0 => {
                            let multiplier = value / base;
                            Self::send_line(
                                &sender,
                                "Mount Speed",
                                &format!("{multiplier:.2}x (raw: {value:.4})"),
                            );
                        }
                        Some((value, _)) => {
                            Self::send_line(&sender, "Mount Speed", &format!("raw: {value:.4}"));
                        }
                        None => Self::send_line(&sender, "Mount Speed", "unavailable"),
                    }
                }
            }
        }

        Ok(targets.len() as i32)
    }
}

pub struct ClearExecutor {
    pub has_target: bool,
}

impl CommandHandler for ClearExecutor {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let targets = resolve_targets(&sender, &args, self.has_target)?;
        let mut state = STATE.lock().unwrap();

        for player in &targets {
            let id = player.get_id();
            let uuid_str = uuid_key_from_parts(id.high, id.low);

            // Clear persistence
            state.player_speeds.remove(&uuid_str);

            // Reset flight abilities and restore the default client-facing walk/FOV
            // ability; walking movement itself is backed by an attribute.
            let mut abilities = player.get_abilities();
            abilities.fly_speed = 0.05;
            abilities.walk_speed = PLAYER_BASE_WALK_SPEED;
            player.set_abilities(abilities);
            for speed_type in [
                SpeedType::Walk,
                SpeedType::Swim,
                SpeedType::Sneak,
                SpeedType::Mining,
            ] {
                attribute::clear_player(player, speed_type);
            }
            attribute::clear_current_mount(player);

            tracing::info!(
                player_name = player.get_name(),
                player_uuid = %uuid_str,
                "Cleared player speed modifiers"
            );

            // Notify
            let sender_msg = TextComponent::text(&format!(
                "Cleared all speed modifiers for {}",
                player.get_name()
            ))
            .color_named(NamedColor::Green);
            sender.send_message(sender_msg);

            if sender.get_name() != player.get_name() {
                let target_msg = TextComponent::text(
                    "Your speed modifiers have been cleared and reset to defaults.",
                )
                .color_named(NamedColor::Green);
                player.send_system_message(target_msg, false);
            }
        }

        if let Err(err) = state.save_speeds() {
            tracing::error!(
                error = %err,
                "Failed to write persistence file during clear speed operation"
            );
            return Err(CommandError::CommandFailed(TextComponent::text(
                "Internal error: cleared speeds in memory, but failed to write changes to disk.",
            )));
        }

        Ok(targets.len() as i32)
    }
}

pub struct ReloadExecutor;

impl CommandHandler for ReloadExecutor {
    async fn handle(
        &self,
        sender: CommandSender,
        server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        if !sender
            .has_permission("SpeedControl:command.reload".to_string())
            .await
        {
            return Err(CommandError::PermissionDenied);
        }

        let walk_fov_effect = {
            let mut state = STATE.lock().unwrap();
            state.reload_config();
            state.config.walk_fov_effect
        };

        // Re-apply the walk FOV preference to online players immediately.
        for player in server.get_all_players() {
            let id = player.get_id();
            let key = uuid_key_from_parts(id.high, id.low);
            let walk_multiplier = {
                let state = STATE.lock().unwrap();
                state
                    .player_speeds
                    .get(&key)
                    .and_then(|entry| entry.walk_multiplier)
            };
            if let Some(walk_multiplier) = walk_multiplier {
                attribute::apply_walk_fov(&player, walk_multiplier, walk_fov_effect);
            }
        }

        tracing::info!("Plugin configuration hot-reloaded by administrator");

        let msg = TextComponent::text("Plugin configuration reloaded successfully.")
            .color_named(NamedColor::Green);
        sender.send_message(msg);

        Ok(1)
    }
}

#[cfg(feature = "extras")]
pub struct ExperimentalExecutor;

#[cfg(feature = "extras")]
impl CommandHandler for ExperimentalExecutor {
    async fn handle(
        &self,
        sender: CommandSender,
        _server: Server,
        _args: ConsumedArgs,
    ) -> Result<i32, CommandError> {
        let msg =
            TextComponent::text("Running in experimental mode! Speed multipliers are augmented.")
                .color_named(NamedColor::LightPurple);
        sender.send_message(msg);
        Ok(1)
    }
}
