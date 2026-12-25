//! Host glue for the real attribute/ability levers exposed by the Pumpkin plugin API.
//!
//! All attribute math lives in [`crate::speed_type`] so it can be unit tested natively;
//! this module only resolves resource handles and applies/removes our own modifiers.

use pumpkin_plugin_api::common::BlockPos;
use pumpkin_plugin_api::host::status_effect::StatusEffectType;
use pumpkin_plugin_api::{Attribute, Entity, LivingEntity, Player, Server};

use crate::speed_type::SpeedType;

/// What a player is currently riding, if anything.
pub enum MountStatus {
    None,
    Living(LivingEntity),
    /// A non-living vehicle such as a boat or minecart (has no attributes).
    Unsupported,
}

/// Adds or replaces our modifier for `speed_type` on a living entity.
/// Returns `false` when the type has no attribute lever (e.g. Fly).
pub fn apply_living(
    living: &LivingEntity,
    speed_type: SpeedType,
    multiplier: f32,
    mining_reference_speed: f32,
) -> bool {
    let Some(attribute) = speed_type.attribute() else {
        return false;
    };
    let Some(modifier) = speed_type.attribute_modifier(multiplier, mining_reference_speed) else {
        return false;
    };
    living.add_attribute_modifier(attribute, &modifier);
    true
}

/// Adds or replaces our modifier for `speed_type` on a player.
pub fn apply_player(
    player: &Player,
    speed_type: SpeedType,
    multiplier: f32,
    mining_reference_speed: f32,
) -> bool {
    let entity = player.as_entity();
    entity
        .as_living()
        .is_some_and(|living| apply_living(&living, speed_type, multiplier, mining_reference_speed))
}

/// Removes only our own modifier id from `speed_type`'s attribute.
/// Never resets the whole attribute, so vanilla/tool/potion modifiers stay intact.
pub fn clear_living(living: &LivingEntity, speed_type: SpeedType) -> bool {
    let Some(attribute) = speed_type.attribute() else {
        return false;
    };
    let Some(modifier_id) = speed_type.modifier_id() else {
        return false;
    };
    living.remove_attribute_modifier(attribute, modifier_id);
    true
}

/// Updates the client-facing walk ability used by the vanilla FOV formula,
/// without changing server-side movement speed (which is driven by the
/// `MOVEMENT_SPEED` attribute).
pub fn apply_walk_fov(player: &Player, multiplier: f32, fov_effect: bool) {
    let mut abilities = player.get_abilities();
    let target = crate::speed_type::walk_ability_speed(multiplier, fov_effect);
    if (abilities.walk_speed - target).abs() <= f32::EPSILON {
        return;
    }
    abilities.walk_speed = target;
    player.set_abilities(abilities);
}

/// Removes only our own modifier id for `speed_type` from a player.
pub fn clear_player(player: &Player, speed_type: SpeedType) -> bool {
    let entity = player.as_entity();
    entity
        .as_living()
        .is_some_and(|living| clear_living(&living, speed_type))
}

/// Recalibrates the additive mining bonus for the block the player just started mining.
///
/// `MINING_EFFICIENCY` is additive and is applied before ambient multipliers
/// (Haste/Conduit Power, Mining Fatigue, airborne penalty). We measure the player's
/// base mining speed with our modifier removed, normalize out the ambient factor,
/// and store `base * (multiplier - 1)` so the final mining speed is exactly
/// `multiplier` times the player's normal speed for that tool/block.
///
/// Returns `false` when the player has no living handle or the measured speed is zero.
pub fn recalibrate_mining(player: &Player, block_pos: BlockPos, multiplier: f32) -> bool {
    let entity = player.as_entity();
    let Some(living) = entity.as_living() else {
        return false;
    };

    clear_living(&living, SpeedType::Mining);
    let measured_speed = player.get_mining_speed(block_pos);
    if !measured_speed.is_finite() || measured_speed <= 0.0 {
        return false;
    }

    let haste_amplifier = player
        .get_effect(StatusEffectType::Haste)
        .map(|effect| effect.amplifier);
    let conduit_amplifier = player
        .get_effect(StatusEffectType::ConduitPower)
        .map(|effect| effect.amplifier);
    let fatigue_amplifier = player
        .get_effect(StatusEffectType::MiningFatigue)
        .map(|effect| effect.amplifier);
    let ambient = crate::speed_type::mining_ambient_factor(
        haste_amplifier,
        conduit_amplifier,
        fatigue_amplifier,
        player.is_on_ground(),
    );
    if !ambient.is_finite() || ambient <= 0.0 {
        return false;
    }

    let base_speed = f64::from(measured_speed) / ambient;
    let modifier = SpeedType::mining_modifier_for_base_speed(base_speed, multiplier);
    living.add_attribute_modifier(Attribute::MiningEfficiency, &modifier);
    true
}

/// Current `(value, base)` of the attribute backing `speed_type`, if present.
pub fn living_values(living: &LivingEntity, speed_type: SpeedType) -> Option<(f64, f64)> {
    let attribute = speed_type.attribute()?;
    Some((
        living.get_attribute_value(attribute),
        living.get_attribute_base(attribute),
    ))
}

/// Current `(value, base)` of the attribute backing `speed_type` on a player.
pub fn player_values(player: &Player, speed_type: SpeedType) -> Option<(f64, f64)> {
    let entity = player.as_entity();
    let living = entity.as_living()?;
    living_values(&living, speed_type)
}

/// Resolves what the player is riding right now.
pub fn current_mount(player: &Player) -> MountStatus {
    let entity = player.as_entity();
    let Some(vehicle) = entity.get_vehicle() else {
        return MountStatus::None;
    };
    match vehicle.as_living() {
        Some(living) => MountStatus::Living(living),
        None => MountStatus::Unsupported,
    }
}

/// Finds an entity by runtime id across all loaded worlds.
pub fn find_entity_by_id(server: &Server, entity_id: i32) -> Option<Entity> {
    for world in server.get_all_worlds() {
        if let Some(entity) = world.get_entity_by_id(entity_id) {
            return Some(entity);
        }
    }
    None
}

/// Finds the player whose entity handle has runtime id `entity_id`.
pub fn find_player_by_entity_id(server: &Server, entity_id: i32) -> Option<Player> {
    let target = u32::try_from(entity_id).ok()?;
    server
        .get_all_players()
        .into_iter()
        .find(|player| player.as_entity().get_id() == target)
}

/// Removes the mount speed modifier from the vehicle with runtime id `vehicle_id`.
pub fn clear_vehicle_modifier(server: &Server, vehicle_id: i32) {
    if let Some(vehicle) = find_entity_by_id(server, vehicle_id)
        && let Some(living) = vehicle.as_living()
    {
        clear_living(&living, SpeedType::Mount);
    }
}

/// Removes the mount speed modifier from the player's current vehicle, if it is living.
pub fn clear_current_mount(player: &Player) {
    if let MountStatus::Living(living) = current_mount(player) {
        clear_living(&living, SpeedType::Mount);
    }
}
