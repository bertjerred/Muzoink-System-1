//! Pre-allocated, RT-safe DSP primitives ported directly from Muzoink System 2's
//! `SynthEngine.cpp` into pure Rust. Zero allocations inside `process_sample`.

use std::f32::consts::{PI, TAU};

#[inline]
pub fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

/// Fast lock-free xorshift32 PRNG for breathy air & sparse warm dust flecks.
#[derive(Debug, Clone)]
pub struct FastRng {
    state: u32,
}

impl Default for FastRng {
    fn default() -> Self {
        Self { state: 0x9E37_79B9 }
    }
}

impl FastRng {
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        x
    }

    #[inline]
    pub fn next_signed(&mut self) -> f32 {
        ((self.next_u32() & 0x00FF_FFFF) as f32 / (0x0080_0000 as f32)) - 1.0
    }
}

/// Lightweight 2-pole resonant Chamberlin SVF low-pass filter (RT-safe).
#[derive(Debug, Default, Clone)]
pub struct GentleSvfLpf {
    low: f32,
    band: f32,
}

impl GentleSvfLpf {
    #[inline]
    pub fn process(&mut self, x: f32, cutoff_hz: f32, sr: f32, q_damp: f32) -> f32 {
        self.process_lp_bp(x, cutoff_hz, sr, q_damp).0
    }

    #[inline]
    pub fn process_lp_bp(&mut self, x: f32, cutoff_hz: f32, sr: f32, q_damp: f32) -> (f32, f32) {
        let f = (2.0 * (PI * cutoff_hz.min(sr * 0.22) / sr).sin()).clamp(0.001, 0.72);
        self.low += f * self.band;
        let high = x - self.low - q_damp * self.band;
        self.band = (self.band + f * high).clamp(-2.5, 2.5);
        (self.low, self.band)
    }
}

/// Warm stereo ping-pong tape echo (pre-allocated in `prepare()`, RT-safe in `process_sample()`).
#[derive(Debug, Clone)]
pub struct PingPongTapeEcho {
    sr: f32,
    max_delay_samples: usize,
    write_pos: usize,
    smoothed_delay_samples: f32,
    damp_alpha: f32,
    lp_l: f32,
    lp_r: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
}

impl Default for PingPongTapeEcho {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            max_delay_samples: 0,
            write_pos: 0,
            smoothed_delay_samples: 18_000.0,
            damp_alpha: 0.25,
            lp_l: 0.0,
            lp_r: 0.0,
            buf_l: Vec::new(),
            buf_r: Vec::new(),
        }
    }
}

impl PingPongTapeEcho {
    pub fn prepare(&mut self, sample_rate: f32) {
        self.sr = sample_rate.max(8_000.0);
        self.max_delay_samples = (self.sr * 1.4) as usize + 16;
        self.buf_l.clear();
        self.buf_l.resize(self.max_delay_samples, 0.0);
        self.buf_r.clear();
        self.buf_r.resize(self.max_delay_samples, 0.0);
        self.write_pos = 0;
        self.smoothed_delay_samples = self.sr * 0.42;
        self.lp_l = 0.0;
        self.lp_r = 0.0;
        self.damp_alpha = 1.0 - (-TAU * 2600.0 / self.sr).exp();
    }

    #[inline]
    pub fn process_sample(
        &mut self,
        in_l: f32,
        in_r: f32,
        delay_sec: f32,
        feedback: f32,
        mix: f32,
    ) -> (f32, f32) {
        if self.buf_l.is_empty() {
            return (in_l, in_r);
        }

        let target_samples = (delay_sec * self.sr).clamp(
            self.sr * 0.04,
            (self.max_delay_samples.saturating_sub(4)) as f32,
        );
        self.smoothed_delay_samples += 0.0005 * (target_samples - self.smoothed_delay_samples);

        let tap_l = read_linear(&self.buf_l, self.write_pos, self.smoothed_delay_samples);
        let tap_r = read_linear(&self.buf_r, self.write_pos, self.smoothed_delay_samples);

        self.lp_l += self.damp_alpha * (tap_l - self.lp_l);
        self.lp_r += self.damp_alpha * (tap_r - self.lp_r);

        let fb = feedback.clamp(0.0, 0.86);
        let mono_in = 0.5 * (in_l + in_r);

        self.buf_l[self.write_pos] = mono_in * 0.65 + in_l * 0.35 + self.lp_r * fb;
        self.buf_r[self.write_pos] = self.lp_l * fb + in_r * 0.20;

        self.write_pos += 1;
        if self.write_pos >= self.max_delay_samples {
            self.write_pos = 0;
        }

        let m = clamp01(mix);
        (in_l + self.lp_l * m * 0.85, in_r + self.lp_r * m * 0.85)
    }
}

/// 8-channel modulated Householder FDN canyon reverb (zero allocations in `process_sample()`).
#[derive(Debug, Clone)]
pub struct CanyonFdnReverb {
    sr: f32,
    avg_delay_sec: f32,
    feedback_gain: f32,
    damp_alpha: f32,
    lines: [Vec<f32>; Self::CHANNELS],
    write_pos: [usize; Self::CHANNELS],
    base_delay_samples: [f32; Self::CHANNELS],
    mod_phase: [f32; Self::CHANNELS],
    mod_inc: [f32; Self::CHANNELS],
    lp_state: [f32; Self::CHANNELS],
}

impl Default for CanyonFdnReverb {
    fn default() -> Self {
        Self {
            sr: 48_000.0,
            avg_delay_sec: 0.08,
            feedback_gain: 0.9,
            damp_alpha: 0.3,
            lines: std::array::from_fn(|_| Vec::new()),
            write_pos: [0; Self::CHANNELS],
            base_delay_samples: [0.0; Self::CHANNELS],
            mod_phase: [0.0; Self::CHANNELS],
            mod_inc: [0.0; Self::CHANNELS],
            lp_state: [0.0; Self::CHANNELS],
        }
    }
}

impl CanyonFdnReverb {
    pub const CHANNELS: usize = 8;

    pub fn prepare(&mut self, sample_rate: f32) {
        const DELAY_MS: [f32; 8] = [43.7, 52.3, 61.9, 73.1, 85.3, 97.7, 111.3, 127.9];
        const MOD_HZ: [f32; 8] = [0.23, 0.29, 0.31, 0.37, 0.41, 0.43, 0.47, 0.53];

        self.sr = sample_rate.max(8_000.0);
        let mut avg_ms = 0.0;
        for c in 0..Self::CHANNELS {
            self.base_delay_samples[c] = self.sr * DELAY_MS[c] * 0.001;
            avg_ms += DELAY_MS[c];
            let max_len = (self.base_delay_samples[c] + self.sr * 0.012) as usize + 8;
            self.lines[c].clear();
            self.lines[c].resize(max_len, 0.0);
            self.write_pos[c] = 0;
            self.mod_phase[c] = (c as f32) * (TAU / Self::CHANNELS as f32);
            self.mod_inc[c] = TAU * MOD_HZ[c] / self.sr;
            self.lp_state[c] = 0.0;
        }
        self.avg_delay_sec = (avg_ms / Self::CHANNELS as f32) * 0.001;
        self.damp_alpha = 1.0 - (-TAU * 4200.0 / self.sr).exp();
        self.set_decay_seconds(6.8);
    }

    #[inline]
    pub fn set_decay_seconds(&mut self, rt60_seconds: f32) {
        let clamped = rt60_seconds.max(0.25);
        self.feedback_gain = 10.0_f32.powf(-3.0 * self.avg_delay_sec / clamped);
    }

    #[inline]
    pub fn process_sample(&mut self, in_l: f32, in_r: f32) -> (f32, f32) {
        let mut delayed = [0.0_f32; Self::CHANNELS];
        let mut sum = 0.0_f32;

        for c in 0..Self::CHANNELS {
            self.mod_phase[c] += self.mod_inc[c];
            if self.mod_phase[c] >= TAU {
                self.mod_phase[c] -= TAU;
            }

            let mod_samples = self.mod_phase[c].sin() * (0.0014 * self.sr);
            let raw = read_linear(
                &self.lines[c],
                self.write_pos[c],
                self.base_delay_samples[c] + mod_samples,
            );

            self.lp_state[c] += self.damp_alpha * (raw - self.lp_state[c]);
            delayed[c] = self.lp_state[c];
            sum += delayed[c];
        }

        let householder = (2.0 / Self::CHANNELS as f32) * sum;
        let mono_in = 0.5 * (in_l + in_r);
        let mut wet_l = 0.0_f32;
        let mut wet_r = 0.0_f32;

        for c in 0..Self::CHANNELS {
            let is_odd = (c & 1) == 1;
            let side_sign = if is_odd { -1.0 } else { 1.0 };
            let side_in = if is_odd { in_r } else { in_l };
            let injected = mono_in * 0.35 + side_in * 0.15 * side_sign;
            let next = injected + (delayed[c] - householder) * self.feedback_gain;

            let buf = &mut self.lines[c];
            buf[self.write_pos[c]] = next;
            self.write_pos[c] += 1;
            if self.write_pos[c] >= buf.len() {
                self.write_pos[c] = 0;
            }

            if is_odd {
                wet_r += delayed[c];
            } else {
                wet_l += delayed[c];
            }
        }

        const NORM: f32 = 0.35;
        (wet_l * NORM, wet_r * NORM)
    }
}

#[inline]
fn read_linear(buf: &[f32], write_pos: usize, offset_samples: f32) -> f32 {
    let len = buf.len();
    if len == 0 {
        return 0.0;
    }
    let size = len as f32;
    let mut read_pos = write_pos as f32 - offset_samples;
    while read_pos < 0.0 {
        read_pos += size;
    }
    while read_pos >= size {
        read_pos -= size;
    }

    let i0 = read_pos as usize;
    let i1 = if i0 + 1 < len { i0 + 1 } else { 0 };
    let frac = read_pos - i0 as f32;
    buf[i0] + frac * (buf[i1] - buf[i0])
}
