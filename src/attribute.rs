//! Host glue for the real attribute/ability levers exposed by the Pumpkin plugin API.
//!
//! All attribute math lives in [`crate::speed_type`] so it can be unit tested natively;
//! this module only resolves resource handles and applies/removes our own modifiers.

use pumpkin_plugin_api::{Entity, LivingEntity, Player, Server};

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

/// Removes only our own modifier id for `speed_type` from a player.
pub fn clear_player(player: &Player, speed_type: SpeedType) -> bool {
    let entity = player.as_entity();
    entity
        .as_living()
        .is_some_and(|living| clear_living(&living, speed_type))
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
