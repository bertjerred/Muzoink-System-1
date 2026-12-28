//! Real-time-safe polyphonic wavetable synthesizer engine for Muzoink System 1.
//!
//! Shares System 2's RT-safe design:
//! - Hard separation between UI and audio callback
//! - Lock-free `rtrb` ring buffer for MIDI/UI note events
//! - `AtomicU32` relaxed parameter slots for continuous controls
//! - Coalesced telemetry snapshot polled by the UI

pub mod fx;
pub mod wavetable;

use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::atomic::{AtomicU32, Ordering};

use fx::{clamp01, CanyonFdnReverb, FastRng, GentleSvfLpf, PingPongTapeEcho};
use wavetable::{build_bank, MacroFamily, Wavetable};

pub const MAX_VOICES: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum LfoTarget {
    Filter = 0,
    Pitch = 1,
    Tremolo = 2,
    Morph = 3,
}

impl LfoTarget {
    pub const ALL: [Self; 4] = [Self::Filter, Self::Pitch, Self::Tremolo, Self::Morph];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Filter => "Filter Drift",
            Self::Pitch => "Tape Wobble",
            Self::Tremolo => "Stereo Breath",
            Self::Morph => "Wave Morph",
        }
    }

    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Pitch,
            2 => Self::Tremolo,
            3 => Self::Morph,
            _ => Self::Filter,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub enum SynthEvent {
    NoteOn { note: u8, velocity: u8 },
    NoteOff { note: u8 },
    AllNotesOff,
    Sustain(bool),
    ModWheel(u8),
    ChannelVolume(u8),
}

/// Atomic parameter bank shared safely between UI and audio thread.
pub struct SharedParams {
    pub wavetable_idx: AtomicU32,
    pub cutoff: AtomicU32,
    pub morph: AtomicU32,
    pub detune: AtomicU32,
    pub attack: AtomicU32,
    pub release: AtomicU32,
    pub echo_time: AtomicU32,
    pub echo_feedback: AtomicU32,
    pub echo_mix: AtomicU32,
    pub reverb_decay: AtomicU32,
    pub reverb_mix: AtomicU32,
    pub master_volume: AtomicU32,
    pub grain: AtomicU32,
    pub lfo_target: AtomicU32,
    pub lfo_rate: AtomicU32,
    pub lfo_depth: AtomicU32,

    // Telemetry written by audio thread, read by UI
    pub peak_l: AtomicU32,
    pub peak_r: AtomicU32,
    pub active_voices: AtomicU32,
    pub sample_rate: AtomicU32,
    pub buffer_frames: AtomicU32,
    pub xrun_count: AtomicU32,
    pub midi_activity_count: AtomicU32,
    pub last_cc_packed: AtomicU32,
    pub sustain_down: AtomicU32,
    pub audio_ready: AtomicU32,
    pub lfo_phase: AtomicU32,
}

impl Default for SharedParams {
    fn default() -> Self {
        Self {
            wavetable_idx: AtomicU32::new(0),
            cutoff: AtomicU32::new(0.48_f32.to_bits()),
            morph: AtomicU32::new(0.32_f32.to_bits()),
            detune: AtomicU32::new(0.28_f32.to_bits()),
            attack: AtomicU32::new(0.38_f32.to_bits()),
            release: AtomicU32::new(0.54_f32.to_bits()),
            echo_time: AtomicU32::new(0.42_f32.to_bits()),
            echo_feedback: AtomicU32::new(0.38_f32.to_bits()),
            echo_mix: AtomicU32::new(0.22_f32.to_bits()),
            reverb_decay: AtomicU32::new(0.68_f32.to_bits()),
            reverb_mix: AtomicU32::new(0.64_f32.to_bits()),
            master_volume: AtomicU32::new(0.82_f32.to_bits()),
            grain: AtomicU32::new(0.16_f32.to_bits()),
            lfo_target: AtomicU32::new(LfoTarget::Filter as u32),
            lfo_rate: AtomicU32::new(0.18_f32.to_bits()),
            lfo_depth: AtomicU32::new(0.22_f32.to_bits()),

            peak_l: AtomicU32::new(0.0_f32.to_bits()),
            peak_r: AtomicU32::new(0.0_f32.to_bits()),
            active_voices: AtomicU32::new(0),
            sample_rate: AtomicU32::new(48_000),
            buffer_frames: AtomicU32::new(0),
            xrun_count: AtomicU32::new(0),
            midi_activity_count: AtomicU32::new(0),
            last_cc_packed: AtomicU32::new(0),
            sustain_down: AtomicU32::new(0),
            audio_ready: AtomicU32::new(0),
            lfo_phase: AtomicU32::new(0.0_f32.to_bits()),
        }
    }
}

impl SharedParams {
    #[inline]
    pub fn store_f32(slot: &AtomicU32, v: f32) {
        slot.store(clamp01(v).to_bits(), Ordering::Relaxed);
    }

    #[inline]
    pub fn load_f32(slot: &AtomicU32) -> f32 {
        f32::from_bits(slot.load(Ordering::Relaxed))
    }

    pub fn read_telemetry(&self) -> TelemetrySnapshot {
        TelemetrySnapshot {
            peak_l: Self::load_f32(&self.peak_l),
            peak_r: Self::load_f32(&self.peak_r),
            active_voices: self.active_voices.load(Ordering::Relaxed),
            sample_rate: self.sample_rate.load(Ordering::Relaxed),
            buffer_frames: self.buffer_frames.load(Ordering::Relaxed),
            xrun_count: self.xrun_count.load(Ordering::Relaxed),
            midi_activity_count: self.midi_activity_count.load(Ordering::Relaxed),
            sustain_down: self.sustain_down.load(Ordering::Relaxed) != 0,
            audio_ready: self.audio_ready.load(Ordering::Acquire) != 0,
            lfo_phase: Self::load_f32(&self.lfo_phase),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TelemetrySnapshot {
    pub peak_l: f32,
    pub peak_r: f32,
    pub active_voices: u32,
    pub sample_rate: u32,
    pub buffer_frames: u32,
    pub xrun_count: u32,
    pub midi_activity_count: u32,
    pub sustain_down: bool,
    pub audio_ready: bool,
    pub lfo_phase: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum EnvStage {
    Idle,
    Attack,
    Sustain,
    Release,
}

#[derive(Debug, Clone)]
struct Voice {
    active: bool,
    held_by_key: bool,
    note: u8,
    age: u64,
    velocity: f32,
    env: f32,
    stage: EnvStage,
    phase_a: f32,
    phase_b: f32,
    sub_phase: f32,
    pan: f32,
    base_hz: f32,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            active: false,
            held_by_key: false,
            note: 0,
            age: 0,
            velocity: 0.8,
            env: 0.0,
            stage: EnvStage::Idle,
            phase_a: 0.0,
            phase_b: 0.0,
            sub_phase: 0.0,
            pan: 0.0,
            base_hz: 440.0,
        }
    }
}

/// Pure, audio-thread-owned wavetable synth engine.
pub struct SynthEngine {
    bank: Vec<Wavetable>,
    voices: [Voice; MAX_VOICES],
    voice_counter: u64,
    rng: FastRng,
    sustain_held: bool,
    mod_wheel_offset: f32,
    channel_vol_scale: f32,
    lpf_l: GentleSvfLpf,
    lpf_r: GentleSvfLpf,
    bp_l: GentleSvfLpf,
    bp_r: GentleSvfLpf,
    filter_env: f32,
    smoothed_cutoff: f32,
    lfo_phase: f32,
    air_lp_l: f32,
    air_lp_r: f32,
    air_hp_l: f32,
    air_hp_r: f32,
    dust_env: f32,
    dust_pan: f32,
    dust_lp: f32,
    echo: PingPongTapeEcho,
    reverb: CanyonFdnReverb,
    sample_rate: f32,
}

impl SynthEngine {
    pub fn new(sample_rate: f32) -> Self {
        let mut engine = Self {
            bank: build_bank(),
            voices: std::array::from_fn(|_| Voice::default()),
            voice_counter: 0,
            rng: FastRng::default(),
            sustain_held: false,
            mod_wheel_offset: 0.0,
            channel_vol_scale: 1.0,
            lpf_l: GentleSvfLpf::default(),
            lpf_r: GentleSvfLpf::default(),
            bp_l: GentleSvfLpf::default(),
            bp_r: GentleSvfLpf::default(),
            filter_env: 0.0,
            smoothed_cutoff: 1200.0,
            lfo_phase: 0.0,
            air_lp_l: 0.0,
            air_lp_r: 0.0,
            air_hp_l: 0.0,
            air_hp_r: 0.0,
            dust_env: 0.0,
            dust_pan: 0.5,
            dust_lp: 0.0,
            echo: PingPongTapeEcho::default(),
            reverb: CanyonFdnReverb::default(),
            sample_rate: sample_rate.max(8_000.0),
        };
        engine.prepare(sample_rate);
        engine
    }

    pub fn prepare(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8_000.0);
        self.echo.prepare(self.sample_rate);
        self.reverb.prepare(self.sample_rate);
    }

    pub fn handle_event(&mut self, ev: SynthEvent, shared: &SharedParams) {
        match ev {
            SynthEvent::NoteOn { note, velocity } => {
                if velocity == 0 {
                    self.note_off(note);
                } else {
                    self.note_on(note, velocity);
                }
            }
            SynthEvent::NoteOff { note } => self.note_off(note),
            SynthEvent::AllNotesOff => self.all_notes_off(shared),
            SynthEvent::Sustain(down) => self.set_sustain(down, shared),
            SynthEvent::ModWheel(val) => {
                self.mod_wheel_offset = (val as f32 / 127.0) * 0.45;
            }
            SynthEvent::ChannelVolume(val) => {
                self.channel_vol_scale = val as f32 / 127.0;
            }
        }
    }

    fn note_on(&mut self, note: u8, velocity: u8) {
        // Retrigger existing note, else free voice, else steal oldest.
        let target_idx = self
            .voices
            .iter()
            .position(|v| v.active && v.note == note)
            .or_else(|| self.voices.iter().position(|v| !v.active))
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.age)
                    .map(|(i, _)| i)
                    .unwrap_or(0)
            });

        self.voice_counter += 1;
        let age = self.voice_counter;
        let v = &mut self.voices[target_idx];
        v.active = true;
        v.held_by_key = true;
        v.note = note;
        v.age = age;
        v.velocity = velocity as f32 / 127.0;
        v.base_hz = midi_to_hz(note as f32);
        v.stage = EnvStage::Attack;

        let norm_note = ((note as f32 - 36.0) / 48.0).clamp(0.0, 1.0);
        v.pan = (norm_note * 2.0 - 1.0) * 0.62;

        if v.env <= 0.0001 {
            v.phase_a = 0.0;
            v.phase_b = 0.27;
            v.sub_phase = 0.0;
        }
        // Trigger crisp attack filter ping (used expressively by Crystal family)
        self.filter_env = 1.0;
    }

    fn note_off(&mut self, note: u8) {
        for v in &mut self.voices {
            if v.active && v.note == note {
                v.held_by_key = false;
                if !self.sustain_held && v.stage != EnvStage::Release {
                    v.stage = EnvStage::Release;
                }
            }
        }
    }

    fn set_sustain(&mut self, down: bool, shared: &SharedParams) {
        self.sustain_held = down;
        shared
            .sustain_down
            .store(u32::from(down), Ordering::Relaxed);
        if !down {
            for v in &mut self.voices {
                if v.active && !v.held_by_key && v.stage != EnvStage::Release {
                    v.stage = EnvStage::Release;
                }
            }
        }
    }

    fn all_notes_off(&mut self, shared: &SharedParams) {
        self.sustain_held = false;
        shared.sustain_down.store(0, Ordering::Relaxed);
        for v in &mut self.voices {
            v.held_by_key = false;
            if v.active {
                v.stage = EnvStage::Release;
            }
        }
    }

    /// Render interleaved output samples (zero allocations).
    pub fn render_block(&mut self, out: &mut [f32], channels: usize, shared: &SharedParams) {
        if channels == 0 {
            return;
        }
        let _denormal = ScopedDenormalDisable::new();
        let frames = out.len() / channels;
        let sr = self.sample_rate;

        let wt_idx = (shared.wavetable_idx.load(Ordering::Relaxed) as usize)
            .min(self.bank.len().saturating_sub(1));
        let master_vol = SharedParams::load_f32(&shared.master_volume) * self.channel_vol_scale;
        let cutoff_base = clamp01(SharedParams::load_f32(&shared.cutoff) + self.mod_wheel_offset);
        let morph_base = SharedParams::load_f32(&shared.morph);
        let detune_norm = SharedParams::load_f32(&shared.detune);
        let attack_norm = SharedParams::load_f32(&shared.attack);
        let release_norm = SharedParams::load_f32(&shared.release);
        let echo_time = 0.08 + SharedParams::load_f32(&shared.echo_time) * 1.12;
        let echo_fb = SharedParams::load_f32(&shared.echo_feedback) * 0.86;
        let echo_mix = SharedParams::load_f32(&shared.echo_mix);
        let decay_norm = SharedParams::load_f32(&shared.reverb_decay);
        let rev_mix = SharedParams::load_f32(&shared.reverb_mix);
        let grain_amount = SharedParams::load_f32(&shared.grain);
        let lfo_rate_norm = SharedParams::load_f32(&shared.lfo_rate);
        let lfo_depth = SharedParams::load_f32(&shared.lfo_depth);
        let lfo_target = LfoTarget::from_u32(shared.lfo_target.load(Ordering::Relaxed));

        // Exponential LFO rate: 0.05 Hz (20s glacial drift) .. 4.0 Hz
        let lfo_hz = 0.05 * 80.0_f32.powf(lfo_rate_norm);
        let lfo_inc = lfo_hz / sr;

        let detune_ratio = 2.0_f32.powf((detune_norm * 18.0) / 1200.0);
        let attack_sec = 0.006 + attack_norm * 3.8;
        let attack_rate = 1.0 / (attack_sec * sr);
        let release_sec = 0.16 + release_norm * 7.84;
        let release_mul = (-4.6 / (release_sec * sr)).exp();
        let rt60 = 0.8 + decay_norm * 11.2;

        let air_lp_alpha = 1.0 - (-TAU * 1050.0 / sr).exp();
        let air_hp_alpha = 1.0 - (-TAU * 360.0 / sr).exp();
        let dust_decay_mul = (-4.6 / (0.0045 * sr)).exp();
        let filter_env_decay_mul = (-4.6 / (0.16 * sr)).exp();

        self.reverb.set_decay_seconds(rt60);
        let table = &self.bank[wt_idx];
        let family = table.family;

        let mut block_peak_l = 0.0_f32;
        let mut block_peak_r = 0.0_f32;
        let mut alive_count = 0_u32;

        for frame_idx in 0..frames {
            self.lfo_phase += lfo_inc;
            if self.lfo_phase >= 1.0 {
                self.lfo_phase -= 1.0;
            }
            let lfo_sin = (TAU * self.lfo_phase).sin();

            let pitch_mul = if lfo_target == LfoTarget::Pitch && lfo_depth > 0.0001 {
                let cents = lfo_sin * lfo_depth * 38.0;
                2.0_f32.powf(cents / 1200.0)
            } else {
                1.0
            };

            let active_morph = if lfo_target == LfoTarget::Morph && lfo_depth > 0.0001 {
                clamp01(morph_base + lfo_sin * lfo_depth * 0.45)
            } else {
                morph_base
            };

            let mut dry_l = 0.0_f32;
            let mut dry_r = 0.0_f32;
            let mut env_sum = 0.0_f32;
            let mut active_this_sample = 0_u32;

            for v in &mut self.voices {
                if !v.active {
                    continue;
                }

                match v.stage {
                    EnvStage::Attack => {
                        v.env += attack_rate;
                        if v.env >= 1.0 {
                            v.env = 1.0;
                            v.stage = EnvStage::Sustain;
                        }
                    }
                    EnvStage::Release => {
                        v.env *= release_mul;
                        if v.env < 0.0004 {
                            v.env = 0.0;
                            v.active = false;
                            v.stage = EnvStage::Idle;
                            continue;
                        }
                    }
                    EnvStage::Sustain => {}
                    EnvStage::Idle => continue,
                }

                active_this_sample += 1;
                env_sum += v.env * v.velocity;

                let inc_a = (v.base_hz * pitch_mul) / sr;
                let inc_b = (v.base_hz * pitch_mul * detune_ratio) / sr;
                v.phase_a += inc_a;
                if v.phase_a >= 1.0 {
                    v.phase_a -= 1.0;
                }
                v.phase_b += inc_b;
                if v.phase_b >= 1.0 {
                    v.phase_b -= 1.0;
                }
                v.sub_phase += inc_a * 0.5;
                if v.sub_phase >= 1.0 {
                    v.sub_phase -= 1.0;
                }

                let shaped_env = v.env * v.env * (3.0 - 2.0 * v.env);
                let s_a = table.sample(v.phase_a, active_morph);
                let s_b = table.sample(v.phase_b, active_morph);
                let mut voice_mix = 0.52 * s_a + 0.48 * s_b;

                // Organic family signature: continuous dark cinematic -12 st sub-harmonic body
                // (slow bowed-cello warmth blended smoothly with Grain — zero bouncing notes).
                if family == MacroFamily::Organic {
                    let sub_sine = (TAU * v.sub_phase).sin();
                    let sub_tri = 1.0 - 4.0 * (v.sub_phase - 0.5).abs();
                    let sub_blend = 0.65 * sub_sine + 0.35 * sub_tri;
                    let sub_gain = 0.22 + grain_amount * 0.34;
                    voice_mix = voice_mix * 0.86 + sub_blend * sub_gain;
                }

                let sample = voice_mix * (shaped_env * v.velocity * 0.24);

                let angle = (v.pan * 0.5 + 0.5) * FRAC_PI_2;
                dry_l += sample * angle.cos();
                dry_r += sample * angle.sin();
            }

            alive_count = active_this_sample;

            // Key-coupled breathy air (360..1050 Hz) + sparse warm film dust flecks
            if grain_amount > 0.001 {
                let breath_mod = 0.72 + 0.28 * lfo_sin;
                let breath_scale = env_sum.min(2.2) * grain_amount * 0.026 * breath_mod;
                let n_l = self.rng.next_signed();
                let n_r = self.rng.next_signed();
                self.air_lp_l += air_lp_alpha * (n_l - self.air_lp_l);
                self.air_lp_r += air_lp_alpha * (n_r - self.air_lp_r);
                self.air_hp_l += air_hp_alpha * (self.air_lp_l - self.air_hp_l);
                self.air_hp_r += air_hp_alpha * (self.air_lp_r - self.air_hp_r);
                dry_l += (self.air_lp_l - self.air_hp_l) * breath_scale;
                dry_r += (self.air_lp_r - self.air_hp_r) * breath_scale;

                let dust_threshold = (grain_amount * grain_amount * 75_000.0) as u32;
                if self.rng.next_u32() < dust_threshold {
                    self.dust_env = 0.20 + 0.80 * self.rng.next_signed().abs();
                    self.dust_pan = 0.5 + 0.45 * self.rng.next_signed();
                }
                self.dust_env *= dust_decay_mul;
                let dust_sample =
                    self.dust_env * self.rng.next_signed() * grain_amount * 0.055;
                self.dust_lp += 0.16 * (dust_sample - self.dust_lp);
                dry_l += self.dust_lp * (1.0 - self.dust_pan);
                dry_r += self.dust_lp * self.dust_pan;
            }

            // Family-shaped Chamberlin SVF filtering:
            // - Expanse: parallel low-pass + soft moving band-pass liquid halo
            // - Organic: warm relaxed low-pass
            // - Crystal: crisp attack filter-envelope "ping" with livelier resonance
            self.filter_env *= filter_env_decay_mul;
            let lfo_cut = if lfo_target == LfoTarget::Filter {
                lfo_sin * lfo_depth * 0.32
            } else {
                0.0
            };
            let env_ping = if family == MacroFamily::Crystal {
                self.filter_env * 0.34
            } else {
                0.0
            };
            let mod_cutoff = clamp01(cutoff_base + lfo_cut + env_ping);
            let target_cutoff = 200.0 * 45.0_f32.powf(mod_cutoff);
            self.smoothed_cutoff += if family == MacroFamily::Crystal {
                0.012 * (target_cutoff - self.smoothed_cutoff)
            } else {
                0.004 * (target_cutoff - self.smoothed_cutoff)
            };
            let q_damp = match family {
                MacroFamily::Crystal => 0.58,
                MacroFamily::Expanse => 0.72,
                MacroFamily::Organic => 0.92,
            };
            let mut filt_l = self.lpf_l.process(dry_l, self.smoothed_cutoff, sr, q_damp);
            let mut filt_r = self.lpf_r.process(dry_r, self.smoothed_cutoff, sr, q_damp);

            if family == MacroFamily::Expanse {
                let bp_norm = clamp01(0.32 + active_morph * 0.42 + lfo_sin * 0.14);
                let bp_hz = 320.0 * 14.0_f32.powf(bp_norm);
                let (_, bp_out_l) = self.bp_l.process_lp_bp(dry_l, bp_hz, sr, 0.50);
                let (_, bp_out_r) = self.bp_r.process_lp_bp(dry_r, bp_hz, sr, 0.50);
                filt_l += bp_out_l * 0.24;
                filt_r += bp_out_r * 0.24;
            }

            // Stereo Breath / Autopan LFO
            let (post_l, post_r) = if lfo_target == LfoTarget::Tremolo && lfo_depth > 0.0001 {
                let pan_l = 1.0 - lfo_depth * 0.45 * (0.5 + 0.5 * lfo_sin);
                let pan_r = 1.0 - lfo_depth * 0.45 * (0.5 - 0.5 * lfo_sin);
                (filt_l * pan_l, filt_r * pan_r)
            } else {
                (filt_l, filt_r)
            };

            // Stereo ping-pong tape echo -> 8-channel canyon FDN reverb
            let (echo_l, echo_r) =
                self.echo
                    .process_sample(post_l, post_r, echo_time, echo_fb, echo_mix);
            let (wet_l, wet_r) = self.reverb.process_sample(echo_l, echo_r);

            let dry_gain = 1.0 - rev_mix * 0.52;
            let wet_gain = rev_mix * 1.15;
            // Clean ~6 dB linear headroom before soft limiter (from System 2 refinement)
            let pre_limit_l = (echo_l * dry_gain + wet_l * wet_gain) * 0.55;
            let pre_limit_r = (echo_r * dry_gain + wet_r * wet_gain) * 0.55;
            let mixed_l = pre_limit_l.tanh() * master_vol * 0.85;
            let mixed_r = pre_limit_r.tanh() * master_vol * 0.85;

            let base = frame_idx * channels;
            out[base] = mixed_l;
            if channels > 1 {
                out[base + 1] = mixed_r;
            }
            for ch in 2..channels {
                out[base + ch] = 0.0;
            }

            block_peak_l = block_peak_l.max(mixed_l.abs());
            block_peak_r = block_peak_r.max(mixed_r.abs());
        }

        let prev_l = SharedParams::load_f32(&shared.peak_l);
        let prev_r = SharedParams::load_f32(&shared.peak_r);
        shared
            .peak_l
            .store(block_peak_l.max(prev_l * 0.86).to_bits(), Ordering::Relaxed);
        shared
            .peak_r
            .store(block_peak_r.max(prev_r * 0.86).to_bits(), Ordering::Relaxed);
        shared.active_voices.store(alive_count, Ordering::Relaxed);
        shared
            .lfo_phase
            .store(self.lfo_phase.to_bits(), Ordering::Relaxed);
    }
}

#[inline]
fn midi_to_hz(note: f32) -> f32 {
    440.0 * 2.0_f32.powf((note - 69.0) / 12.0)
}

/// Hardware denormal suppression (FTZ + DAZ) on x86_64 so decaying feedback tails
/// never cause 10-100x subnormal CPU spikes.
struct ScopedDenormalDisable {
    #[cfg(target_arch = "x86_64")]
    saved_mxcsr: u32,
}

impl ScopedDenormalDisable {
    #[inline]
    fn new() -> Self {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            let mut saved: u32 = 0;
            std::arch::asm!(
                "stmxcsr [{}]",
                in(reg) &mut saved,
                options(nostack, preserves_flags),
            );
            let updated = saved | 0x8040; // FTZ (0x8000) | DAZ (0x0040)
            std::arch::asm!(
                "ldmxcsr [{}]",
                in(reg) &updated,
                options(nostack, readonly, preserves_flags),
            );
            return Self { saved_mxcsr: saved };
        }
        #[cfg(not(target_arch = "x86_64"))]
        Self {}
    }
}

impl Drop for ScopedDenormalDisable {
    #[inline]
    fn drop(&mut self) {
        #[cfg(target_arch = "x86_64")]
        unsafe {
            std::arch::asm!(
                "ldmxcsr [{}]",
                in(reg) &self.saved_mxcsr,
                options(nostack, readonly, preserves_flags),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_engine_outputs_silence() {
        let shared = SharedParams::default();
        let mut engine = SynthEngine::new(48_000.0);
        let mut buf = vec![0.0_f32; 512 * 2];
        engine.render_block(&mut buf, 2, &shared);
        let peak = buf.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        assert_eq!(peak, 0.0, "idle engine should stay completely silent");
    }

    #[test]
    fn note_on_chord_produces_clean_finite_headroom() {
        let shared = SharedParams::default();
        let mut engine = SynthEngine::new(48_000.0);
        for note in [48, 55, 60, 64, 67] {
            engine.handle_event(SynthEvent::NoteOn { note, velocity: 100 }, &shared);
        }
        let mut buf = vec![0.0_f32; 512 * 2];
        let mut peak = 0.0_f32;
        for _ in 0..200 {
            engine.render_block(&mut buf, 2, &shared);
            for &s in &buf {
                assert!(s.is_finite(), "DSP produced non-finite sample");
                peak = peak.max(s.abs());
            }
        }
        assert!(peak > 0.05, "chord should be clearly audible (peak={peak})");
        assert!(peak <= 0.90, "soft limiter should preserve headroom (peak={peak})");
        assert_eq!(shared.active_voices.load(Ordering::Relaxed), 5);
    }
}
