//! Persisted UI preferences.
//!
//! Lives next to the engine data in `%LOCALAPPDATA%\Takt\ui.json` so the app
//! reopens with the same profile, restore-point policy and search history
//! instead of resetting everything. Missing or corrupt files fall back to
//! defaults: settings must never be a reason for the app to fail.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use takt_core::types::Tier;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UiSettings {
    /// `0` Базовый, `1` Агрессивный, `2` Экстрим.
    #[serde(default = "default_profile")]
    pub profile: u8,
    #[serde(default = "default_true")]
    pub restore_point: bool,
    /// Last few search queries, most recent first.
    #[serde(default)]
    pub recent_searches: Vec<String>,
}

fn default_profile() -> u8 {
    0
}

fn default_true() -> bool {
    true
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            profile: default_profile(),
            restore_point: true,
            recent_searches: Vec::new(),
        }
    }
}

impl UiSettings {
    pub fn tier(&self) -> Tier {
        match self.profile {
            0 => Tier::Base,
            1 => Tier::Aggressive,
            _ => Tier::Extreme,
        }
    }

    pub fn set_tier(&mut self, tier: Tier) {
        self.profile = match tier {
            Tier::Base => 0,
            Tier::Aggressive => 1,
            Tier::Extreme => 2,
        };
    }

    pub fn path() -> Option<PathBuf> {
        let base = std::env::var("LOCALAPPDATA").ok()?;
        Some(PathBuf::from(base).join("Takt").join("ui.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::path() else {
            return Self::default();
        };
        let Ok(text) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = Self::path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, json);
        }
    }

    /// Keep a small, deduplicated history of queries.
    pub fn remember_search(&mut self, query: &str) {
        let query = query.trim();
        if query.is_empty() {
            return;
        }
        self.recent_searches.retain(|q| q != query);
        self.recent_searches.insert(0, query.to_string());
        self.recent_searches.truncate(6);
        self.save();
    }
}
