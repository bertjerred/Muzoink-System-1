//! Real-time-safe MIDI input handling via `midir` pushing into a lock-free `rtrb` queue.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use midir::{Ignore, MidiInput, MidiInputConnection};
use rtrb::Producer;

use crate::dsp::{SharedParams, SynthEvent};

pub struct MidiManager {
    tx: Arc<Mutex<Producer<SynthEvent>>>,
    shared: Arc<SharedParams>,
    conn: Option<MidiInputConnection<()>>,
    pub active_port_name: Option<String>,
}

impl MidiManager {
    pub fn new(tx: Producer<SynthEvent>, shared: Arc<SharedParams>) -> Self {
        Self {
            tx: Arc::new(Mutex::new(tx)),
            shared,
            conn: None,
            active_port_name: None,
        }
    }

    pub fn list_ports() -> Vec<String> {
        let Ok(midi_in) = MidiInput::new("muzoink-s1-list") else {
            return Vec::new();
        };
        midi_in
            .ports()
            .into_iter()
            .filter_map(|p| midi_in.port_name(&p).ok())
            .collect()
    }

    pub fn open_by_name(&mut self, name: &str) -> Result<(), String> {
        self.close();

        let mut midi_in =
            MidiInput::new("muzoink-s1").map_err(|e| format!("MIDI init error: {e}"))?;
        midi_in.ignore(Ignore::None);

        let ports = midi_in.ports();
        let port = ports
            .into_iter()
            .find(|p| {
                midi_in
                    .port_name(p)
                    .map(|n| n == name)
                    .unwrap_or(false)
            })
            .ok_or_else(|| format!("MIDI port not found: {name}"))?;

        let tx_cb = Arc::clone(&self.tx);
        let shared_cb = Arc::clone(&self.shared);
        let conn = midi_in
            .connect(
                &port,
                "muzoink-s1-in",
                move |_stamp, message, _| {
                    // Track raw Control Change messages for live CC mapping & 1-click MIDI Learn
                    if let (Some(&status), Some(&d1), Some(&d2)) =
                        (message.first(), message.get(1), message.get(2))
                        && (status & 0xF0) == 0xB0
                    {
                        let cc = d1 & 0x7F;
                        let val = d2 & 0x7F;
                        let prev = shared_cb.last_cc_packed.load(Ordering::Relaxed);
                        let seq = (prev >> 16).wrapping_add(1) & 0xFFFF;
                        let packed = (seq << 16) | ((cc as u32) << 8) | (val as u32);
                        shared_cb.last_cc_packed.store(packed, Ordering::Relaxed);
                    }
                    if let Some(ev) = parse_midi_message(message) {
                        shared_cb
                            .midi_activity_count
                            .fetch_add(1, Ordering::Relaxed);
                        if let Ok(mut guard) = tx_cb.try_lock() {
                            let _ = guard.push(ev);
                        }
                    }
                },
                (),
            )
            .map_err(|e| format!("Failed to open MIDI port '{name}': {e}"))?;

        self.conn = Some(conn);
        self.active_port_name = Some(name.to_string());
        Ok(())
    }

    pub fn close(&mut self) {
        self.conn = None;
        self.active_port_name = None;
    }
}

fn parse_midi_message(msg: &[u8]) -> Option<SynthEvent> {
    let status = *msg.first()?;
    let msg_type = status & 0xF0;
    let d1 = *msg.get(1).unwrap_or(&0) & 0x7F;
    let d2 = *msg.get(2).unwrap_or(&0) & 0x7F;

    match msg_type {
        0x90 => {
            if d2 > 0 {
                Some(SynthEvent::NoteOn {
                    note: d1,
                    velocity: d2,
                })
            } else {
                Some(SynthEvent::NoteOff { note: d1 })
            }
        }
        0x80 => Some(SynthEvent::NoteOff { note: d1 }),
        0xB0 => match d1 {
            64 => Some(SynthEvent::Sustain(d2 >= 64)),
            1 => Some(SynthEvent::ModWheel(d2)),
            7 => Some(SynthEvent::ChannelVolume(d2)),
            120 | 123 => Some(SynthEvent::AllNotesOff),
            _ => None,
        },
        _ => None,
    }
}
