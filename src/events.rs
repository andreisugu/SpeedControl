use pumpkin_plugin_api::common::NamedColor;
use pumpkin_plugin_api::events::{
    BlockDamageEvent, EntityDismountEvent, EntityMountEvent, EventHandler, EventRef,
    PlayerJoinEvent, PlayerLeaveEvent,
};
use pumpkin_plugin_api::{Player, Server, TextComponent};

use crate::STATE;
use crate::attribute::{self, MountStatus};
use crate::persistence::uuid_key_from_parts;
use crate::speed_type::SpeedType;

pub struct PlayerJoinHandler;

impl EventHandler<PlayerJoinEvent> for PlayerJoinHandler {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerJoinEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        let player = &data.player;
        let id = player.get_id();
        let uuid_str = uuid_key_from_parts(id.high, id.low);

        let (saved, mining_reference_speed, walk_fov_effect) = {
            let state = STATE.lock().unwrap();
            (
                state.player_speeds.get(&uuid_str).cloned(),
                state.config.mining_reference_speed,
                state.config.walk_fov_effect,
            )
        };
        let Some(saved) = saved else {
            return;
        };

        let mut reapplied: Vec<&'static str> = Vec::new();

        if let Some(fly_mult) = saved.fly_multiplier {
            let mut abilities = player.get_abilities();
            abilities.fly_speed = 0.05 * fly_mult;
            player.set_abilities(abilities);
            reapplied.push(SpeedType::Fly.name());
        }

        for speed_type in [
            SpeedType::Walk,
            SpeedType::Swim,
            SpeedType::Sneak,
            SpeedType::Mining,
        ] {
            if let Some(multiplier) = saved.multiplier(speed_type)
                && attribute::apply_player(player, speed_type, multiplier, mining_reference_speed)
            {
                reapplied.push(speed_type.name());
            }
        }

        if let Some(walk_mult) = saved.walk_multiplier {
            attribute::apply_walk_fov(player, walk_mult, walk_fov_effect);
        }

        if let Some(mount_mult) = saved.mount_multiplier
            && let MountStatus::Living(living) = attribute::current_mount(player)
        {
            attribute::apply_living(
                &living,
                SpeedType::Mount,
                mount_mult,
                mining_reference_speed,
            );
            reapplied.push(SpeedType::Mount.name());
        }

        if !reapplied.is_empty() {
            tracing::info!(
                player_name = player.get_name(),
                player_uuid = %uuid_str,
                applied = ?reapplied,
                "Reapplied player speed preferences on server join"
            );
        }
    }
}

pub struct BlockDamageHandler;

impl EventHandler<BlockDamageEvent> for BlockDamageHandler {
    async fn handle(&self, _server: Server, event: EventRef<'_, BlockDamageEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        if data.cancelled {
            return;
        }

        let player = data.player;
        let id = player.get_id();
        let key = uuid_key_from_parts(id.high, id.low);
        let multiplier = {
            let state = STATE.lock().unwrap();
            state
                .player_speeds
                .get(&key)
                .and_then(|entry| entry.mining_multiplier)
        };
        let Some(multiplier) = multiplier else {
            return;
        };

        if attribute::recalibrate_mining(&player, data.block_pos, multiplier) {
            tracing::debug!(
                player_name = player.get_name(),
                multiplier,
                "Recalibrated mining efficiency for held tool and block"
            );
        }
    }
}

pub struct MountHandler;

fn mount_preference(player: &Player) -> Option<f32> {
    let id = player.get_id();
    let key = uuid_key_from_parts(id.high, id.low);
    let state = STATE.lock().unwrap();
    state
        .player_speeds
        .get(&key)
        .and_then(|data| data.mount_multiplier)
}

impl EventHandler<EntityMountEvent> for MountHandler {
    async fn handle(&self, server: Server, event: EventRef<'_, EntityMountEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        let Some(player) = attribute::find_player_by_entity_id(&server, data.entity_id) else {
            return;
        };
        let multiplier = mount_preference(&player);
        let Some(vehicle) = attribute::find_entity_by_id(&server, data.mounted_id) else {
            return;
        };

        match vehicle.as_living() {
            Some(living) => {
                if let Some(multiplier) = multiplier {
                    attribute::apply_living(&living, SpeedType::Mount, multiplier, 0.0);
                    tracing::info!(
                        player_name = player.get_name(),
                        multiplier,
                        vehicle_id = data.mounted_id,
                        "Applied mount speed modifier on mount"
                    );
                } else {
                    // Clear any stale modifier left by a previous rider so the new
                    // rider's absence of a preference means vanilla mount speed.
                    attribute::clear_living(&living, SpeedType::Mount);
                }
            }
            None => {
                if multiplier.is_some() {
                    tracing::debug!(
                        player_name = player.get_name(),
                        vehicle_id = data.mounted_id,
                        "Skipped mount speed modifier for non-living vehicle"
                    );
                    let msg = TextComponent::text(
                        "Mount speed only applies to living mounts (horses, pigs, striders, camels); boats and minecarts are unsupported.",
                    )
                    .color_named(NamedColor::Yellow);
                    player.send_system_message(msg, false);
                }
            }
        }
    }
}

pub struct DismountHandler;

impl EventHandler<EntityDismountEvent> for DismountHandler {
    async fn handle(&self, server: Server, event: EventRef<'_, EntityDismountEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        // Idempotent: removes only our own modifier id from a living vehicle.
        attribute::clear_vehicle_modifier(&server, data.dismounted_id);
    }
}

pub struct PlayerLeaveHandler;

impl EventHandler<PlayerLeaveEvent> for PlayerLeaveHandler {
    async fn handle(&self, _server: Server, event: EventRef<'_, PlayerLeaveEvent>) {
        let Ok(data) = event.get() else {
            return;
        };
        // Clean up the mount modifier if the player disconnects while riding.
        attribute::clear_current_mount(&data.player);
    }
}
