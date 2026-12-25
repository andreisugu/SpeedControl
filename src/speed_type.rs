use pumpkin_plugin_api::{Attribute, AttributeModifier};

pub(crate) const WALK_MODIFIER_ID: &str = "speedcontrol:walk";
pub(crate) const SWIM_MODIFIER_ID: &str = "speedcontrol:swim";
pub(crate) const SNEAK_MODIFIER_ID: &str = "speedcontrol:sneak";
pub(crate) const MOUNT_MODIFIER_ID: &str = "speedcontrol:mount";
pub(crate) const MINING_MODIFIER_ID: &str = "speedcontrol:mining";

const SNEAKING_SPEED_BASE: f64 = 0.3;
const SNEAKING_SPEED_MAX: f64 = 1.0;
const MINING_EFFICIENCY_MAX: f64 = 1024.0;
const SWIM_MIN_MULTIPLIER: f32 = 1.0;
const SWIM_MAX_MULTIPLIER: f32 = 1.5;
/// Vanilla/Pumpkin default `abilities.walk_speed` (also the player base
/// `MOVEMENT_SPEED` attribute and the client FOV denominator).
pub const PLAYER_BASE_WALK_SPEED: f32 = 0.1;

/// Computes the `abilities.walk_speed` value to send to the client for a walk multiplier.
///
/// The vanilla client FOV factor is `(MOVEMENT_SPEED / abilities.walk_speed + 1) / 2`.
/// Setting `walk_speed` to `0.1 * multiplier` cancels the plugin's own FOV distortion
/// while leaving other sources (Speed/Slowness effects) relative to vanilla. When
/// `fov_effect` is enabled, `walk_speed` stays at `0.1`, producing the speed-relative
/// client FOV effect `(multiplier + 1) / 2`.
pub fn walk_ability_speed(multiplier: f32, fov_effect: bool) -> f32 {
    if fov_effect {
        PLAYER_BASE_WALK_SPEED
    } else {
        PLAYER_BASE_WALK_SPEED * multiplier
    }
}

/// Ambient multipliers applied by Pumpkin after `MINING_EFFICIENCY`.
/// Must mirror `Player::get_mining_speed` in pumpkin-core.
pub fn mining_ambient_factor(
    haste_amplifier: Option<u8>,
    conduit_amplifier: Option<u8>,
    fatigue_amplifier: Option<u8>,
    on_ground: bool,
) -> f64 {
    let mut factor = 1.0;
    if haste_amplifier.is_some() || conduit_amplifier.is_some() {
        let amplifier = u32::from(
            haste_amplifier
                .unwrap_or(0)
                .max(conduit_amplifier.unwrap_or(0)),
        );
        factor *= (f64::from(amplifier) + 1.0) * 0.2 + 1.0;
    }
    if let Some(amplifier) = fatigue_amplifier {
        factor *= match amplifier {
            0 => 0.3,
            1 => 0.09,
            2 => 0.0027,
            _ => 8.1e-4,
        };
    }
    if !on_ground {
        factor /= 5.0;
    }
    factor
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpeedType {
    Fly,
    Walk,
    Elytra,
    Swim,
    Attack,
    Sneak,
    Mount,
    Mining,
}

impl SpeedType {
    pub fn name(self) -> &'static str {
        match self {
            SpeedType::Fly => "flying",
            SpeedType::Walk => "walking",
            SpeedType::Elytra => "elytra glide",
            SpeedType::Swim => "swimming",
            SpeedType::Attack => "attack cooldown",
            SpeedType::Sneak => "sneaking",
            SpeedType::Mount => "mount",
            SpeedType::Mining => "mining",
        }
    }

    pub fn permission_node(self) -> &'static str {
        match self {
            SpeedType::Fly => "SpeedControl:command.flyspeed",
            SpeedType::Walk => "SpeedControl:command.walkspeed",
            SpeedType::Elytra => "SpeedControl:command.elytraspeed",
            SpeedType::Swim => "SpeedControl:command.swimspeed",
            SpeedType::Attack => "SpeedControl:command.attackspeed",
            SpeedType::Sneak => "SpeedControl:command.sneakspeed",
            SpeedType::Mount => "SpeedControl:command.mountspeed",
            SpeedType::Mining => "SpeedControl:command.miningspeed",
        }
    }

    /// Whether the host exposes a real, effective lever for this speed type.
    pub fn is_supported(self) -> bool {
        matches!(
            self,
            SpeedType::Fly
                | SpeedType::Walk
                | SpeedType::Swim
                | SpeedType::Sneak
                | SpeedType::Mount
                | SpeedType::Mining
        )
    }

    /// The entity attribute driven by this type, if any. `Fly` uses player abilities instead.
    pub fn attribute(self) -> Option<Attribute> {
        match self {
            SpeedType::Walk | SpeedType::Mount => Some(Attribute::MovementSpeed),
            SpeedType::Swim => Some(Attribute::WaterMovementEfficiency),
            SpeedType::Sneak => Some(Attribute::SneakingSpeed),
            SpeedType::Mining => Some(Attribute::MiningEfficiency),
            SpeedType::Fly | SpeedType::Elytra | SpeedType::Attack => None,
        }
    }

    /// Stable, namespaced modifier id used to add/replace/remove our modifier only.
    pub fn modifier_id(self) -> Option<&'static str> {
        match self {
            SpeedType::Walk => Some(WALK_MODIFIER_ID),
            SpeedType::Swim => Some(SWIM_MODIFIER_ID),
            SpeedType::Sneak => Some(SNEAK_MODIFIER_ID),
            SpeedType::Mount => Some(MOUNT_MODIFIER_ID),
            SpeedType::Mining => Some(MINING_MODIFIER_ID),
            SpeedType::Fly | SpeedType::Elytra | SpeedType::Attack => None,
        }
    }

    /// Builds the additive/multiplicative attribute modifier for a multiplier.
    ///
    /// The returned `amount` is the modifier delta as required by the host:
    /// `MultiplyTotal` uses `m - 1.0`, while additive attributes use their
    /// documented mapping (zero-base attributes cannot use multiplication).
    pub fn attribute_modifier(
        self,
        multiplier: f32,
        mining_reference_speed: f32,
    ) -> Option<AttributeModifier> {
        let id = self.modifier_id()?;
        match self {
            SpeedType::Walk | SpeedType::Mount => Some(AttributeModifier::multiply_total(
                id,
                f64::from(multiplier) - 1.0,
            )),
            SpeedType::Swim => {
                // WATER_MOVEMENT_EFFICIENCY is a 0..=1 fraction, base 0; map
                // 1.0x..=1.5x linearly onto 0.0..=1.0.
                let efficiency = ((f64::from(multiplier) - 1.0) * 2.0).clamp(0.0, 1.0);
                Some(AttributeModifier::add(id, efficiency))
            }
            SpeedType::Sneak => {
                // SNEAKING_SPEED base is 0.3, max 1.0; keep it linear: 0.3 + 0.3*(m-1).
                Some(AttributeModifier::add(
                    id,
                    SNEAKING_SPEED_BASE * (f64::from(multiplier) - 1.0),
                ))
            }
            SpeedType::Mining => {
                // MINING_EFFICIENCY is an additive tool-speed bonus (base 0).
                // This reference value is the fallback until the first block-start
                // recalibration replaces it with the exact per-block base speed.
                Some(Self::mining_modifier_for_base_speed(
                    f64::from(mining_reference_speed),
                    multiplier,
                ))
            }
            SpeedType::Fly | SpeedType::Elytra | SpeedType::Attack => None,
        }
    }

    /// Builds the additive `MINING_EFFICIENCY` modifier for a measured base mining
    /// speed (actual tool speed + Efficiency enchantment, excluding ambient multipliers).
    pub fn mining_modifier_for_base_speed(base_speed: f64, multiplier: f32) -> AttributeModifier {
        AttributeModifier::add(
            MINING_MODIFIER_ID,
            base_speed * (f64::from(multiplier) - 1.0),
        )
    }

    /// Validates that a multiplier is representable by the real host lever.
    pub fn validate_multiplier(
        self,
        multiplier: f32,
        mining_reference_speed: f32,
    ) -> Result<(), String> {
        if !multiplier.is_finite() || multiplier <= 0.0 {
            return Err("Multiplier must be a finite number greater than 0.".to_string());
        }

        match self {
            SpeedType::Swim => {
                if !(SWIM_MIN_MULTIPLIER..=SWIM_MAX_MULTIPLIER).contains(&multiplier) {
                    return Err(format!(
                        "Swimming speed multiplier must be between {SWIM_MIN_MULTIPLIER:.1}x and {SWIM_MAX_MULTIPLIER:.1}x (WATER_MOVEMENT_EFFICIENCY saturates at 1.0)."
                    ));
                }
            }
            SpeedType::Sneak => {
                let max = SNEAKING_SPEED_MAX / SNEAKING_SPEED_BASE;
                if f64::from(multiplier) > max + 1e-9 {
                    return Err(format!(
                        "Sneaking speed multiplier cannot exceed {max:.2}x (SNEAKING_SPEED attribute caps at 1.0)."
                    ));
                }
            }
            SpeedType::Mining => {
                if !mining_reference_speed.is_finite() || mining_reference_speed <= 0.0 {
                    return Err(
                        "Mining reference speed must be a positive finite number.".to_string()
                    );
                }
                let reference = f64::from(mining_reference_speed);
                let max = 1.0 + MINING_EFFICIENCY_MAX / reference;
                if f64::from(multiplier) < 1.0 {
                    return Err(
                        "Mining speed multiplier cannot be below 1.0x (MINING_EFFICIENCY cannot be negative)."
                            .to_string(),
                    );
                }
                if f64::from(multiplier) > max + 1e-9 {
                    return Err(format!(
                        "Mining speed multiplier cannot exceed {max:.2}x with a reference speed of {mining_reference_speed:.1} (MINING_EFFICIENCY caps at 1024)."
                    ));
                }
            }
            SpeedType::Fly
            | SpeedType::Walk
            | SpeedType::Mount
            | SpeedType::Elytra
            | SpeedType::Attack => {}
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_plugin_api::ModifierOperation;

    fn applied_value(base: f64, modifier: &AttributeModifier) -> f64 {
        match modifier.operation {
            ModifierOperation::Add => base + modifier.amount,
            ModifierOperation::MultiplyBase => base * (1.0 + modifier.amount),
            ModifierOperation::MultiplyTotal => base * (1.0 + modifier.amount),
        }
    }

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-6,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn supported_and_unsupported_types_are_explicit() {
        for speed_type in [
            SpeedType::Fly,
            SpeedType::Walk,
            SpeedType::Swim,
            SpeedType::Sneak,
            SpeedType::Mount,
            SpeedType::Mining,
        ] {
            assert!(speed_type.is_supported(), "{speed_type:?}");
        }
        for speed_type in [SpeedType::Attack, SpeedType::Elytra] {
            assert!(!speed_type.is_supported(), "{speed_type:?}");
            assert!(speed_type.attribute().is_none());
            assert!(speed_type.modifier_id().is_none());
            assert!(speed_type.attribute_modifier(2.0, 8.0).is_none());
        }
        assert!(SpeedType::Fly.attribute().is_none());
        assert!(SpeedType::Fly.modifier_id().is_none());
    }

    #[test]
    fn modifier_ids_are_namespaced_lowercase_and_unique_per_type() {
        let ids: Vec<&str> = [
            SpeedType::Walk,
            SpeedType::Swim,
            SpeedType::Sneak,
            SpeedType::Mount,
            SpeedType::Mining,
        ]
        .into_iter()
        .filter_map(SpeedType::modifier_id)
        .collect();
        assert_eq!(ids.len(), 5);
        for id in &ids {
            assert!(id.starts_with("speedcontrol:"), "{id}");
            assert_eq!(*id, id.to_lowercase(), "{id}");
        }
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len());
        assert_ne!(
            SpeedType::Walk.modifier_id(),
            SpeedType::Mount.modifier_id()
        );
    }

    #[test]
    fn walk_modifier_scales_player_movement_speed_exactly() {
        for multiplier in [0.5_f32, 1.0, 1.5, 2.0, 10.0] {
            let modifier = SpeedType::Walk.attribute_modifier(multiplier, 8.0).unwrap();
            assert_eq!(modifier.id, WALK_MODIFIER_ID);
            assert_eq!(modifier.operation, ModifierOperation::MultiplyTotal);
            assert_close(modifier.amount, f64::from(multiplier) - 1.0);
            // Player MOVEMENT_SPEED base is 0.1.
            assert_close(applied_value(0.1, &modifier), 0.1 * f64::from(multiplier));
        }
        assert_eq!(SpeedType::Walk.attribute(), Some(Attribute::MovementSpeed));
    }

    #[test]
    fn mount_modifier_preserves_vehicle_base_speed() {
        for base in [0.225_f64, 0.25, 0.09] {
            let modifier = SpeedType::Mount.attribute_modifier(2.0, 8.0).unwrap();
            assert_eq!(modifier.id, MOUNT_MODIFIER_ID);
            assert_eq!(modifier.operation, ModifierOperation::MultiplyTotal);
            assert_close(modifier.amount, 1.0);
            assert_close(applied_value(base, &modifier), base * 2.0);
        }
        assert_eq!(SpeedType::Mount.attribute(), Some(Attribute::MovementSpeed));
    }

    #[test]
    fn swim_maps_multiplier_onto_water_movement_efficiency_fraction() {
        let cases = [(1.0_f32, 0.0), (1.25, 0.5), (1.5, 1.0)];
        for (multiplier, expected_efficiency) in cases {
            let modifier = SpeedType::Swim.attribute_modifier(multiplier, 8.0).unwrap();
            assert_eq!(modifier.id, SWIM_MODIFIER_ID);
            assert_eq!(modifier.operation, ModifierOperation::Add);
            assert_close(modifier.amount, expected_efficiency);
            // WATER_MOVEMENT_EFFICIENCY has base 0.
            assert_close(applied_value(0.0, &modifier), expected_efficiency);
        }
        assert_eq!(
            SpeedType::Swim.attribute(),
            Some(Attribute::WaterMovementEfficiency)
        );
    }

    #[test]
    fn sneak_scales_linearly_from_base_0_3() {
        let cases = [(0.5_f32, -0.15), (1.0, 0.0), (2.0, 0.3), (3.33, 0.699)];
        for (multiplier, expected_amount) in cases {
            let modifier = SpeedType::Sneak
                .attribute_modifier(multiplier, 8.0)
                .unwrap();
            assert_eq!(modifier.id, SNEAK_MODIFIER_ID);
            assert_eq!(modifier.operation, ModifierOperation::Add);
            assert_close(modifier.amount, expected_amount);
            let value = applied_value(0.3, &modifier);
            assert_close(value, 0.3 * f64::from(multiplier));
        }
        assert_eq!(SpeedType::Sneak.attribute(), Some(Attribute::SneakingSpeed));
    }

    #[test]
    fn mining_adds_reference_scaled_efficiency() {
        let modifier = SpeedType::Mining.attribute_modifier(2.0, 8.0).unwrap();
        assert_eq!(modifier.id, MINING_MODIFIER_ID);
        assert_eq!(modifier.operation, ModifierOperation::Add);
        assert_close(modifier.amount, 8.0);
        // MINING_EFFICIENCY has base 0, so the attribute value is the efficiency bonus.
        assert_close(applied_value(0.0, &modifier), 8.0);

        let with_iron_reference = SpeedType::Mining.attribute_modifier(2.0, 6.0).unwrap();
        assert_close(with_iron_reference.amount, 6.0);

        let identity = SpeedType::Mining.attribute_modifier(1.0, 8.0).unwrap();
        assert_close(identity.amount, 0.0);
        assert_eq!(
            SpeedType::Mining.attribute(),
            Some(Attribute::MiningEfficiency)
        );
    }

    #[test]
    fn mining_recalibration_is_exact_across_tools_and_ambient_effects() {
        // Base speeds representing wood (2), diamond (8), netherite (9), and an
        // efficiency-enchanted diamond pick (8 + 26).
        for base in [2.0_f64, 8.0, 9.0, 34.0] {
            let modifier = SpeedType::mining_modifier_for_base_speed(base, 3.0);
            assert_eq!(modifier.id, MINING_MODIFIER_ID);
            assert_eq!(modifier.operation, ModifierOperation::Add);
            assert_close(modifier.amount, base * 2.0);
            assert_close((base + modifier.amount) / base, 3.0);
        }

        // Must mirror pumpkin-core's Player::get_mining_speed ambient factors.
        assert_close(mining_ambient_factor(None, None, None, true), 1.0);
        assert_close(mining_ambient_factor(Some(1), None, None, true), 1.4);
        assert_close(mining_ambient_factor(None, Some(1), None, true), 1.4);
        assert_close(mining_ambient_factor(Some(0), Some(2), None, true), 1.6);
        assert_close(mining_ambient_factor(None, None, Some(0), true), 0.3);
        assert_close(mining_ambient_factor(None, None, Some(1), true), 0.09);
        assert_close(mining_ambient_factor(None, None, Some(2), true), 0.0027);
        assert_close(mining_ambient_factor(None, None, Some(5), true), 8.1e-4);
        assert_close(mining_ambient_factor(None, None, None, false), 0.2);

        // Normalizing measured speed by ambient and adding the resulting bonus
        // yields exactly `multiplier * measured_speed` after ambient is applied.
        let base = 8.0_f64;
        let multiplier = 3.0_f32;
        let ambient = mining_ambient_factor(Some(1), None, Some(0), false);
        let measured = (base * ambient) as f32;
        let recovered_base = f64::from(measured) / ambient;
        let modifier = SpeedType::mining_modifier_for_base_speed(recovered_base, multiplier);
        let final_speed = (recovered_base + modifier.amount) * ambient;
        assert_close(final_speed, f64::from(measured) * f64::from(multiplier));
    }

    #[test]
    fn walk_fov_toggle_cancels_or_keeps_speed_relative_client_fov() {
        // Vanilla client: fov_factor = (MOVEMENT_SPEED / walk_ability_speed + 1) / 2.
        let client_fov = |movement_speed: f32, walk_speed: f32| {
            (f64::from(movement_speed) / f64::from(walk_speed) + 1.0) / 2.0
        };

        for multiplier in [0.5_f32, 1.0, 2.0, 5.0] {
            let movement_speed = PLAYER_BASE_WALK_SPEED * multiplier;

            // Default: no plugin-induced FOV distortion.
            let no_fov_walk = walk_ability_speed(multiplier, false);
            assert_close(f64::from(no_fov_walk), f64::from(movement_speed));
            assert_close(client_fov(movement_speed, no_fov_walk), 1.0);

            // Enabled: vanilla speed-relative FOV = (multiplier + 1) / 2.
            let fov_walk = walk_ability_speed(multiplier, true);
            assert_close(f64::from(fov_walk), f64::from(PLAYER_BASE_WALK_SPEED));
            assert_close(
                client_fov(movement_speed, fov_walk),
                (f64::from(multiplier) + 1.0) / 2.0,
            );
        }

        // Reset (1.0x) always restores vanilla abilities.walk_speed.
        assert_close(
            f64::from(walk_ability_speed(1.0, false)),
            f64::from(PLAYER_BASE_WALK_SPEED),
        );
        assert_close(
            f64::from(walk_ability_speed(1.0, true)),
            f64::from(PLAYER_BASE_WALK_SPEED),
        );
    }

    #[test]
    fn validation_rejects_non_positive_and_non_finite_multipliers() {
        for speed_type in [
            SpeedType::Fly,
            SpeedType::Walk,
            SpeedType::Swim,
            SpeedType::Sneak,
            SpeedType::Mount,
            SpeedType::Mining,
        ] {
            assert!(speed_type.validate_multiplier(0.0, 8.0).is_err());
            assert!(speed_type.validate_multiplier(-1.0, 8.0).is_err());
            assert!(speed_type.validate_multiplier(f32::NAN, 8.0).is_err());
            assert!(speed_type.validate_multiplier(f32::INFINITY, 8.0).is_err());
            assert!(speed_type.validate_multiplier(1.0, 8.0).is_ok());
        }
    }

    #[test]
    fn validation_enforces_representable_ranges() {
        assert!(SpeedType::Swim.validate_multiplier(0.99, 8.0).is_err());
        assert!(SpeedType::Swim.validate_multiplier(1.0, 8.0).is_ok());
        assert!(SpeedType::Swim.validate_multiplier(1.5, 8.0).is_ok());
        assert!(SpeedType::Swim.validate_multiplier(1.51, 8.0).is_err());

        assert!(SpeedType::Sneak.validate_multiplier(0.1, 8.0).is_ok());
        assert!(SpeedType::Sneak.validate_multiplier(3.33, 8.0).is_ok());
        assert!(SpeedType::Sneak.validate_multiplier(3.34, 8.0).is_err());

        assert!(SpeedType::Mining.validate_multiplier(0.99, 8.0).is_err());
        assert!(SpeedType::Mining.validate_multiplier(1.0, 8.0).is_ok());
        assert!(SpeedType::Mining.validate_multiplier(100.0, 8.0).is_ok());
        assert!(SpeedType::Mining.validate_multiplier(129.0, 8.0).is_ok());
        assert!(SpeedType::Mining.validate_multiplier(130.0, 8.0).is_err());
        assert!(SpeedType::Mining.validate_multiplier(11.0, 100.0).is_ok());
        assert!(SpeedType::Mining.validate_multiplier(12.0, 100.0).is_err());
        assert!(SpeedType::Mining.validate_multiplier(2.0, 0.0).is_err());
        assert!(SpeedType::Mining.validate_multiplier(2.0, -8.0).is_err());
        assert!(
            SpeedType::Mining
                .validate_multiplier(2.0, f32::NAN)
                .is_err()
        );

        assert!(SpeedType::Fly.validate_multiplier(100.0, 8.0).is_ok());
        assert!(SpeedType::Walk.validate_multiplier(0.1, 8.0).is_ok());
        assert!(SpeedType::Mount.validate_multiplier(100.0, 8.0).is_ok());
    }
}
