# RSolar

A lightweight, modern replacement for Logitech's discontinued **Solar App**, for the **K750 Solar** keyboard.

![Original UI](LogitechSolarApp.png)

## Goals

- Live light level (lux gauge), battery charge and charge history
- Pops up (toggle) when the keyboard's dedicated Solar key is pressed
- Small resident tray process, quick popup, low memory footprint
- Windows first, portable to Linux

## Status

Early development. Currently implemented: HID++ framing and Solar Dashboard decoding
(`rsolar-hidpp`), display helpers (`rsolar-core`). UI, tray and HID transport are next.

## Layout

| Crate | Purpose |
|---|---|
| `rsolar-hidpp` | HID++ frames and Solar Dashboard (feature `0x4301`) decoding |
| `rsolar-core` | Battery status, gauge mapping, history (planned) |
| `rsolar` | Application binary (tray, egui popup) |

## Build

```bash
cargo build --release
cargo test --workspace
```

## Acknowledgements

Protocol knowledge comes from [Solaar](https://github.com/pwr-Solaar/Solaar) and
[OpenLogi](https://github.com/AprilNEA/OpenLogi).

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
