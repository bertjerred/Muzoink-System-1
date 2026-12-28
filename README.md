# Muzoink System 1

A wavetable synthesizer written in Rust using Iced, CPAL (PipeWire), and MIDI (`midir`).

![Muzoink System 1](assets/screenshot.png)

## Overview

- 15 built-in 4-frame wavetables across three families:
  - **Expanse:** Depths, Winter, Aurora, Quartz, Memory *(default)*
  - **Organic:** Solstice, Mycelium, Homeward, Illuminated, Domestic
  - **Crystal:** Shine, Ice, Time, Mica, Filament
- User preset saving and deletion (stored in `~/.config/muzoink/system-1/`).
- Ping-pong tape echo and FDN reverb.
- Single LFO routed to filter, morph, pitch, or tremolo.
- MIDI device selection, hot-plug polling, and CC Learn for Cutoff, Morph, Echo, and Reverb.
- Screen idle-inhibition toggle and selectable backdrop modes (Auto, Stills, Gradient).

## Build

Requires a Rust toolchain with edition 2024 support, PipeWire development libraries, and ALSA development libraries.

```bash
cargo build --release
cargo run --release
```

## Test

```bash
cargo test
```

## License

MIT — see [LICENSE](LICENSE).
