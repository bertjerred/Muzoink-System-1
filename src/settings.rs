//! Atomic JSON settings persistence for Muzoink System 1.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::presets::{config_dir, write_atomic};

fn default_cc_cutoff() -> u8 {
    74
}
fn default_cc_morph() -> u8 {
    71
}
fn default_cc_echo() -> u8 {
    94
}
fn default_cc_reverb() -> u8 {
    91
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub last_preset_name: Option<String>,
    pub last_midi_device_name: Option<String>,
    /// 0 = Auto, 1 = Stills, 2 = Gradient
    pub visual_mode: u8,
    pub stay_awake: bool,
    pub window_width: u32,
    pub window_height: u32,
    #[serde(default = "default_cc_cutoff")]
    pub cc_cutoff: u8,
    #[serde(default = "default_cc_morph")]
    pub cc_morph: u8,
    #[serde(default = "default_cc_echo")]
    pub cc_echo_mix: u8,
    #[serde(default = "default_cc_reverb")]
    pub cc_reverb_mix: u8,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            last_preset_name: None,
            last_midi_device_name: None,
            visual_mode: 0,
            stay_awake: false,
            window_width: 1180,
            window_height: 740,
            cc_cutoff: default_cc_cutoff(),
            cc_morph: default_cc_morph(),
            cc_echo_mix: default_cc_echo(),
            cc_reverb_mix: default_cc_reverb(),
        }
    }
}

pub fn settings_path() -> PathBuf {
    config_dir().join("settings.json")
}

impl AppSettings {
    pub fn load() -> Self {
        let path = settings_path();
        let Ok(text) = fs::read_to_string(path) else {
            return Self::default();
        };
        let Ok(mut loaded) = serde_json::from_str::<Self>(&text) else {
            return Self::default();
        };
        loaded.visual_mode = loaded.visual_mode.min(2);
        loaded.window_width = loaded.window_width.clamp(880, 3840);
        loaded.window_height = loaded.window_height.clamp(560, 2160);
        loaded
    }

    pub fn save(&self) {
        let path = settings_path();
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = write_atomic(&path, &json);
        }
    }
}
