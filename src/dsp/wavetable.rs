//! Curated 15-table macro/microscopy wavetable bank.
//!
//! Each wavetable is a 4-frame stack of 512-sample single-cycle waveforms,
//! synthesized from musical harmonic recipes (DC-removed and peak-normalized)
//! so every frame morphs smoothly and sounds clean across the keyboard.

use std::f32::consts::TAU;

pub const TABLE_SIZE: usize = 512;
pub const FRAMES_PER_TABLE: usize = 4;
pub const WAVETABLE_COUNT: usize = 15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacroFamily {
    Expanse,
    Organic,
    Crystal,
}

impl MacroFamily {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Expanse => "Expanse",
            Self::Organic => "Organic",
            Self::Crystal => "Crystal",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Wavetable {
    pub id: &'static str,
    pub family: MacroFamily,
    /// `FRAMES_PER_TABLE` single-cycle waveforms, each `TABLE_SIZE` samples in `[-1, 1]`.
    pub frames: [[f32; TABLE_SIZE]; FRAMES_PER_TABLE],
}

impl Wavetable {
    /// Sample the wavetable with bilinear interpolation across frame position (`0..=1`)
    /// and phase (`0..1`, wraps automatically).
    #[inline]
    pub fn sample(&self, phase: f32, morph: f32) -> f32 {
        let p = phase.rem_euclid(1.0);
        let scaled_frame = morph.clamp(0.0, 1.0) * (FRAMES_PER_TABLE - 1) as f32;
        let f0 = (scaled_frame as usize).min(FRAMES_PER_TABLE - 1);
        let f1 = (f0 + 1).min(FRAMES_PER_TABLE - 1);
        let f_frac = scaled_frame - f0 as f32;

        let s0 = sample_frame(&self.frames[f0], p);
        if f0 == f1 {
            s0
        } else {
            let s1 = sample_frame(&self.frames[f1], p);
            s0 + f_frac * (s1 - s0)
        }
    }
}

#[inline]
fn sample_frame(frame: &[f32; TABLE_SIZE], phase: f32) -> f32 {
    let pos = phase * TABLE_SIZE as f32;
    let i0 = (pos as usize) & (TABLE_SIZE - 1);
    let i1 = (i0 + 1) & (TABLE_SIZE - 1);
    let frac = pos - (i0 as f32);
    frame[i0] + frac * (frame[i1] - frame[i0])
}

/// Build a single DC-removed, peak-normalized cycle from `(harmonic, amp, phase_rad)` partials.
fn build_harmonic_frame(partials: &[(u32, f32, f32)]) -> [f32; TABLE_SIZE] {
    let mut out = [0.0_f32; TABLE_SIZE];
    for (i, slot) in out.iter_mut().enumerate() {
        let p = i as f32 / TABLE_SIZE as f32;
        let mut acc = 0.0_f32;
        for &(k, amp, phi) in partials {
            acc += amp * (TAU * k as f32 * p + phi).sin();
        }
        *slot = acc;
    }
    normalize_frame(&mut out);
    out
}

/// Build a single frame using a custom function over phase `[0, 1)`.
fn build_fn_frame(f: impl Fn(f32) -> f32) -> [f32; TABLE_SIZE] {
    let mut out = [0.0_f32; TABLE_SIZE];
    for (i, slot) in out.iter_mut().enumerate() {
        let p = i as f32 / TABLE_SIZE as f32;
        *slot = f(p);
    }
    normalize_frame(&mut out);
    out
}

fn normalize_frame(frame: &mut [f32; TABLE_SIZE]) {
    let mean = frame.iter().sum::<f32>() / TABLE_SIZE as f32;
    let mut peak = 0.0_f32;
    for s in frame.iter_mut() {
        *s -= mean;
        let a = s.abs();
        if a > peak {
            peak = a;
        }
    }
    if peak > 1e-6 {
        let inv = 1.0 / peak;
        for s in frame.iter_mut() {
            *s *= inv;
        }
    }
}

/// Build a harmonic progression where each frame tilts or shifts partials smoothly.
fn harmonic_stack<F>(mut recipe: F) -> [[f32; TABLE_SIZE]; FRAMES_PER_TABLE]
where
    F: FnMut(usize) -> Vec<(u32, f32, f32)>,
{
    std::array::from_fn(|f| build_harmonic_frame(&recipe(f)))
}

/// Generate all 15 built-in macro/microscopy wavetables with distinct harmonic silhouettes.
pub fn build_bank() -> Vec<Wavetable> {
    vec![
        // --- Family 1: Expanse ---
        // Anchor: pure intimate sine blooming gently into low even/odd warmth.
        Wavetable {
            id: "depths",
            family: MacroFamily::Expanse,
            frames: harmonic_stack(|f| match f {
                0 => vec![(1, 1.0, 0.0)],
                1 => vec![(1, 1.0, 0.0), (2, 0.22, 0.15)],
                2 => vec![(1, 0.92, 0.0), (2, 0.36, 0.25), (3, 0.14, 0.0)],
                _ => vec![(1, 0.85, 0.0), (2, 0.44, 0.35), (3, 0.22, 0.1), (4, 0.12, 0.2)],
            }),
        },
        // Hollow glassy shimmer: lighter fundamental with strong even/upper sheen.
        Wavetable {
            id: "winter",
            family: MacroFamily::Expanse,
            frames: harmonic_stack(|f| {
                let t = f as f32 / 3.0;
                vec![
                    (1, 0.48 - 0.12 * t, 0.0),
                    (2, 0.52 + 0.20 * t, t * 1.1),
                    (4, 0.24 + 0.36 * t, 0.7),
                    (5, 0.10 + 0.28 * t, 0.2),
                    (7, 0.04 + 0.24 * t, 0.9),
                    (8, 0.18 * t, 0.4),
                ]
            }),
        },
        // Deep liquid wavefold: smooth sine folds into syrupy multi-peak harmonics.
        Wavetable {
            id: "aurora",
            family: MacroFamily::Expanse,
            frames: std::array::from_fn(|f| {
                let fold = 1.0 + f as f32 * 0.85;
                build_fn_frame(|p| {
                    let s = (TAU * p).sin() * fold;
                    s.sin() + 0.30 * (TAU * 2.0 * p + 0.4 * f as f32).sin()
                })
            }),
        },
        // Hollow clarinet/flute odd partials (no even partials).
        Wavetable {
            id: "quartz",
            family: MacroFamily::Expanse,
            frames: harmonic_stack(|f| match f {
                0 => vec![(1, 0.85, 0.0), (3, 0.36, 0.0)],
                1 => vec![(1, 0.72, 0.0), (3, 0.58, 0.0), (5, 0.22, 0.0)],
                2 => vec![(1, 0.62, 0.0), (3, 0.62, 0.0), (5, 0.36, 0.1), (7, 0.16, 0.0)],
                _ => vec![
                    (1, 0.54, 0.0),
                    (3, 0.56, 0.0),
                    (5, 0.44, 0.1),
                    (7, 0.28, 0.0),
                    (9, 0.18, 0.2),
                ],
            }),
        },
        // Heavy low-register sediment wash with steep rolloff.
        Wavetable {
            id: "memory",
            family: MacroFamily::Expanse,
            frames: harmonic_stack(|f| {
                let max_h = 3 + f * 3;
                (1..=max_h as u32)
                    .map(|k| {
                        let w = if k <= 2 { 1.25 } else { 0.72 };
                        (k, w / (k as f32).powf(1.55), (k as f32) * 0.42)
                    })
                    .collect()
            }),
        },
        // --- Family 2: Organic ---
        // Earthy hollow reed: prominent 3rd/4th mid partials over modest fundamental.
        Wavetable {
            id: "solstice",
            family: MacroFamily::Organic,
            frames: harmonic_stack(|f| match f {
                0 => vec![(1, 0.55, 0.0), (3, 0.48, 0.4), (4, 0.24, 0.9)],
                1 => vec![(1, 0.48, 0.0), (2, 0.26, 0.2), (3, 0.62, 0.3), (5, 0.28, 0.7)],
                2 => vec![
                    (1, 0.42, 0.0),
                    (2, 0.34, 0.5),
                    (3, 0.52, 0.1),
                    (4, 0.38, 0.8),
                    (6, 0.24, 0.0),
                ],
                _ => vec![
                    (1, 0.38, 0.0),
                    (2, 0.30, 0.2),
                    (3, 0.46, 0.4),
                    (5, 0.42, 0.1),
                    (7, 0.28, 0.6),
                    (8, 0.18, 0.3),
                ],
            }),
        },
        // Sharper sweeping vocal formant across frames 0 -> 3.
        Wavetable {
            id: "mycelium",
            family: MacroFamily::Organic,
            frames: harmonic_stack(|f| {
                let center = 2.2 + f as f32 * 1.9;
                (1..=11u32)
                    .map(|k| {
                        let d = k as f32 - center;
                        let form = (-d * d * 0.62).exp();
                        let base = if k == 1 { 0.42 } else { 0.0 };
                        (k, base + 0.95 * form, (k as f32) * 0.35)
                    })
                    .collect()
            }),
        },
        // Windowed harmonic burst: breathy, soft-pulsed organic cluster.
        Wavetable {
            id: "homeward",
            family: MacroFamily::Organic,
            frames: std::array::from_fn(|f| {
                let mult = 3.0 + f as f32 * 1.5;
                let amt = 0.42 + f as f32 * 0.26;
                build_fn_frame(|p| {
                    let s = (std::f32::consts::PI * p).sin();
                    let env = s * s;
                    (TAU * p).sin() * 0.55 + (TAU * mult * p).sin() * amt * env
                })
            }),
        },
        // Asymmetric soft pulse: warm hollow analog character contrasting with sine/saw.
        Wavetable {
            id: "illuminated",
            family: MacroFamily::Organic,
            frames: std::array::from_fn(|f| {
                let bias = 0.18 + f as f32 * 0.19;
                let drive = 1.6 + f as f32 * 0.9;
                build_fn_frame(|p| (((TAU * p).sin() - bias) * drive).tanh())
            }),
        },
        // Rich dry odd+even harmonic buzz for tactile woody texture.
        Wavetable {
            id: "domestic",
            family: MacroFamily::Organic,
            frames: harmonic_stack(|f| {
                let tilt = 1.05 - f as f32 * 0.14;
                (1..=14u32)
                    .map(|k| {
                        let odd_boost = if k % 2 == 1 { 1.35 } else { 0.55 };
                        (k, odd_boost / (k as f32).powf(tilt), (k as f32) * 0.61)
                    })
                    .collect()
            }),
        },
        // --- Family 3: Crystal ---
        // Crystalline octave/fifth chime: light fundamental, strong high partials.
        Wavetable {
            id: "shine",
            family: MacroFamily::Crystal,
            frames: harmonic_stack(|f| match f {
                0 => vec![(1, 0.42, 0.0), (2, 0.55, 0.0), (4, 0.36, 0.0), (6, 0.22, 0.2)],
                1 => vec![
                    (1, 0.36, 0.0),
                    (2, 0.50, 0.0),
                    (3, 0.28, 0.3),
                    (4, 0.46, 0.3),
                    (8, 0.28, 0.0),
                ],
                2 => vec![
                    (1, 0.32, 0.0),
                    (2, 0.42, 0.1),
                    (4, 0.48, 0.2),
                    (6, 0.36, 0.0),
                    (9, 0.28, 0.4),
                    (12, 0.20, 0.0),
                ],
                _ => vec![
                    (1, 0.28, 0.0),
                    (3, 0.38, 0.0),
                    (4, 0.44, 0.2),
                    (6, 0.42, 0.5),
                    (8, 0.34, 0.1),
                    (12, 0.28, 0.0),
                ],
            }),
        },
        // Symmetric geometric odd partials with bright shallow rolloff.
        Wavetable {
            id: "ice",
            family: MacroFamily::Crystal,
            frames: harmonic_stack(|f| {
                let count = 4 + f * 2;
                (0..count)
                    .map(|idx| {
                        let k = 1 + (idx as u32) * 2;
                        (k, 1.0 / (k as f32).powf(0.78 - f as f32 * 0.10), 0.0)
                    })
                    .collect()
            }),
        },
        // Angular mineral cluster with strong upper presence.
        Wavetable {
            id: "time",
            family: MacroFamily::Crystal,
            frames: harmonic_stack(|f| match f {
                0 => vec![(1, 0.58, 0.0), (3, 0.42, 0.0), (5, 0.28, 0.4)],
                1 => vec![
                    (1, 0.46, 0.0),
                    (2, 0.32, 0.8),
                    (3, 0.52, 0.0),
                    (7, 0.38, 0.2),
                    (11, 0.22, 0.5),
                ],
                2 => vec![
                    (1, 0.38, 0.0),
                    (2, 0.36, 0.4),
                    (5, 0.44, 0.9),
                    (7, 0.42, 0.1),
                    (11, 0.32, 0.5),
                    (13, 0.22, 0.2),
                ],
                _ => vec![
                    (1, 0.34, 0.0),
                    (3, 0.46, 0.2),
                    (5, 0.42, 0.6),
                    (7, 0.44, 0.0),
                    (11, 0.36, 0.3),
                    (13, 0.28, 0.7),
                    (15, 0.20, 0.1),
                ],
            }),
        },
        // Expressive 3:1 phase modulation: thin metallic shimmer as morph increases.
        Wavetable {
            id: "mica",
            family: MacroFamily::Crystal,
            frames: std::array::from_fn(|f| {
                let idx = 0.40 + f as f32 * 0.70;
                build_fn_frame(|p| {
                    let mod_sig = (TAU * 3.0 * p).sin() * idx;
                    (TAU * p + mod_sig).sin() * 0.76 + (TAU * 6.0 * p).sin() * 0.18
                })
            }),
        },
        // True warm-to-bright saw thread (up to 18 harmonics).
        Wavetable {
            id: "filament",
            family: MacroFamily::Crystal,
            frames: harmonic_stack(|f| {
                let max_h = 4 + f * 5;
                (1..=max_h as u32)
                    .map(|k| (k, 1.0 / (k as f32), 0.0))
                    .collect()
            }),
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bank_has_15_normalized_dc_free_tables() {
        let bank = build_bank();
        assert_eq!(bank.len(), WAVETABLE_COUNT);
        for wt in &bank {
            for frame in &wt.frames {
                let mean = frame.iter().sum::<f32>() / TABLE_SIZE as f32;
                let peak = frame.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
                assert!(mean.abs() < 1e-4, "{} has DC offset {mean}", wt.id);
                assert!((peak - 1.0).abs() < 1e-3, "{} peak is {peak}", wt.id);
                assert!(frame.iter().all(|s| s.is_finite()), "{} has non-finite sample", wt.id);
            }
        }
    }

    #[test]
    fn morph_interpolation_stays_bounded_and_finite() {
        let bank = build_bank();
        for wt in &bank {
            for m in [0.0, 0.25, 0.5, 0.75, 1.0] {
                for p in [0.0, 0.13, 0.37, 0.5, 0.89, 1.0] {
                    let s = wt.sample(p, m);
                    assert!(s.is_finite() && s.abs() <= 1.001);
                }
            }
        }
    }
}
