use crate::errors::SpeedControlError;
use crate::speed_type::SpeedType;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct PlayerSpeedData {
    pub fly_multiplier: Option<f32>,
    pub walk_multiplier: Option<f32>,
    pub swim_multiplier: Option<f32>,
    pub sneak_multiplier: Option<f32>,
    pub mount_multiplier: Option<f32>,
    pub mining_multiplier: Option<f32>,
}

impl PlayerSpeedData {
    /// Returns the stored override for a supported speed type.
    pub fn multiplier(&self, speed_type: SpeedType) -> Option<f32> {
        match speed_type {
            SpeedType::Fly => self.fly_multiplier,
            SpeedType::Walk => self.walk_multiplier,
            SpeedType::Swim => self.swim_multiplier,
            SpeedType::Sneak => self.sneak_multiplier,
            SpeedType::Mount => self.mount_multiplier,
            SpeedType::Mining => self.mining_multiplier,
            SpeedType::Elytra | SpeedType::Attack => None,
        }
    }

    /// Sets (or clears, with `None`) the stored override for a supported speed type.
    pub fn set_multiplier(&mut self, speed_type: SpeedType, value: Option<f32>) {
        match speed_type {
            SpeedType::Fly => self.fly_multiplier = value,
            SpeedType::Walk => self.walk_multiplier = value,
            SpeedType::Swim => self.swim_multiplier = value,
            SpeedType::Sneak => self.sneak_multiplier = value,
            SpeedType::Mount => self.mount_multiplier = value,
            SpeedType::Mining => self.mining_multiplier = value,
            SpeedType::Elytra | SpeedType::Attack => {}
        }
    }
}

/// Stable persistence key preserving the historical `{high:016x}{low:016x}` format.
pub fn uuid_key_from_parts(high: u64, low: u64) -> String {
    format!("{high:016x}{low:016x}")
}

pub trait SpeedStore: Send + Sync {
    fn load_speeds(&self) -> Result<HashMap<String, PlayerSpeedData>, SpeedControlError>;
    fn save_speeds(
        &self,
        speeds: &HashMap<String, PlayerSpeedData>,
    ) -> Result<(), SpeedControlError>;
}

pub struct JsonPlayerSpeedStore {
    data_folder: String,
}

impl JsonPlayerSpeedStore {
    pub fn new(data_folder: String) -> Self {
        Self { data_folder }
    }

    fn file_path(&self) -> String {
        format!("{}/saved_speeds.json", self.data_folder)
    }
}

impl SpeedStore for JsonPlayerSpeedStore {
    fn load_speeds(&self) -> Result<HashMap<String, PlayerSpeedData>, SpeedControlError> {
        if self.data_folder.is_empty() {
            return Ok(HashMap::new());
        }
        let path = self.file_path();
        match std::fs::read_to_string(&path) {
            Ok(content) => {
                let speeds = serde_json::from_str::<HashMap<String, PlayerSpeedData>>(&content)?;
                #[cfg(feature = "development-logs")]
                tracing::debug!(
                    "Loaded {} player speed records from persistent store",
                    speeds.len()
                );
                Ok(speeds)
            }
            Err(err) => {
                if std::path::Path::new(&path).exists() {
                    Err(SpeedControlError::Io(err))
                } else {
                    Ok(HashMap::new())
                }
            }
        }
    }

    fn save_speeds(
        &self,
        speeds: &HashMap<String, PlayerSpeedData>,
    ) -> Result<(), SpeedControlError> {
        if self.data_folder.is_empty() {
            return Ok(());
        }
        let path = self.file_path();
        let content = serde_json::to_string_pretty(speeds)?;
        std::fs::write(&path, content)?;
        #[cfg(feature = "development-logs")]
        tracing::debug!(
            "Saved {} player speed records to persistent store",
            speeds.len()
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_json_store_load_save() {
        let temp_dir = std::env::temp_dir().join("speedcontrol_test_persistence");
        std::fs::create_dir_all(&temp_dir).unwrap();
        let folder_str = temp_dir.to_string_lossy().to_string();

        let store = JsonPlayerSpeedStore::new(folder_str);

        // Initially empty
        let initial = store.load_speeds().unwrap();
        assert!(initial.is_empty());

        // Save some speeds
        let mut speeds = HashMap::new();
        speeds.insert(
            "player-uuid-1".to_string(),
            PlayerSpeedData {
                fly_multiplier: Some(2.5),
                walk_multiplier: Some(1.2),
                swim_multiplier: Some(1.25),
                sneak_multiplier: Some(2.0),
                mount_multiplier: Some(1.5),
                mining_multiplier: Some(3.0),
            },
        );

        store.save_speeds(&speeds).unwrap();

        // Load back and assert
        let loaded = store.load_speeds().unwrap();
        let data = loaded.get("player-uuid-1").unwrap();
        assert_eq!(data.fly_multiplier, Some(2.5));
        assert_eq!(data.walk_multiplier, Some(1.2));
        assert_eq!(data.swim_multiplier, Some(1.25));
        assert_eq!(data.sneak_multiplier, Some(2.0));
        assert_eq!(data.mount_multiplier, Some(1.5));
        assert_eq!(data.mining_multiplier, Some(3.0));

        std::fs::remove_dir_all(temp_dir).unwrap();
    }

    #[test]
    fn test_in_memory_store_roundtrip() {
        #[derive(Default)]
        struct MemoryStore(std::sync::Mutex<HashMap<String, PlayerSpeedData>>);

        impl SpeedStore for MemoryStore {
            fn load_speeds(&self) -> Result<HashMap<String, PlayerSpeedData>, SpeedControlError> {
                Ok(self.0.lock().unwrap().clone())
            }

            fn save_speeds(
                &self,
                speeds: &HashMap<String, PlayerSpeedData>,
            ) -> Result<(), SpeedControlError> {
                *self.0.lock().unwrap() = speeds.clone();
                Ok(())
            }
        }

        let store = MemoryStore::default();
        let mut expected = HashMap::new();
        expected.insert(
            "fake-uuid".to_string(),
            PlayerSpeedData {
                fly_multiplier: Some(4.0),
                walk_multiplier: None,
                ..Default::default()
            },
        );

        store.save_speeds(&expected).unwrap();
        let loaded = store.load_speeds().unwrap();
        assert_eq!(loaded.get("fake-uuid").unwrap().fly_multiplier, Some(4.0));
        assert_eq!(loaded.get("fake-uuid").unwrap().walk_multiplier, None);
    }

    #[test]
    fn test_legacy_json_deserializes_with_missing_fields_as_none() {
        let legacy = r#"{
            "00112233445566778899aabbccddeeff": {
                "fly_multiplier": 2.5,
                "walk_multiplier": 1.2
            }
        }"#;
        let speeds: HashMap<String, PlayerSpeedData> = serde_json::from_str(legacy).unwrap();
        let data = speeds
            .get("00112233445566778899aabbccddeeff")
            .expect("legacy entry");
        assert_eq!(data.fly_multiplier, Some(2.5));
        assert_eq!(data.walk_multiplier, Some(1.2));
        assert_eq!(data.swim_multiplier, None);
        assert_eq!(data.sneak_multiplier, None);
        assert_eq!(data.mount_multiplier, None);
        assert_eq!(data.mining_multiplier, None);
    }

    #[test]
    fn test_accessors_cover_supported_types() {
        let mut data = PlayerSpeedData::default();
        let cases = [
            (SpeedType::Fly, 1.5),
            (SpeedType::Walk, 2.0),
            (SpeedType::Swim, 1.25),
            (SpeedType::Sneak, 1.75),
            (SpeedType::Mount, 2.5),
            (SpeedType::Mining, 3.0),
        ];
        for (speed_type, value) in cases {
            data.set_multiplier(speed_type, Some(value));
            assert_eq!(data.multiplier(speed_type), Some(value), "{speed_type:?}");
        }
        // Unsupported types are ignored.
        data.set_multiplier(SpeedType::Attack, Some(2.0));
        data.set_multiplier(SpeedType::Elytra, Some(2.0));
        assert_eq!(data.multiplier(SpeedType::Attack), None);
        assert_eq!(data.multiplier(SpeedType::Elytra), None);

        for (speed_type, _) in cases {
            data.set_multiplier(speed_type, None);
            assert_eq!(data.multiplier(speed_type), None, "{speed_type:?}");
        }
    }

    #[test]
    fn test_uuid_key_preserves_historical_hex_format() {
        assert_eq!(
            uuid_key_from_parts(0x0011223344556677, 0x8899aabbccddeeff),
            "00112233445566778899aabbccddeeff"
        );
        assert_eq!(
            uuid_key_from_parts(1, 2),
            "00000000000000010000000000000002"
        );
    }
}
