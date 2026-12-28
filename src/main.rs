//! Muzoink System 1 — Macro Wavetable Synthesizer
//! Open-source Rust + Iced 0.14 + CPAL/PipeWire + MIDI
//! Author: Charles Herbert Jerred III (muzoink.com)

mod audio;
mod awake;
mod backdrop;
mod dsp;
mod midi;
mod presets;
mod settings;

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::widget::{
    button, column, container, image, pick_list, row, slider, space, stack, text, text_input,
    Container,
};
use iced::window;
use iced::{
    Alignment, Background, Border, Color, ContentFit, Element, Fill, Font, Length, Subscription,
    Task, Theme,
};
use rtrb::{Producer, RingBuffer};

use audio::AudioHandle;
use awake::IdleInhibitor;
use backdrop::BackdropDeck;
use dsp::wavetable::MacroFamily;
use dsp::{LfoTarget, SharedParams, SynthEvent, TelemetrySnapshot, MAX_VOICES};
use midi::MidiManager;
use presets::SynthPreset;
use settings::AppSettings;

// ---------------------------------------------------------------------------
// Muzoink House Design Tokens (matched directly to System 2 MainWindow.xaml)
// ---------------------------------------------------------------------------
const ROOT_BG: Color = Color::from_rgb(0.035, 0.047, 0.071); // #090C12
const PATCH_BAR_BG: Color = Color::from_rgba(0.067, 0.086, 0.125, 0.72); // #B8111620
const PATCH_BAR_BORDER: Color = Color::from_rgb(0.251, 0.318, 0.431); // #40516E
const CARD_BG: Color = Color::from_rgba(0.063, 0.082, 0.122, 0.69); // #B010151F
const CARD_BORDER: Color = Color::from_rgb(0.235, 0.302, 0.408); // #3C4D68
const TITLE_TEXT: Color = Color::from_rgb(0.941, 0.961, 0.988); // #F0F5FC
const SUBTITLE_TEXT: Color = Color::from_rgb(0.580, 0.647, 0.753); // #94A5C0
const MICRO_LABEL: Color = Color::from_rgb(0.651, 0.729, 0.847); // #A6BAD8
const VALUE_TEXT: Color = Color::from_rgb(0.863, 0.898, 0.949); // #DCE5F2
const TELEMETRY_TEXT: Color = Color::from_rgb(0.592, 0.659, 0.761); // #97A8C2
const ACCENT: Color = Color::from_rgb(0.373, 0.659, 1.0); // #5FA8FF
const METER_TRACK: Color = Color::from_rgb(0.145, 0.188, 0.259); // #253042
const STATUS_OK: Color = Color::from_rgb(0.373, 0.878, 0.698); // #5FE0B2
const STATUS_WARN: Color = Color::from_rgb(0.902, 0.722, 0.361); // #E6B85C
const LED_IDLE: Color = Color::from_rgb(0.161, 0.204, 0.282); // #293448

pub fn main() -> iced::Result {
    let settings = AppSettings::load();
    let size = iced::Size::new(settings.window_width as f32, settings.window_height as f32);

    iced::application(MuzoinkS1::boot, MuzoinkS1::update, MuzoinkS1::view)
        .title("Muzoink System 1")
        .theme(|_: &MuzoinkS1| Theme::TokyoNight)
        .window_size(size)
        .subscription(MuzoinkS1::subscription)
        .run()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VisualMode {
    Auto,
    Video,
    Gradient,
}

impl VisualMode {
    const ALL: [Self; 3] = [Self::Auto, Self::Video, Self::Gradient];

    const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Video => "Stills",
            Self::Gradient => "Gradient",
        }
    }

    const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Video,
            2 => Self::Gradient,
            _ => Self::Auto,
        }
    }
}

impl std::fmt::Display for VisualMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

impl std::fmt::Display for LfoTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PatchMenuItem {
    Header(&'static str),
    Preset {
        name: String,
        family: String,
        is_factory: bool,
    },
}

impl std::fmt::Display for PatchMenuItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Header(label) => f.write_str(label),
            Self::Preset {
                name,
                family,
                is_factory,
            } => {
                if *is_factory {
                    write!(f, "[{family}] {name}")
                } else {
                    write!(f, "{name}")
                }
            }
        }
    }
}

#[derive(Debug, Clone)]
enum Message {
    Tick,
    SelectPatch(PatchMenuItem),
    SelectVisualMode(VisualMode),
    SelectMidiPort(String),
    RefreshMidi,
    AllNotesOff,
    ToggleAwake,
    ToggleStage,
    ExitStage,
    CycleMidiLearn,
    UserPatchNameChanged(String),
    SaveUserPatch,
    DeleteUserPatch,
    // Voice & Filter
    SetCutoff(f32),
    SetMorph(f32),
    SetDetune(f32),
    SetAttack(f32),
    SetRelease(f32),
    // Echo
    SetEchoTime(f32),
    SetEchoFeedback(f32),
    SetEchoMix(f32),
    // Reverb & Master
    SetReverbDecay(f32),
    SetReverbMix(f32),
    SetMasterVolume(f32),
    // Texture & Motion
    SetGrain(f32),
    SetLfoTarget(LfoTarget),
    SetLfoRate(f32),
    SetLfoDepth(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MidiLearnTarget {
    Cutoff,
    Morph,
    EchoMix,
    ReverbMix,
}

impl MidiLearnTarget {
    const fn label(self) -> &'static str {
        match self {
            Self::Cutoff => "Cutoff",
            Self::Morph => "Morph",
            Self::EchoMix => "Echo Mix",
            Self::ReverbMix => "Reverb Mix",
        }
    }

    const fn next(self) -> Option<Self> {
        match self {
            Self::Cutoff => Some(Self::Morph),
            Self::Morph => Some(Self::EchoMix),
            Self::EchoMix => Some(Self::ReverbMix),
            Self::ReverbMix => None,
        }
    }
}

struct MuzoinkS1 {
    shared: Arc<SharedParams>,
    _audio: Option<AudioHandle>,
    awake: IdleInhibitor,
    backdrop: BackdropDeck,
    ui_tx: Producer<SynthEvent>,
    midi: MidiManager,
    midi_ports: Vec<String>,
    selected_midi_port: Option<String>,
    last_midi_poll: Instant,
    last_cc_seq: u32,
    midi_learn: Option<MidiLearnTarget>,
    presets: Vec<SynthPreset>,
    selected_preset_idx: usize,
    user_patch_name: String,
    status_text: Option<(String, Color, Instant)>,
    telemetry: TelemetrySnapshot,
    last_midi_count: u32,
    midi_led_until: Option<Instant>,
    visual_mode: VisualMode,
    stay_awake: bool,
    stage_fullscreen: bool,
    settings: AppSettings,
    audio_error: Option<String>,

    // Mirror of live knob values for smooth Iced slider rendering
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
}

impl MuzoinkS1 {
    fn boot() -> Self {
        let settings = AppSettings::load();
        let shared = Arc::new(SharedParams::default());

        let (midi_tx, midi_rx) = RingBuffer::<SynthEvent>::new(512);
        let (ui_tx, ui_rx) = RingBuffer::<SynthEvent>::new(256);

        let (audio, audio_error) = match audio::start_audio(Arc::clone(&shared), midi_rx, ui_rx) {
            Ok(handle) => (Some(handle), None),
            Err(err) => (None, Some(err)),
        };

        let mut midi = MidiManager::new(midi_tx, Arc::clone(&shared));
        let midi_ports = MidiManager::list_ports();
        let mut selected_midi_port = None;
        if let Some(ref last) = settings.last_midi_device_name
            && midi_ports.iter().any(|p| p == last)
            && midi.open_by_name(last).is_ok()
        {
            selected_midi_port = Some(last.clone());
        } else if let Some(first) = midi_ports.first()
            && midi.open_by_name(first).is_ok()
        {
            selected_midi_port = Some(first.clone());
        }

        let presets = presets::load_all();
        let selected_preset_idx = settings
            .last_preset_name
            .as_deref()
            .and_then(|name| presets.iter().position(|p| p.name.eq_ignore_ascii_case(name)))
            .unwrap_or(presets::DEFAULT_PRESET_IDX);

        let active = presets[selected_preset_idx].clone();
        active.apply_to(&shared);

        let visual_mode = VisualMode::from_u8(settings.visual_mode);
        let stay_awake = settings.stay_awake;
        let mut awake = IdleInhibitor::new();
        awake.set_active(stay_awake);

        Self {
            shared,
            _audio: audio,
            awake,
            backdrop: BackdropDeck::new(),
            ui_tx,
            midi,
            midi_ports,
            selected_midi_port,
            last_midi_poll: Instant::now(),
            last_cc_seq: 0,
            midi_learn: None,
            presets,
            selected_preset_idx,
            user_patch_name: String::new(),
            status_text: None,
            telemetry: TelemetrySnapshot::default(),
            last_midi_count: 0,
            midi_led_until: None,
            visual_mode,
            stay_awake,
            stage_fullscreen: false,
            settings,
            audio_error,
            cutoff: active.cutoff,
            morph: active.morph,
            detune: active.detune,
            attack: active.attack,
            release: active.release,
            echo_time: active.echo_time,
            echo_feedback: active.echo_feedback,
            echo_mix: active.echo_mix,
            reverb_decay: active.reverb_decay,
            reverb_mix: active.reverb_mix,
            master_volume: active.master_volume,
            grain: active.grain,
            lfo_target: active.lfo_target_enum(),
            lfo_rate: active.lfo_rate,
            lfo_depth: active.lfo_depth,
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let tick = window::frames().map(|_| Message::Tick);
        let keys = iced::keyboard::listen().filter_map(|event| match event {
            iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::F11),
                ..
            } => Some(Message::ToggleStage),
            iced::keyboard::Event::KeyPressed {
                key: iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape),
                ..
            } => Some(Message::ExitStage),
            _ => None,
        });
        Subscription::batch([tick, keys])
    }

    fn current_preset(&self) -> &SynthPreset {
        &self.presets[self.selected_preset_idx.min(self.presets.len().saturating_sub(1))]
    }

    fn set_status(&mut self, msg: impl Into<String>, color: Color) {
        self.status_text = Some((msg.into(), color, Instant::now() + Duration::from_secs(3)));
    }

    fn persist_settings(&mut self) {
        self.settings.last_preset_name = Some(self.current_preset().name.clone());
        self.settings.last_midi_device_name = self.selected_midi_port.clone();
        self.settings.visual_mode = match self.visual_mode {
            VisualMode::Auto => 0,
            VisualMode::Video => 1,
            VisualMode::Gradient => 2,
        };
        self.settings.stay_awake = self.stay_awake;
        self.settings.save();
    }

    fn apply_preset_index(&mut self, idx: usize) {
        if let Some(p) = self.presets.get(idx).cloned() {
            p.apply_to(&self.shared);
            self.selected_preset_idx = idx;
            self.cutoff = p.cutoff;
            self.morph = p.morph;
            self.detune = p.detune;
            self.attack = p.attack;
            self.release = p.release;
            self.echo_time = p.echo_time;
            self.echo_feedback = p.echo_feedback;
            self.echo_mix = p.echo_mix;
            self.reverb_decay = p.reverb_decay;
            self.reverb_mix = p.reverb_mix;
            self.master_volume = p.master_volume;
            self.grain = p.grain;
            self.lfo_target = p.lfo_target_enum();
            self.lfo_rate = p.lfo_rate;
            self.lfo_depth = p.lfo_depth;
            self.persist_settings();
        }
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => {
                self.telemetry = self.shared.read_telemetry();
                if self.telemetry.midi_activity_count != self.last_midi_count {
                    self.last_midi_count = self.telemetry.midi_activity_count;
                    self.midi_led_until = Some(Instant::now() + Duration::from_millis(140));
                }
                if let Some((_, _, expires)) = self.status_text
                    && Instant::now() >= expires
                {
                    self.status_text = None;
                }
                if let Some(until) = self.midi_led_until
                    && Instant::now() >= until
                {
                    self.midi_led_until = None;
                }

                // Live MIDI CC mapping & 1-click MIDI Learn
                let packed = self.shared.last_cc_packed.load(Ordering::Relaxed);
                let seq = packed >> 16;
                if seq != self.last_cc_seq {
                    self.last_cc_seq = seq;
                    let cc = ((packed >> 8) & 0x7F) as u8;
                    let val_norm = (packed & 0x7F) as f32 / 127.0;
                    if let Some(target) = self.midi_learn.take() {
                        match target {
                            MidiLearnTarget::Cutoff => self.settings.cc_cutoff = cc,
                            MidiLearnTarget::Morph => self.settings.cc_morph = cc,
                            MidiLearnTarget::EchoMix => self.settings.cc_echo_mix = cc,
                            MidiLearnTarget::ReverbMix => self.settings.cc_reverb_mix = cc,
                        }
                        self.persist_settings();
                        self.set_status(
                            format!("Mapped CC {cc} → {}", target.label()),
                            STATUS_OK,
                        );
                    } else if cc == self.settings.cc_cutoff {
                        self.cutoff = val_norm;
                        SharedParams::store_f32(&self.shared.cutoff, val_norm);
                    } else if cc == self.settings.cc_morph {
                        self.morph = val_norm;
                        SharedParams::store_f32(&self.shared.morph, val_norm);
                    } else if cc == self.settings.cc_echo_mix {
                        self.echo_mix = val_norm;
                        SharedParams::store_f32(&self.shared.echo_mix, val_norm);
                    } else if cc == self.settings.cc_reverb_mix {
                        self.reverb_mix = val_norm;
                        SharedParams::store_f32(&self.shared.reverb_mix, val_norm);
                    }
                }

                // Gentle MIDI hot-plug / auto-reconnect poll every 2 seconds
                if self.last_midi_poll.elapsed() >= Duration::from_secs(2) {
                    self.last_midi_poll = Instant::now();
                    let latest = MidiManager::list_ports();
                    if latest != self.midi_ports {
                        self.midi_ports = latest;
                        if let Some(ref current) = self.selected_midi_port
                            && !self.midi_ports.contains(current)
                        {
                            self.midi.close();
                            self.selected_midi_port = None;
                            self.set_status("MIDI device disconnected", STATUS_WARN);
                        }
                        if self.selected_midi_port.is_none() {
                            let preferred = self
                                .settings
                                .last_midi_device_name
                                .as_deref()
                                .and_then(|name| self.midi_ports.iter().find(|p| p.as_str() == name))
                                .or_else(|| self.midi_ports.first())
                                .cloned();
                            if let Some(port) = preferred
                                && self.midi.open_by_name(&port).is_ok()
                            {
                                self.selected_midi_port = Some(port);
                                self.set_status("MIDI device connected", STATUS_OK);
                            }
                        }
                    }
                }
            }
            Message::SelectPatch(item) => {
                if let PatchMenuItem::Preset { name, .. } = item
                    && let Some(idx) = self.presets.iter().position(|p| p.name == name)
                {
                    self.apply_preset_index(idx);
                }
            }
            Message::SelectVisualMode(mode) => {
                self.visual_mode = mode;
                self.persist_settings();
            }
            Message::SelectMidiPort(name) => match self.midi.open_by_name(&name) {
                Ok(()) => {
                    self.selected_midi_port = Some(name);
                    self.set_status("MIDI connected", STATUS_OK);
                    self.persist_settings();
                }
                Err(e) => {
                    self.set_status(e, STATUS_WARN);
                }
            },
            Message::RefreshMidi => {
                self.midi_ports = MidiManager::list_ports();
                if let Some(ref current) = self.selected_midi_port {
                    if !self.midi_ports.contains(current) {
                        self.midi.close();
                        self.selected_midi_port = None;
                    }
                } else if let Some(first) = self.midi_ports.first().cloned()
                    && self.midi.open_by_name(&first).is_ok()
                {
                    self.selected_midi_port = Some(first);
                }
                self.set_status(format!("Found {} MIDI port(s)", self.midi_ports.len()), STATUS_OK);
            }
            Message::AllNotesOff => {
                let _ = self.ui_tx.push(SynthEvent::AllNotesOff);
            }
            Message::ToggleAwake => {
                self.stay_awake = !self.stay_awake;
                self.awake.set_active(self.stay_awake);
                self.persist_settings();
            }
            Message::CycleMidiLearn => {
                self.midi_learn = match self.midi_learn {
                    None => Some(MidiLearnTarget::Cutoff),
                    Some(t) => t.next(),
                };
                if let Some(target) = self.midi_learn {
                    self.set_status(
                        format!("Move a CC knob to learn {}…", target.label()),
                        ACCENT,
                    );
                } else {
                    self.set_status("MIDI Learn off", TELEMETRY_TEXT);
                }
            }
            Message::ToggleStage => {
                self.stage_fullscreen = !self.stage_fullscreen;
                let mode = if self.stage_fullscreen {
                    window::Mode::Fullscreen
                } else {
                    window::Mode::Windowed
                };
                return window::latest().and_then(move |id| window::set_mode(id, mode));
            }
            Message::ExitStage => {
                if self.stage_fullscreen {
                    self.stage_fullscreen = false;
                    return window::latest()
                        .and_then(|id| window::set_mode(id, window::Mode::Windowed));
                }
            }
            Message::UserPatchNameChanged(val) => {
                self.user_patch_name = val;
            }
            Message::SaveUserPatch => {
                let name = self.user_patch_name.trim().to_string();
                if name.is_empty() {
                    self.set_status("Enter a patch name", STATUS_WARN);
                } else if presets::is_factory_name(&name) {
                    self.set_status("Built-in name protected", STATUS_WARN);
                } else {
                    let desc = format!("Custom voice from {}", self.current_preset().name);
                    let preset = SynthPreset::from_shared(name.clone(), desc, &self.shared);
                    match presets::save_user_preset(&preset) {
                        Ok(()) => {
                            self.presets = presets::load_all();
                            if let Some(idx) = self.presets.iter().position(|p| p.name == name) {
                                self.selected_preset_idx = idx;
                            }
                            self.user_patch_name.clear();
                            self.set_status("Saved", STATUS_OK);
                            self.persist_settings();
                        }
                        Err(e) => self.set_status(e, STATUS_WARN),
                    }
                }
            }
            Message::DeleteUserPatch => {
                let current = self.current_preset().clone();
                if current.is_factory {
                    self.set_status("Built-in presets cannot be deleted", STATUS_WARN);
                } else {
                    match presets::delete_user_preset(&current.name) {
                        Ok(true) => {
                            self.presets = presets::load_all();
                            self.apply_preset_index(0);
                            self.set_status("Deleted", STATUS_OK);
                        }
                        Ok(false) => self.set_status("Preset not found", STATUS_WARN),
                        Err(e) => self.set_status(e, STATUS_WARN),
                    }
                }
            }
            Message::SetCutoff(v) => {
                self.cutoff = v;
                SharedParams::store_f32(&self.shared.cutoff, v);
            }
            Message::SetMorph(v) => {
                self.morph = v;
                SharedParams::store_f32(&self.shared.morph, v);
            }
            Message::SetDetune(v) => {
                self.detune = v;
                SharedParams::store_f32(&self.shared.detune, v);
            }
            Message::SetAttack(v) => {
                self.attack = v;
                SharedParams::store_f32(&self.shared.attack, v);
            }
            Message::SetRelease(v) => {
                self.release = v;
                SharedParams::store_f32(&self.shared.release, v);
            }
            Message::SetEchoTime(v) => {
                self.echo_time = v;
                SharedParams::store_f32(&self.shared.echo_time, v);
            }
            Message::SetEchoFeedback(v) => {
                self.echo_feedback = v;
                SharedParams::store_f32(&self.shared.echo_feedback, v);
            }
            Message::SetEchoMix(v) => {
                self.echo_mix = v;
                SharedParams::store_f32(&self.shared.echo_mix, v);
            }
            Message::SetReverbDecay(v) => {
                self.reverb_decay = v;
                SharedParams::store_f32(&self.shared.reverb_decay, v);
            }
            Message::SetReverbMix(v) => {
                self.reverb_mix = v;
                SharedParams::store_f32(&self.shared.reverb_mix, v);
            }
            Message::SetMasterVolume(v) => {
                self.master_volume = v;
                SharedParams::store_f32(&self.shared.master_volume, v);
            }
            Message::SetGrain(v) => {
                self.grain = v;
                SharedParams::store_f32(&self.shared.grain, v);
            }
            Message::SetLfoTarget(t) => {
                self.lfo_target = t;
                self.shared
                    .lfo_target
                    .store(t as u32, Ordering::Relaxed);
            }
            Message::SetLfoRate(v) => {
                self.lfo_rate = v;
                SharedParams::store_f32(&self.shared.lfo_rate, v);
            }
            Message::SetLfoDepth(v) => {
                self.lfo_depth = v;
                SharedParams::store_f32(&self.shared.lfo_depth, v);
            }
        }
        Task::none()
    }

    fn patch_menu_items(&self) -> Vec<PatchMenuItem> {
        let mut items = vec![PatchMenuItem::Header("— BUILT-IN —")];
        for p in self.presets.iter().filter(|p| p.is_factory) {
            items.push(PatchMenuItem::Preset {
                name: p.name.clone(),
                family: p.family.clone(),
                is_factory: true,
            });
        }
        let user_presets: Vec<&SynthPreset> =
            self.presets.iter().filter(|p| !p.is_factory).collect();
        if !user_presets.is_empty() {
            items.push(PatchMenuItem::Header("— USER —"));
            for p in user_presets {
                items.push(PatchMenuItem::Preset {
                    name: p.name.clone(),
                    family: p.family.clone(),
                    is_factory: false,
                });
            }
        }
        items
    }

    fn view(&self) -> Element<'_, Message> {
        let active_preset = self.current_preset();
        let led_on = self.midi_led_until.is_some();

        // --- Row 0: Header ---
        let header = row![
            column![
                text("MUZOINK SYSTEM 1")
                    .size(25)
                    .font(Font {
                        weight: iced::font::Weight::Semibold,
                        ..Font::DEFAULT
                    })
                    .color(TITLE_TEXT),
                text("EXPANSE • ORGANIC • CRYSTAL • WAVETABLE • TAPE ECHO • CANYON REVERB")
                    .size(10)
                    .color(SUBTITLE_TEXT),
            ]
            .spacing(2),
            space::horizontal(),
            text("VISUALS").size(10).color(MICRO_LABEL),
            pick_list(VisualMode::ALL, Some(self.visual_mode), Message::SelectVisualMode)
                .text_size(12)
                .padding([5, 10]),
            container(space().width(9).height(9)).style(move |_: &Theme| {
                container::Style {
                    background: Some(Background::Color(if led_on { ACCENT } else { LED_IDLE })),
                    border: Border {
                        radius: 5.0.into(),
                        width: 1.0,
                        color: if led_on { TITLE_TEXT } else { CARD_BORDER },
                    },
                    ..Default::default()
                }
            }),
            pick_list(
                self.midi_ports.clone(),
                self.selected_midi_port.clone(),
                Message::SelectMidiPort
            )
            .placeholder("No MIDI device")
            .text_size(12)
            .width(Length::Fixed(180.0))
            .padding([5, 10]),
            header_btn("Refresh", false, Message::RefreshMidi),
            header_btn("All Notes Off", false, Message::AllNotesOff),
            header_btn("Awake", self.stay_awake, Message::ToggleAwake),
            header_btn("Stage", self.stage_fullscreen, Message::ToggleStage),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        // --- Row 1: Sectioned Patch Bank Bar ---
        let selected_item = PatchMenuItem::Preset {
            name: active_preset.name.clone(),
            family: active_preset.family.clone(),
            is_factory: active_preset.is_factory,
        };
        let status_el: Element<'_, Message> = if let Some((msg, color, _)) = &self.status_text {
            text(msg).size(12).color(*color).into()
        } else {
            text("").size(12).into()
        };

        let delete_btn = if active_preset.is_factory {
            button(text("Delete").size(12).color(SUBTITLE_TEXT))
                .padding([6, 12])
                .style(muted_button_style)
        } else {
            button(text("Delete").size(12).color(TITLE_TEXT))
                .padding([6, 12])
                .style(normal_button_style)
                .on_press(Message::DeleteUserPatch)
        };

        let patch_bar = container(
            row![
                text("PATCH").size(11).color(MICRO_LABEL),
                pick_list(
                    self.patch_menu_items(),
                    Some(selected_item),
                    Message::SelectPatch
                )
                .text_size(12)
                .width(Length::Fixed(230.0))
                .padding([5, 10]),
                text(&active_preset.description)
                    .size(12)
                    .color(SUBTITLE_TEXT)
                    .wrapping(iced::widget::text::Wrapping::None),
                space::horizontal(),
                status_el,
                text_input("User patch name...", &self.user_patch_name)
                    .on_input(Message::UserPatchNameChanged)
                    .on_submit(Message::SaveUserPatch)
                    .size(12)
                    .width(Length::Fixed(155.0))
                    .padding([5, 10]),
                header_btn("Save", false, Message::SaveUserPatch),
                delete_btn,
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .width(Fill)
        .padding([9, 14])
        .style(|_: &Theme| container::Style {
            background: Some(Background::Color(PATCH_BAR_BG)),
            border: Border {
                color: PATCH_BAR_BORDER,
                width: 1.0,
                radius: 8.0.into(),
            },
            ..Default::default()
        });

        // --- Row 2: Open Atmospheric Breathing Band ---
        let breathing_band = container(space()).width(Fill).height(Fill);

        // --- Row 3: 3-Column Core Control Cards ---
        let voice_card = glass_card(
            column![
                text("VOICE & FILTER").size(11).color(MICRO_LABEL),
                labeled_slider("Filter Cutoff", self.cutoff, Message::SetCutoff),
                labeled_slider("Wave Morph", self.morph, Message::SetMorph),
                labeled_slider("Stereo Detune", self.detune, Message::SetDetune),
                labeled_slider("Attack", self.attack, Message::SetAttack),
                labeled_slider("Tail Release", self.release, Message::SetRelease),
            ]
            .spacing(10),
        );

        let echo_card = glass_card(
            column![
                text("PING-PONG TAPE ECHO").size(11).color(MICRO_LABEL),
                labeled_slider("Echo Time", self.echo_time, Message::SetEchoTime),
                labeled_slider("Echo Feedback", self.echo_feedback, Message::SetEchoFeedback),
                labeled_slider("Echo Mix", self.echo_mix, Message::SetEchoMix),
                space().height(12),
                text("Feeds directly into the canyon reverb for long, darkened trails.")
                    .size(11)
                    .color(SUBTITLE_TEXT),
            ]
            .spacing(12),
        );

        let canyon_card = glass_card(
            column![
                text("DEEP CANYON & MASTER").size(11).color(MICRO_LABEL),
                labeled_slider("Canyon Decay", self.reverb_decay, Message::SetReverbDecay),
                labeled_slider("Canyon Mix", self.reverb_mix, Message::SetReverbMix),
                labeled_slider("Master Volume", self.master_volume, Message::SetMasterVolume),
                space().height(6),
                text("OUTPUT METERS").size(10).color(MICRO_LABEL),
                meter_bar(self.telemetry.peak_l),
                meter_bar(self.telemetry.peak_r),
            ]
            .spacing(10),
        );

        let cards_row = row![
            container(voice_card).width(Fill),
            container(echo_card).width(Fill),
            container(canyon_card).width(Fill),
        ]
        .spacing(16);

        // --- Row 4: Bottom Texture & Motion Strip ---
        let texture_strip = container(
            row![
                text("TEXTURE & MOTION").size(11).color(MICRO_LABEL),
                container(labeled_slider(
                    "Grain / Air / Film Dust",
                    self.grain,
                    Message::SetGrain
                ))
                .width(Fill),
                column![
                    text("LFO Target").size(11).color(MICRO_LABEL),
                    pick_list(LfoTarget::ALL, Some(self.lfo_target), Message::SetLfoTarget)
                        .text_size(12)
                        .width(Length::Fixed(148.0))
                        .padding([5, 10]),
                ]
                .spacing(4),
                container(labeled_slider("LFO Rate", self.lfo_rate, Message::SetLfoRate))
                    .width(Fill),
                container(labeled_slider("LFO Depth", self.lfo_depth, Message::SetLfoDepth))
                    .width(Fill),
                button(
                    text(match self.midi_learn {
                        Some(t) => format!("Learn: {}", t.label()),
                        None => "Learn CC".to_string(),
                    })
                    .size(11),
                )
                .padding([6, 10])
                .style(if self.midi_learn.is_some() {
                    accent_button_style
                } else {
                    normal_button_style
                })
                .on_press(Message::CycleMidiLearn),
            ]
            .spacing(18)
            .align_y(Alignment::Center),
        )
        .width(Fill)
        .padding([12, 18])
        .style(|_: &Theme| container::Style {
            background: Some(Background::Color(CARD_BG)),
            border: Border {
                color: CARD_BORDER,
                width: 1.0,
                radius: 10.0.into(),
            },
            ..Default::default()
        });

        // --- Row 5: Footer Telemetry ---
        let midi_status = if self.selected_midi_port.is_some() {
            "MIDI ON"
        } else {
            "MIDI OFF"
        };
        let audio_note = if let Some(ref err) = self.audio_error {
            format!(" • Audio: {err}")
        } else {
            String::new()
        };
        let left_telemetry = format!(
            "Voices: {}/{} • {} Hz • Buffer: {} • Xruns: {} • {}{}",
            self.telemetry.active_voices,
            MAX_VOICES,
            self.telemetry.sample_rate,
            self.telemetry.buffer_frames,
            self.telemetry.xrun_count,
            midi_status,
            audio_note
        );
        let sustain_label = if self.telemetry.sustain_down {
            "Sustain: ON"
        } else {
            "Sustain: OFF"
        };
        let video_notice: Element<'_, Message> = if self.selected_midi_port.is_none() {
            text("Connect a MIDI controller to play (CC74 Cutoff • CC91 Reverb)")
                .size(11)
                .color(STATUS_WARN)
                .into()
        } else {
            text(format!(
                "CC{} Cut • CC{} Morph • CC{} Echo • CC{} Rev",
                self.settings.cc_cutoff,
                self.settings.cc_morph,
                self.settings.cc_echo_mix,
                self.settings.cc_reverb_mix
            ))
            .size(11)
            .color(TELEMETRY_TEXT)
            .into()
        };

        let footer = row![
            text(left_telemetry).size(11).color(TELEMETRY_TEXT),
            space::horizontal(),
            video_notice,
            text(sustain_label)
                .size(11)
                .color(if self.telemetry.sustain_down {
                    ACCENT
                } else {
                    TELEMETRY_TEXT
                }),
        ]
        .spacing(16)
        .align_y(Alignment::Center);

        // Layer 0 + reactive breathing backdrop matched to active macro family
        let family = active_preset.macro_family();
        let lfo_breath = (std::f32::consts::TAU * self.telemetry.lfo_phase).sin() * 0.04;
        let peak_lift = (self.telemetry.peak_l.max(self.telemetry.peak_r)) * 0.06;
        let bg = backdrop_color(family, (lfo_breath + peak_lift).clamp(-0.04, 0.08));

        let content = column![
            header,
            patch_bar,
            breathing_band,
            cards_row,
            texture_strip,
            footer,
        ]
        .spacing(14)
        .padding(24)
        .width(Fill)
        .height(Fill);

        let base_layer = container(space())
            .width(Fill)
            .height(Fill)
            .style(move |_: &Theme| container::Style {
                background: Some(Background::Color(bg)),
                ..Default::default()
            });

        let scrim = container(space())
            .width(Fill)
            .height(Fill)
            .style(|_: &Theme| container::Style {
                background: Some(Background::Color(Color::from_rgba(0.035, 0.047, 0.071, 0.34))),
                ..Default::default()
            });

        let ui_layer = container(content).width(Fill).height(Fill);

        match self.visual_mode {
            VisualMode::Gradient => stack![base_layer, ui_layer].width(Fill).height(Fill).into(),
            VisualMode::Auto | VisualMode::Video => {
                let family_filter = if self.visual_mode == VisualMode::Auto {
                    Some(family)
                } else {
                    None
                };
                let pair = self.backdrop.current_pair(family_filter);
                // Subtle luminous bloom when notes sound or LFO breathes
                let bloom = (self.telemetry.peak_l.max(self.telemetry.peak_r) * 0.14
                    + (std::f32::consts::TAU * self.telemetry.lfo_phase).sin() * 0.03)
                    .clamp(-0.03, 0.14);
                let img_strength = (0.76 + bloom).clamp(0.70, 0.90);
                let curr_img = image(pair.curr.handle)
                    .width(Fill)
                    .height(Fill)
                    .content_fit(ContentFit::Cover)
                    .scale(pair.curr.scale)
                    .opacity(img_strength * (1.0 - pair.fade));
                let next_img = image(pair.next.handle)
                    .width(Fill)
                    .height(Fill)
                    .content_fit(ContentFit::Cover)
                    .scale(pair.next.scale)
                    .opacity(img_strength * pair.fade);

                if pair.fade > 0.002 {
                    stack![base_layer, curr_img, next_img, scrim, ui_layer]
                        .width(Fill)
                        .height(Fill)
                        .into()
                } else {
                    stack![base_layer, curr_img, scrim, ui_layer]
                        .width(Fill)
                        .height(Fill)
                        .into()
                }
            }
        }
    }
}

fn backdrop_color(family: MacroFamily, lift: f32) -> Color {
    let base = match family {
        MacroFamily::Expanse => Color::from_rgb(0.059, 0.090, 0.141), // cool expanse slate
        MacroFamily::Organic => Color::from_rgb(0.063, 0.082, 0.078), // moss dark slate
        MacroFamily::Crystal => Color::from_rgb(0.071, 0.075, 0.125), // mineral indigo
    };
    Color::from_rgb(
        (base.r * 0.65 + ROOT_BG.r * 0.35 + lift).clamp(0.0, 1.0),
        (base.g * 0.65 + ROOT_BG.g * 0.35 + lift).clamp(0.0, 1.0),
        (base.b * 0.65 + ROOT_BG.b * 0.35 + lift).clamp(0.0, 1.0),
    )
}

fn glass_card<'a>(inner: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    container(inner)
        .width(Fill)
        .padding(18)
        .style(|_: &Theme| container::Style {
            background: Some(Background::Color(CARD_BG)),
            border: Border {
                color: CARD_BORDER,
                width: 1.0,
                radius: 10.0.into(),
            },
            ..Default::default()
        })
}

fn labeled_slider<'a>(
    label: &'a str,
    value: f32,
    on_change: impl Fn(f32) -> Message + 'a,
) -> Element<'a, Message> {
    let pct = (value.clamp(0.0, 1.0) * 100.0).round() as u32;
    column![
        text(format!("{label}: {pct}%")).size(12).color(VALUE_TEXT),
        slider(0.0..=1.0, value, on_change)
            .step(0.005_f32)
            .height(18),
    ]
    .spacing(3)
    .into()
}

fn meter_bar<'a>(peak: f32) -> Element<'a, Message> {
    let clamped = peak.clamp(0.0, 1.0);
    let fill_ratio = clamped.powf(0.65); // slight perceptual boost
    let bar_width = 280.0;
    let filled_width = (bar_width * fill_ratio).max(2.0);
    container(
        container(space().width(Length::Fixed(filled_width)).height(8)).style(|_: &Theme| {
            container::Style {
                background: Some(Background::Color(ACCENT)),
                border: Border {
                    radius: 3.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        }),
    )
    .width(Length::Fixed(bar_width))
    .height(8)
    .style(|_: &Theme| container::Style {
        background: Some(Background::Color(METER_TRACK)),
        border: Border {
            radius: 3.0.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .into()
}

fn header_btn<'a>(label: &'a str, active: bool, msg: Message) -> Element<'a, Message> {
    button(
        text(label)
            .size(12)
            .color(if active { ROOT_BG } else { TITLE_TEXT }),
    )
    .padding([6, 12])
    .style(if active {
        accent_button_style
    } else {
        normal_button_style
    })
    .on_press(msg)
    .into()
}

fn normal_button_style(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgba(0.18, 0.24, 0.34, 0.90),
        button::Status::Pressed => Color::from_rgba(0.14, 0.19, 0.28, 0.95),
        _ => Color::from_rgba(0.11, 0.15, 0.22, 0.85),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: TITLE_TEXT,
        border: Border {
            color: CARD_BORDER,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

fn muted_button_style(_theme: &Theme, _status: button::Status) -> button::Style {
    button::Style {
        background: Some(Background::Color(Color::from_rgba(0.09, 0.12, 0.17, 0.55))),
        text_color: SUBTITLE_TEXT,
        border: Border {
            color: Color::from_rgba(0.23, 0.30, 0.41, 0.45),
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

impl Drop for MuzoinkS1 {
    fn drop(&mut self) {
        // Explicit shutdown order: release idle-inhibit, persist settings,
        // stop PipeWire audio stream BEFORE closing MIDI ports.
        self.awake.release();
        self.settings.save();
        let _ = self._audio.take();
        self.midi.close();
    }
}

fn accent_button_style(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => Color::from_rgb(0.45, 0.72, 1.0),
        _ => ACCENT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: ROOT_BG,
        border: Border {
            color: ACCENT,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}
