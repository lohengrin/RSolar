# RSolar

A lightweight, modern replacement for Logitech's discontinued **Solar App**, for the **K750 Solar** keyboard
(Unifying receiver).

![Original UI](LogitechSolarApp.png)

## Features

- Pops up when you press the keyboard's dedicated **Solar key** (press again to hide)
- Live light level (lux gauge with digital readout)
- Battery charge and status
- Charge / light history (last 7 days shown, 30 days kept)
- Tray icon with *Show / Hide*, *Start at login* and *Quit*
- Small footprint: the resident tray process uses ~14 MB; the popup window is a separate process that only
  exists while it is open

## Usage

```bash
cargo run --release            # run the tray application
cargo run --release -- autostart on     # start at login (off to disable, no argument shows status)
cargo run --release -- dump    # protocol debugging: lists HID interfaces and prints raw Solar events
```

Notes:

- The first run must find the keyboard on the receiver, which only works while the keyboard is awake:
  press any key on it. Its location is then cached in `%APPDATA%\rsolar\device.txt`, so later starts are instant
  even when the keyboard sleeps.
- History is stored as CSV in `%APPDATA%\rsolar\history.csv`.
- Only one instance runs at a time.
- Release builds have no console window, so `dump` and `autostart` print nothing in a plain Windows console;
  run them from `cargo run` or Git Bash.

## How it works

The K750 exposes the HID++ 2.0 *Solar Dashboard* feature (`0x4301`) through the Unifying receiver. It reports
charge, lux and a raw ADC value, and sends a notification when the Solar key is pressed. The keyboard sleeps when
idle and then ignores requests, but its key notifications still reach the receiver.

| Crate | Purpose |
|---|---|
| `rsolar-hidpp` | HID++ frames, request/response session, hidapi transport, Solar Dashboard decoding |
| `rsolar-core` | Battery status, gauge mapping, history file |
| `rsolar` | Tray daemon (`winit` + `tray-icon`) and popup (`eframe`/egui, run as `rsolar ui`) |

## Build

Requires Rust 1.89+.

```bash
cargo build --release
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Pushing a tag like `v0.1.0` builds a Windows zip and attaches it to a GitHub release.

## Status

Tested on Windows 11 with a K750 on a Unifying receiver. Linux is planned: it needs a udev rule granting access
to the receiver's `hidraw` node and has not been tried yet.

## Acknowledgements

Protocol knowledge comes from [Solaar](https://github.com/pwr-Solaar/Solaar) and
[OpenLogi](https://github.com/AprilNEA/OpenLogi).

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
