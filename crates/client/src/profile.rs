use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;
use worms3d_shared::cosmetics::{
    CosmeticLoadout, EyewearSkin, GraveSkin, HatSkin, OutfitSkin, PlayerColor, WeaponSkin,
};
use worms3d_shared::protocol::DEFAULT_GAME_PORT;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedServerEntry {
    pub title: String,
    pub address: String,
}

#[derive(Resource, Clone, Debug, Serialize, Deserialize)]
pub struct PlayerProfile {
    pub nickname: String,
    pub preferred_color: PlayerColor,
    pub coins: u32,
    pub xp: u32,
    pub matches_played: u32,
    pub wins: u32,
    pub loadout: CosmeticLoadout,
    pub owned_items: HashSet<String>,
    pub saved_servers: Vec<SavedServerEntry>,
    pub audio_enabled: bool,
    pub master_volume: f32,
    pub follow_projectile_cam: bool,
    pub mouse_sensitivity: f32,
}

impl Default for PlayerProfile {
    fn default() -> Self {
        let mut owned = HashSet::new();
        owned.insert(HatSkin::None.id_key().to_string());
        owned.insert(HatSkin::ArmyHelmet.id_key().to_string());
        owned.insert(EyewearSkin::None.id_key().to_string());
        owned.insert(OutfitSkin::Classic.id_key().to_string());
        owned.insert(WeaponSkin::MilitaryOlive.id_key().to_string());
        owned.insert(GraveSkin::StoneCross.id_key().to_string());

        Self {
            nickname: "Командор".to_string(),
            preferred_color: PlayerColor::Crimson,
            // Приветственный капитал W-Coins для покупок скинов и одежды в магазине!
            coins: 1850,
            xp: 0,
            matches_played: 0,
            wins: 0,
            loadout: CosmeticLoadout {
                hat: HatSkin::ArmyHelmet,
                eyewear: EyewearSkin::None,
                outfit: OutfitSkin::Classic,
                weapon_skin: WeaponSkin::MilitaryOlive,
                grave: GraveSkin::StoneCross,
            },
            owned_items: owned,
            saved_servers: vec![
                SavedServerEntry {
                    title: "Локальный сервер (этот ПК)".to_string(),
                    address: format!("127.0.0.1:{}", DEFAULT_GAME_PORT),
                },
                SavedServerEntry {
                    title: "Radmin VPN (шаблон друга)".to_string(),
                    address: format!("26.100.10.1:{}", DEFAULT_GAME_PORT),
                },
            ],
            audio_enabled: true,
            master_volume: 0.72,
            follow_projectile_cam: true,
            mouse_sensitivity: 0.0042,
        }
    }
}

impl PlayerProfile {
    fn legacy_save_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../saves/profile.json")
    }

    fn save_path() -> PathBuf {
        use std::env;
        let home = || env::var_os("HOME").map(PathBuf::from);
        let directory = if cfg!(target_os = "windows") {
            env::var_os("LOCALAPPDATA").map(PathBuf::from)
        } else if cfg!(target_os = "macos") {
            home().map(|path| path.join("Library/Application Support"))
        } else {
            env::var_os("XDG_DATA_HOME").filter(|path| !path.is_empty()).map(PathBuf::from)
                .or_else(|| home().map(|path| path.join(".local/share")))
        };
        let Some(directory) = directory else {
            return Self::legacy_save_path();
        };
        let directory = directory.join("Wormland");
        let _ = fs::create_dir_all(&directory);
        directory.join("profile.json")
    }

    pub fn load_or_default() -> Self {
        let path = Self::save_path();
        let (bytes, migrated) = match fs::read(&path) {
            Ok(bytes) => (Ok(bytes), false),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                (fs::read(Self::legacy_save_path()), true)
            }
            Err(error) => (Err(error), false),
        };
        if let Ok(bytes) = bytes {
            if let Ok(mut prof) = serde_json::from_slice::<PlayerProfile>(&bytes) {
                // Гарантируем, что базовые бесплатные предметы всегда разблокированы
                prof.owned_items.insert(HatSkin::None.id_key().to_string());
                prof.owned_items.insert(HatSkin::ArmyHelmet.id_key().to_string());
                prof.owned_items.insert(EyewearSkin::None.id_key().to_string());
                prof.owned_items.insert(OutfitSkin::Classic.id_key().to_string());
                prof.owned_items
                    .insert(WeaponSkin::MilitaryOlive.id_key().to_string());
                prof.owned_items
                    .insert(GraveSkin::StoneCross.id_key().to_string());
                if migrated {
                    prof.save();
                }
                return prof;
            }
        }
        let prof = Self::default();
        prof.save();
        prof
    }

    pub fn save(&self) {
        let path = Self::save_path();
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    pub fn level(&self) -> u32 {
        1 + self.xp / 250
    }

    pub fn owns(&self, key: &str) -> bool {
        self.owned_items.contains(key)
    }

    pub fn try_buy(&mut self, key: &str, price: u32) -> Result<(), String> {
        if self.owns(key) {
            return Ok(());
        }
        if self.coins < price {
            return Err(format!(
                "Недостаточно W-Coins! Нужно {}, у вас {}.",
                price, self.coins
            ));
        }
        self.coins -= price;
        self.owned_items.insert(key.to_string());
        self.save();
        Ok(())
    }
}
