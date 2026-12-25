use crate::errors::SpeedControlError;
use crate::speed_type::SpeedType;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const CONFIG_VERSION: u32 = 3;

#[derive(Serialize, Deserialize, Clone, Debug, JsonSchema, PartialEq)]
#[serde(default)]
pub struct PluginConfig {
    pub version: u32,
    pub max_fly_speed_multiplier: f32,
    pub max_walk_speed_multiplier: f32,
    pub max_swim_speed_multiplier: f32,
    pub max_sneak_speed_multiplier: f32,
    pub max_mount_speed_multiplier: f32,
    pub max_mining_speed_multiplier: f32,
    /// Tool speed at which a mining multiplier maps to the exact reported ratio.
    pub mining_reference_speed: f32,
    /// When true, keep the vanilla speed-relative FOV change for walk speed.
    /// When false (default), cancel the plugin's own FOV distortion by syncing
    /// `abilities.walk_speed` with the applied walk multiplier.
    pub walk_fov_effect: bool,
}

impl Default for PluginConfig {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            max_fly_speed_multiplier: 10.0,
            max_walk_speed_multiplier: 10.0,
            max_swim_speed_multiplier: 1.5,
            max_sneak_speed_multiplier: 3.33,
            max_mount_speed_multiplier: 10.0,
            max_mining_speed_multiplier: 10.0,
            mining_reference_speed: 8.0,
            walk_fov_effect: false,
        }
    }
}

fn validate_positive_cap(name: &str, value: f32) -> Result<(), SpeedControlError> {
    if !value.is_finite() || value <= 0.0 || value > 100.0 {
        return Err(SpeedControlError::ConfigValidation(format!(
            "{name} must be between 0.0 (exclusive) and 100.0, got {value}"
        )));
    }
    Ok(())
}

impl PluginConfig {
    pub fn validate(&self) -> Result<(), SpeedControlError> {
        validate_positive_cap("max_fly_speed_multiplier", self.max_fly_speed_multiplier)?;
        validate_positive_cap("max_walk_speed_multiplier", self.max_walk_speed_multiplier)?;
        validate_positive_cap("max_swim_speed_multiplier", self.max_swim_speed_multiplier)?;
        validate_positive_cap(
            "max_sneak_speed_multiplier",
            self.max_sneak_speed_multiplier,
        )?;
        validate_positive_cap(
            "max_mount_speed_multiplier",
            self.max_mount_speed_multiplier,
        )?;
        validate_positive_cap(
            "max_mining_speed_multiplier",
            self.max_mining_speed_multiplier,
        )?;
        validate_positive_cap("mining_reference_speed", self.mining_reference_speed)?;
        Ok(())
    }

    /// Configured cap for a supported speed type.
    pub fn max_multiplier(&self, speed_type: SpeedType) -> Option<f32> {
        match speed_type {
            SpeedType::Fly => Some(self.max_fly_speed_multiplier),
            SpeedType::Walk => Some(self.max_walk_speed_multiplier),
            SpeedType::Swim => Some(self.max_swim_speed_multiplier),
            SpeedType::Sneak => Some(self.max_sneak_speed_multiplier),
            SpeedType::Mount => Some(self.max_mount_speed_multiplier),
            SpeedType::Mining => Some(self.max_mining_speed_multiplier),
            SpeedType::Elytra | SpeedType::Attack => None,
        }
    }

    pub fn load(data_folder: &str) -> Self {
        let config_path = format!("{}/config.json", data_folder);
        match std::fs::read_to_string(&config_path) {
            Ok(content) => {
                match serde_json::from_str::<PluginConfig>(&content) {
                    Ok(mut cfg) => {
                        // Migrate legacy formats (new fields default via serde).
                        if cfg.version < CONFIG_VERSION {
                            cfg.version = CONFIG_VERSION;
                            if let Err(err) = cfg.save(data_folder) {
                                tracing::error!("Failed to save migrated config.json: {}", err);
                            }
                        }
                        // Validate config parameters
                        if let Err(err) = cfg.validate() {
                            tracing::error!(
                                "Invalid configuration: {}. Falling back to default settings.",
                                err
                            );
                            Self::default()
                        } else {
                            tracing::info!(
                                "SpeedControl configuration loaded (version {}).",
                                cfg.version
                            );
                            cfg
                        }
                    }
                    Err(err) => {
                        tracing::error!(
                            "Failed to parse config.json: {}. Using default values.",
                            err
                        );
                        Self::default()
                    }
                }
            }
            Err(err) => {
                let cfg = Self::default();
                if std::path::Path::new(&config_path).exists() {
                    tracing::error!("Failed to read config.json: {}", err);
                } else if let Err(save_err) = cfg.save(data_folder) {
                    tracing::error!("Failed to save default config.json: {}", save_err);
                }
                cfg
            }
        }
    }

    pub fn save(&self, data_folder: &str) -> Result<(), std::io::Error> {
        let config_path = format!("{}/config.json", data_folder);
        let content = serde_json::to_string_pretty(self).unwrap_or_default();
        std::fs::write(config_path, content)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_default_validation() {
        let cfg = PluginConfig::default();
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn test_config_invalid_validation() {
        let cfg = PluginConfig {
            max_fly_speed_multiplier: -1.0,
            ..Default::default()
        };
        assert!(cfg.validate().is_err());

        let cfg = PluginConfig {
            max_fly_speed_multiplier: 101.0,
            ..Default::default()
        };
        assert!(cfg.validate().is_err());

        let cfg = PluginConfig {
            max_fly_speed_multiplier: 10.0,
            max_walk_speed_multiplier: 0.0,
            ..Default::default()
        };
        assert!(cfg.validate().is_err());

        let invalid = [
            PluginConfig {
                max_swim_speed_multiplier: 0.0,
                ..Default::default()
            },
            PluginConfig {
                max_sneak_speed_multiplier: -2.0,
                ..Default::default()
            },
            PluginConfig {
                max_mount_speed_multiplier: 100.1,
                ..Default::default()
            },
            PluginConfig {
                max_mining_speed_multiplier: f32::NAN,
                ..Default::default()
            },
            PluginConfig {
                mining_reference_speed: 0.0,
                ..Default::default()
            },
            PluginConfig {
                mining_reference_speed: f32::INFINITY,
                ..Default::default()
            },
        ];
        for cfg in invalid {
            assert!(cfg.validate().is_err(), "{cfg:?}");
        }
    }

    #[test]
    fn test_config_save_load() {
        let temp_dir = std::env::temp_dir().join("speedcontrol_test_config");
        std::fs::create_dir_all(&temp_dir).unwrap();
        let folder_str = temp_dir.to_string_lossy().to_string();

        let cfg = PluginConfig {
            version: CONFIG_VERSION,
            max_fly_speed_multiplier: 5.5,
            max_walk_speed_multiplier: 8.2,
            max_swim_speed_multiplier: 1.4,
            max_sneak_speed_multiplier: 2.5,
            max_mount_speed_multiplier: 4.0,
            max_mining_speed_multiplier: 6.0,
            mining_reference_speed: 6.0,
            walk_fov_effect: true,
        };

        cfg.save(&folder_str).unwrap();

        let loaded = PluginConfig::load(&folder_str);
        assert_eq!(cfg, loaded);

        std::fs::remove_dir_all(temp_dir).unwrap();
    }

    #[test]
    fn test_legacy_v1_config_migrates_with_new_defaults() {
        let temp_dir = std::env::temp_dir().join("speedcontrol_test_config_migration");
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();
        let folder_str = temp_dir.to_string_lossy().to_string();
        let legacy = r#"{
            "version": 1,
            "max_fly_speed_multiplier": 4.0,
            "max_walk_speed_multiplier": 6.0
        }"#;
        std::fs::write(format!("{folder_str}/config.json"), legacy).unwrap();

        let loaded = PluginConfig::load(&folder_str);
        assert_eq!(loaded.version, CONFIG_VERSION);
        assert_eq!(loaded.max_fly_speed_multiplier, 4.0);
        assert_eq!(loaded.max_walk_speed_multiplier, 6.0);
        assert_eq!(loaded.max_swim_speed_multiplier, 1.5);
        assert_eq!(loaded.max_sneak_speed_multiplier, 3.33);
        assert_eq!(loaded.max_mount_speed_multiplier, 10.0);
        assert_eq!(loaded.max_mining_speed_multiplier, 10.0);
        assert_eq!(loaded.mining_reference_speed, 8.0);
        assert!(!loaded.walk_fov_effect);

        let saved = std::fs::read_to_string(format!("{folder_str}/config.json")).unwrap();
        let reparsed: serde_json::Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(reparsed["version"], 3);
        assert_eq!(reparsed["max_swim_speed_multiplier"], 1.5);
        assert_eq!(reparsed["mining_reference_speed"], 8.0);
        assert_eq!(reparsed["walk_fov_effect"], false);

        std::fs::remove_dir_all(temp_dir).unwrap();
    }

    #[test]
    fn test_config_caps_map_to_speed_types() {
        let cfg = PluginConfig {
            max_fly_speed_multiplier: 1.0,
            max_walk_speed_multiplier: 2.0,
            max_swim_speed_multiplier: 3.0,
            max_sneak_speed_multiplier: 4.0,
            max_mount_speed_multiplier: 5.0,
            max_mining_speed_multiplier: 6.0,
            ..Default::default()
        };
        assert_eq!(cfg.max_multiplier(SpeedType::Fly), Some(1.0));
        assert_eq!(cfg.max_multiplier(SpeedType::Walk), Some(2.0));
        assert_eq!(cfg.max_multiplier(SpeedType::Swim), Some(3.0));
        assert_eq!(cfg.max_multiplier(SpeedType::Sneak), Some(4.0));
        assert_eq!(cfg.max_multiplier(SpeedType::Mount), Some(5.0));
        assert_eq!(cfg.max_multiplier(SpeedType::Mining), Some(6.0));
        assert_eq!(cfg.max_multiplier(SpeedType::Attack), None);
        assert_eq!(cfg.max_multiplier(SpeedType::Elytra), None);
    }

    #[test]
    fn test_generated_schema_contains_new_fields() {
        let schema = schemars::schema_for!(PluginConfig);
        let json = serde_json::to_string(&schema).unwrap();
        for field in [
            "max_swim_speed_multiplier",
            "max_sneak_speed_multiplier",
            "max_mount_speed_multiplier",
            "max_mining_speed_multiplier",
            "mining_reference_speed",
            "walk_fov_effect",
        ] {
            assert!(json.contains(field), "schema missing {field}");
        }
    }
}
