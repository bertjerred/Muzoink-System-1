//! 15 built-in macro/microscopy presets + atomic user preset storage.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::dsp::wavetable::MacroFamily;
use crate::dsp::{LfoTarget, SharedParams};

pub const DEFAULT_PRESET_IDX: usize = 4; // Memory

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SynthPreset {
    pub name: String,
    pub description: String,
    pub wavetable_idx: u32,
    pub family: String,
    pub cutoff: f32,
    pub morph: f32,
    pub detune: f32,
    pub attack: f32,
    pub release: f32,
    pub echo_time: f32,
    pub echo_feedback: f32,
    pub echo_mix: f32,
    pub reverb_decay: f32,
    pub reverb_mix: f32,
    pub master_volume: f32,
    pub grain: f32,
    pub lfo_target: u32,
    pub lfo_rate: f32,
    pub lfo_depth: f32,
    #[serde(default)]
    pub is_factory: bool,
}

impl SynthPreset {
    pub fn macro_family(&self) -> MacroFamily {
        match self.family.as_str() {
            "Organic" => MacroFamily::Organic,
            "Crystal" => MacroFamily::Crystal,
            _ => MacroFamily::Expanse,
        }
    }

    pub fn lfo_target_enum(&self) -> LfoTarget {
        LfoTarget::from_u32(self.lfo_target)
    }

    pub fn apply_to(&self, shared: &SharedParams) {
        shared
            .wavetable_idx
            .store(self.wavetable_idx.min(14), std::sync::atomic::Ordering::Relaxed);
        SharedParams::store_f32(&shared.cutoff, self.cutoff);
        SharedParams::store_f32(&shared.morph, self.morph);
        SharedParams::store_f32(&shared.detune, self.detune);
        SharedParams::store_f32(&shared.attack, self.attack);
        SharedParams::store_f32(&shared.release, self.release);
        SharedParams::store_f32(&shared.echo_time, self.echo_time);
        SharedParams::store_f32(&shared.echo_feedback, self.echo_feedback);
        SharedParams::store_f32(&shared.echo_mix, self.echo_mix);
        SharedParams::store_f32(&shared.reverb_decay, self.reverb_decay);
        SharedParams::store_f32(&shared.reverb_mix, self.reverb_mix);
        SharedParams::store_f32(&shared.master_volume, self.master_volume);
        SharedParams::store_f32(&shared.grain, self.grain);
        shared
            .lfo_target
            .store(self.lfo_target.min(3), std::sync::atomic::Ordering::Relaxed);
        SharedParams::store_f32(&shared.lfo_rate, self.lfo_rate);
        SharedParams::store_f32(&shared.lfo_depth, self.lfo_depth);
    }

    pub fn from_shared(name: String, description: String, shared: &SharedParams) -> Self {
        let wt_idx = shared.wavetable_idx.load(std::sync::atomic::Ordering::Relaxed).min(14);
        let family = match wt_idx {
            0..=4 => "Expanse",
            5..=9 => "Organic",
            _ => "Crystal",
        }
        .to_string();
        Self {
            name,
            description,
            wavetable_idx: wt_idx,
            family,
            cutoff: SharedParams::load_f32(&shared.cutoff),
            morph: SharedParams::load_f32(&shared.morph),
            detune: SharedParams::load_f32(&shared.detune),
            attack: SharedParams::load_f32(&shared.attack),
            release: SharedParams::load_f32(&shared.release),
            echo_time: SharedParams::load_f32(&shared.echo_time),
            echo_feedback: SharedParams::load_f32(&shared.echo_feedback),
            echo_mix: SharedParams::load_f32(&shared.echo_mix),
            reverb_decay: SharedParams::load_f32(&shared.reverb_decay),
            reverb_mix: SharedParams::load_f32(&shared.reverb_mix),
            master_volume: SharedParams::load_f32(&shared.master_volume),
            grain: SharedParams::load_f32(&shared.grain),
            lfo_target: shared.lfo_target.load(std::sync::atomic::Ordering::Relaxed).min(3),
            lfo_rate: SharedParams::load_f32(&shared.lfo_rate),
            lfo_depth: SharedParams::load_f32(&shared.lfo_depth),
            is_factory: false,
        }
    }
}

pub fn config_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("muzoink").join("system-1");
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".config").join("muzoink").join("system-1")
}

pub fn user_presets_path() -> PathBuf {
    config_dir().join("presets.json")
}

#[allow(clippy::too_many_arguments)]
fn factory(
    name: &str,
    description: &str,
    wavetable_idx: u32,
    family: &str,
    cutoff: f32,
    morph: f32,
    detune: f32,
    attack: f32,
    release: f32,
    echo_time: f32,
    echo_feedback: f32,
    echo_mix: f32,
    reverb_decay: f32,
    reverb_mix: f32,
    master_volume: f32,
    grain: f32,
    lfo_target: LfoTarget,
    lfo_rate: f32,
    lfo_depth: f32,
) -> SynthPreset {
    SynthPreset {
        name: name.to_string(),
        description: description.to_string(),
        wavetable_idx,
        family: family.to_string(),
        cutoff,
        morph,
        detune,
        attack,
        release,
        echo_time,
        echo_feedback,
        echo_mix,
        reverb_decay,
        reverb_mix,
        master_volume,
        grain,
        lfo_target: lfo_target as u32,
        lfo_rate,
        lfo_depth,
        is_factory: true,
    }
}

pub fn factory_presets() -> Vec<SynthPreset> {
    vec![
        // --- Expanse (0..=4) ---
        //                   name           description                                          wt family     cut   mrph  det   atk   rel   eTim  eFbk  eMix  rDec  rMix  vol   grn   lfoT               lfoR  lfoD
        factory("Depths",       "Intimate pure sine blooming into gentle overtones",   0, "Expanse", 0.48, 0.18, 0.14, 0.26, 0.44, 0.32, 0.20, 0.08, 0.42, 0.32, 0.88, 0.08, LfoTarget::Morph,   0.14, 0.24),
        factory("Winter",       "Hollow iridescent sheen in a medium room",            1, "Expanse", 0.72, 0.56, 0.42, 0.42, 0.62, 0.42, 0.38, 0.24, 0.64, 0.56, 0.78, 0.14, LfoTarget::Morph,   0.16, 0.52),
        factory("Aurora",       "Deep wavefolded liquid wash in a wide canyon",        2, "Expanse", 0.40, 0.64, 0.48, 0.62, 0.80, 0.56, 0.54, 0.38, 0.88, 0.82, 0.76, 0.20, LfoTarget::Morph,   0.09, 0.46),
        factory("Quartz",       "Close hollow flute-like odd partials",                3, "Expanse", 0.64, 0.42, 0.12, 0.04, 0.38, 0.28, 0.24, 0.12, 0.48, 0.36, 0.84, 0.06, LfoTarget::Tremolo, 0.24, 0.22),
        factory("Memory",       "Dark low sediment swell with slow tape tail",         4, "Expanse", 0.24, 0.34, 0.38, 0.78, 0.88, 0.64, 0.58, 0.42, 0.92, 0.86, 0.88, 0.38, LfoTarget::Filter,  0.07, 0.30),

        // --- Organic (5..=9) ---
        factory("Solstice",     "Dry close-mic woody reed with subtle wobble",         5, "Organic", 0.46, 0.38, 0.28, 0.18, 0.36, 0.30, 0.22, 0.10, 0.38, 0.26, 0.84, 0.42, LfoTarget::Pitch,   0.28, 0.24),
        factory("Mycelium",     "Wide shifting vowel formant threads in deep space",   6, "Organic", 0.66, 0.52, 0.46, 0.64, 0.80, 0.54, 0.52, 0.36, 0.86, 0.78, 0.78, 0.26, LfoTarget::Morph,   0.11, 0.62),
        factory("Homeward",     "Light plucked airy clusters drifting in stereo",      7, "Organic", 0.70, 0.44, 0.34, 0.05, 0.48, 0.36, 0.48, 0.32, 0.66, 0.58, 0.78, 0.50, LfoTarget::Tremolo, 0.36, 0.42),
        factory("Illuminated",  "Warm hollow pulse with analog tape dust",             8, "Organic", 0.36, 0.48, 0.30, 0.14, 0.56, 0.46, 0.46, 0.28, 0.62, 0.52, 0.82, 0.54, LfoTarget::Pitch,   0.22, 0.28),
        factory("Domestic",     "Textured dry reed stack, close and tactile",          9, "Organic", 0.52, 0.62, 0.36, 0.22, 0.42, 0.34, 0.26, 0.14, 0.44, 0.28, 0.80, 0.34, LfoTarget::Filter,  0.18, 0.26),

        // --- Crystal (10..=14) ---
        factory("Shine",        "Crisp high-focus chime with long icy canyon tail",   10, "Crystal", 0.88, 0.62, 0.22, 0.02, 0.78, 0.48, 0.62, 0.46, 0.90, 0.80, 0.72, 0.10, LfoTarget::Filter,  0.20, 0.18),
        factory("Ice",          "Bright symmetric odd-partial glass geometry",        11, "Crystal", 0.78, 0.36, 0.40, 0.16, 0.60, 0.44, 0.48, 0.28, 0.68, 0.56, 0.74, 0.12, LfoTarget::Morph,   0.18, 0.44),
        factory("Time",         "Sharp mineral pluck blooming into distant echo",     12, "Crystal", 0.74, 0.72, 0.44, 0.01, 0.74, 0.58, 0.64, 0.50, 0.92, 0.82, 0.72, 0.18, LfoTarget::Pitch,   0.16, 0.18),
        factory("Mica",         "Thin metallic phase-mod shimmer, tight and nimble",  13, "Crystal", 0.20, 0.08, 0.16, 0.07, 0.76, 0.65, 0.34, 0.59, 0.46, 0.34, 0.74, 0.06, LfoTarget::Tremolo, 0.40, 0.48),
        factory("Filament",     "Classic warm-to-bright saw thread with open decay",  14, "Crystal", 0.58, 0.46, 0.52, 0.34, 0.62, 0.48, 0.44, 0.24, 0.64, 0.50, 0.76, 0.16, LfoTarget::Filter,  0.14, 0.34),
    ]
}

pub fn load_all() -> Vec<SynthPreset> {
    let mut all = factory_presets();
    if let Ok(text) = fs::read_to_string(user_presets_path())
        && let Ok(mut user) = serde_json::from_str::<Vec<SynthPreset>>(&text)
    {
        for p in &mut user {
            p.is_factory = false;
        }
        all.extend(user);
    }
    all
}

pub fn is_factory_name(name: &str) -> bool {
    factory_presets()
        .iter()
        .any(|p| p.name.eq_ignore_ascii_case(name.trim()))
}

pub fn save_user_preset(preset: &SynthPreset) -> Result<(), String> {
    let path = user_presets_path();
    save_user_preset_at(&path, preset)
}

pub fn delete_user_preset(name: &str) -> Result<bool, String> {
    let path = user_presets_path();
    delete_user_preset_at(&path, name)
}

pub fn save_user_preset_at(path: &std::path::Path, preset: &SynthPreset) -> Result<(), String> {
    if is_factory_name(&preset.name) {
        return Err("Built-in preset names are protected.".into());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut existing: Vec<SynthPreset> = fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    existing.retain(|p| !p.name.eq_ignore_ascii_case(&preset.name));
    let mut saved = preset.clone();
    saved.is_factory = false;
    existing.push(saved);

    write_atomic(path, &serde_json::to_string_pretty(&existing).map_err(|e| e.to_string())?)
}

pub fn delete_user_preset_at(path: &std::path::Path, name: &str) -> Result<bool, String> {
    let Ok(text) = fs::read_to_string(path) else {
        return Ok(false);
    };
    let Ok(mut existing) = serde_json::from_str::<Vec<SynthPreset>>(&text) else {
        return Ok(false);
    };
    let before = existing.len();
    existing.retain(|p| !p.name.eq_ignore_ascii_case(name));
    if existing.len() == before {
        return Ok(false);
    }
    write_atomic(path, &serde_json::to_string_pretty(&existing).map_err(|e| e.to_string())?)?;
    Ok(true)
}

pub(crate) fn write_atomic(path: &std::path::Path, content: &str) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, content).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn factory_has_15_unique_presets() {
        let presets = factory_presets();
        assert_eq!(presets.len(), 15);
        for (i, p) in presets.iter().enumerate() {
            assert_eq!(p.wavetable_idx, i as u32);
            assert!(p.is_factory);
        }
        assert_eq!(presets[DEFAULT_PRESET_IDX].name, "Memory");
        assert_eq!(presets[DEFAULT_PRESET_IDX].family, "Expanse");
    }

    #[test]
    fn atomic_save_and_delete_user_preset() {
        let tmp = std::env::temp_dir().join("muzoink-s1-preset-test.json");
        let _ = fs::remove_file(&tmp);

        let mut p = factory_presets()[0].clone();
        p.name = "Morning Dew Test".into();
        p.is_factory = false;
        save_user_preset_at(&tmp, &p).unwrap();

        let text = fs::read_to_string(&tmp).unwrap();
        let loaded: Vec<SynthPreset> = serde_json::from_str(&text).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Morning Dew Test");
        assert!(!loaded[0].is_factory);

        let removed = delete_user_preset_at(&tmp, "Morning Dew Test").unwrap();
        assert!(removed);
        let _ = fs::remove_file(&tmp);
    }
}
