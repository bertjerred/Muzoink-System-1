//! Curated dark-field USB microscope stills embedded for zero-dependency cross-fading.

use std::f32::consts::PI;
use std::time::Instant;

use iced::widget::image;

use crate::dsp::wavetable::MacroFamily;

const GLASS_01: &[u8] = include_bytes!("../assets/micro/glass_01.jpg");
const GLASS_02: &[u8] = include_bytes!("../assets/micro/glass_02.jpg");
const ORGANIC_01: &[u8] = include_bytes!("../assets/micro/organic_01.jpg");
const ORGANIC_02: &[u8] = include_bytes!("../assets/micro/organic_02.jpg");
const ORGANIC_03: &[u8] = include_bytes!("../assets/micro/organic_03.jpg");
const CRYSTAL_01: &[u8] = include_bytes!("../assets/micro/crystal_01.jpg");
const CRYSTAL_02: &[u8] = include_bytes!("../assets/micro/crystal_02.jpg");

const HOLD_SECS: f32 = 12.0;
const FADE_SECS: f32 = 4.5;
const CYCLE_SECS: f32 = HOLD_SECS + FADE_SECS;

pub struct BackdropDeck {
    glass: [image::Handle; 2],
    organic: [image::Handle; 3],
    crystal: [image::Handle; 2],
    all: [image::Handle; 7],
    started_at: Instant,
}

pub struct BackdropSlide {
    pub handle: image::Handle,
    pub scale: f32,
}

pub struct BackdropPair {
    pub curr: BackdropSlide,
    pub next: BackdropSlide,
    pub fade: f32,
}

impl BackdropDeck {
    pub fn new() -> Self {
        let g1 = image::Handle::from_bytes(GLASS_01);
        let g2 = image::Handle::from_bytes(GLASS_02);
        let o1 = image::Handle::from_bytes(ORGANIC_01);
        let o2 = image::Handle::from_bytes(ORGANIC_02);
        let o3 = image::Handle::from_bytes(ORGANIC_03);
        let c1 = image::Handle::from_bytes(CRYSTAL_01);
        let c2 = image::Handle::from_bytes(CRYSTAL_02);
        Self {
            glass: [g1.clone(), g2.clone()],
            organic: [o1.clone(), o2.clone(), o3.clone()],
            crystal: [c1.clone(), c2.clone()],
            all: [g1, o1, c1, o2, g2, o3, c2],
            started_at: Instant::now(),
        }
    }

    /// Returns the current and next slides with gentle alternating zoom factors
    /// and a cosine-eased crossfade alpha in `[0.0, 1.0]`.
    pub fn current_pair(&self, family: Option<MacroFamily>) -> BackdropPair {
        let slice: &[image::Handle] = match family {
            Some(MacroFamily::Expanse) => &self.glass,
            Some(MacroFamily::Organic) => &self.organic,
            Some(MacroFamily::Crystal) => &self.crystal,
            None => &self.all,
        };
        let n = slice.len();
        let elapsed = self.started_at.elapsed().as_secs_f32();
        let total_cycles = elapsed / CYCLE_SECS;
        let cycle_num = total_cycles as usize;
        let idx = cycle_num % n;
        let next_idx = (idx + 1) % n;
        let progress = total_cycles.fract(); // 0..1 across hold + fade
        let within = progress * CYCLE_SECS;

        let fade = if within <= HOLD_SECS {
            0.0
        } else {
            let t = ((within - HOLD_SECS) / FADE_SECS).clamp(0.0, 1.0);
            // Cosine ease-in-out for unhurried, seamless dissolves
            0.5 - 0.5 * (t * PI).cos()
        };

        // Smooth floating-point Ken Burns zoom (no integer crop jitter).
        // Even slides drift inward (1.02 -> 1.11); odd slides ease outward (1.11 -> 1.02).
        let curr_scale = if cycle_num.is_multiple_of(2) {
            1.02 + 0.09 * progress
        } else {
            1.11 - 0.09 * progress
        };
        // Next slide begins its own motion just as it starts fading in.
        let next_start = if (cycle_num + 1).is_multiple_of(2) {
            1.02
        } else {
            1.11
        };

        BackdropPair {
            curr: BackdropSlide {
                handle: slice[idx].clone(),
                scale: curr_scale,
            },
            next: BackdropSlide {
                handle: slice[next_idx].clone(),
                scale: next_start,
            },
            fade,
        }
    }
}
