//! Real-time CPAL audio output wrapper for Muzoink System 1.
//!
//! Owns the `SynthEngine` exclusively on the audio callback thread. Receives
//! MIDI and UI note events through lock-free SPSC `rtrb` ring buffers and reads
//! continuous controls through relaxed atomics in `SharedParams`.

use std::sync::atomic::Ordering;
use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{SampleFormat, Stream, StreamConfig};
use rtrb::Consumer;

use crate::dsp::{SharedParams, SynthEngine, SynthEvent};

pub struct AudioHandle {
    _stream: Stream,
}

pub fn start_audio(
    shared: Arc<SharedParams>,
    mut midi_rx: Consumer<SynthEvent>,
    mut ui_rx: Consumer<SynthEvent>,
) -> Result<AudioHandle, String> {
    let host = select_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "No default audio output device found.".to_string())?;

    let default_config = device
        .default_output_config()
        .map_err(|e| format!("Could not query default output config: {e}"))?;

    let sample_format = default_config.sample_format();
    let config: StreamConfig = default_config.into();
    let channels = config.channels as usize;
    let sample_rate_hz = config.sample_rate;
    let sample_rate = sample_rate_hz as f32;

    shared
        .sample_rate
        .store(sample_rate_hz, Ordering::Relaxed);

    let mut engine = SynthEngine::new(sample_rate);
    let shared_cb = Arc::clone(&shared);
    let shared_err = Arc::clone(&shared);

    let err_fn = move |err: cpal::Error| {
        shared_err.xrun_count.fetch_add(1, Ordering::Relaxed);
        eprintln!("[muzoink-s1 audio error] {err}");
    };

    let stream = match sample_format {
        SampleFormat::F32 => device.build_output_stream(
            config,
            move |data: &mut [f32], _| {
                drain_events(&mut midi_rx, &mut ui_rx, &mut engine, &shared_cb);
                let frames = (data.len() / channels.max(1)) as u32;
                shared_cb.buffer_frames.store(frames, Ordering::Relaxed);
                engine.render_block(data, channels, &shared_cb);
            },
            err_fn,
            None,
        ),
        SampleFormat::I16 => {
            let mut scratch = Vec::<f32>::with_capacity(4096);
            device.build_output_stream(
                config,
                move |data: &mut [i16], _| {
                    drain_events(&mut midi_rx, &mut ui_rx, &mut engine, &shared_cb);
                    let frames = (data.len() / channels.max(1)) as u32;
                    shared_cb.buffer_frames.store(frames, Ordering::Relaxed);
                    if scratch.len() < data.len() {
                        scratch.resize(data.len(), 0.0);
                    }
                    let slice = &mut scratch[..data.len()];
                    engine.render_block(slice, channels, &shared_cb);
                    for (dst, &src) in data.iter_mut().zip(slice.iter()) {
                        *dst = (src.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                    }
                },
                err_fn,
                None,
            )
        }
        SampleFormat::U16 => {
            let mut scratch = Vec::<f32>::with_capacity(4096);
            device.build_output_stream(
                config,
                move |data: &mut [u16], _| {
                    drain_events(&mut midi_rx, &mut ui_rx, &mut engine, &shared_cb);
                    let frames = (data.len() / channels.max(1)) as u32;
                    shared_cb.buffer_frames.store(frames, Ordering::Relaxed);
                    if scratch.len() < data.len() {
                        scratch.resize(data.len(), 0.0);
                    }
                    let slice = &mut scratch[..data.len()];
                    engine.render_block(slice, channels, &shared_cb);
                    for (dst, &src) in data.iter_mut().zip(slice.iter()) {
                        let norm = (src.clamp(-1.0, 1.0) + 1.0) * 0.5;
                        *dst = (norm * u16::MAX as f32) as u16;
                    }
                },
                err_fn,
                None,
            )
        }
        other => return Err(format!("Unsupported output sample format: {other:?}")),
    }
    .map_err(|e| format!("Failed to build audio output stream: {e}"))?;

    stream
        .play()
        .map_err(|e| format!("Failed to start audio stream: {e}"))?;

    shared.audio_ready.store(1, Ordering::Release);
    Ok(AudioHandle { _stream: stream })
}

fn select_host() -> cpal::Host {
    #[cfg(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd"
    ))]
    {
        if let Ok(pw_host) = cpal::host_from_id(cpal::HostId::PipeWire) {
            return pw_host;
        }
    }
    cpal::default_host()
}

#[inline]
fn drain_events(
    midi_rx: &mut Consumer<SynthEvent>,
    ui_rx: &mut Consumer<SynthEvent>,
    engine: &mut SynthEngine,
    shared: &SharedParams,
) {
    while let Ok(ev) = midi_rx.pop() {
        engine.handle_event(ev, shared);
    }
    while let Ok(ev) = ui_rx.pop() {
        engine.handle_event(ev, shared);
    }
}
