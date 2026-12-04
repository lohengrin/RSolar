# RSolar

A lightweight, modern replacement for Logitech's discontinued **Solar App**, for the **K750 Solar** keyboard (Unifying receiver).

![UI](RSolar.png)

## Features

- Pops up when you press the keyboard's dedicated **Solar key** (press again to hide)
- Live light level (lux gauge with digital readout)
- Battery charge and status
- Time of the last measurement, or a warning when the receiver is not connected
- Charge / light history (about one sample per hour, plus one whenever the charge changes or a light level is due; the last 7 days are shown, 30 days are kept)
- English and French UI (system language; override with `RSOLAR_LANG=en|fr`)
- Tray icon with *Show / Hide*, *Start at login* and *Quit*
- Small footprint: the resident tray process uses ~14 MB; the popup window is a separate process that only
  exists while it is open

## Install (Windows)

Download `rsolar-<version>-windows-x64.msi` from the releases page. It installs per user (no admin rights), adds a
Start Menu shortcut, and offers *Start RSolar automatically at login* (selected by default). Silent install without
autostart: `msiexec /i rsolar-<version>-windows-x64.msi /qn REMOVE=Autostart`. A portable `.zip` is also published.
The installers are not code-signed, so Windows SmartScreen may warn on first run.

## Install (Linux)

Packages for x86_64 are attached to each release (built on Ubuntu 22.04, glibc 2.35 or newer):

- **Debian/Ubuntu:** `sudo apt install ./rsolar_<version>-1_amd64.deb`
- **Fedora/openSUSE:** `sudo dnf install ./rsolar-<version>-1.x86_64.rpm`
- **Any distribution:** unpack `rsolar-<version>-linux-x86_64.tar.gz` and run `sudo ./install.sh` (or `./install.sh`
  for a per-user install under `~/.local`; it then prints the `sudo` command needed for the udev rule)

The packages install the udev rule and reload udev; **unplug and replug the receiver afterwards**. The packages
themselves have not been tested on real hardware yet (see [Linux](#linux)).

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

## Linux

Linux is a secondary target. A build from source has been run on Ubuntu (GNOME, Wayland) with a K750 on a
Unifying receiver: the keyboard is detected, history is recorded and the Solar key opens the popup. The release
packages and the udev rule below are still untested on real hardware (that machine already had access to the
receiver through Solaar's udev rule).

1. Install build dependencies (Debian/Ubuntu names):

   ```bash
   sudo apt-get install libudev-dev libgtk-3-dev libxdo-dev libayatana-appindicator3-dev
   ```

2. Give your user access to the receiver's `hidraw` device with the provided udev rule, then unplug and replug
   the receiver:

   ```bash
   sudo cp packaging/linux/99-rsolar.rules /etc/udev/rules.d/
   sudo udevadm control --reload-rules && sudo udevadm trigger
   ```

3. Run `cargo run --release`. Data lives in `~/.local/share/rsolar/`, and *Start at login* creates an entry in
   `~/.config/autostart/`.

Caveats: the tray icon needs an AppIndicator/StatusNotifier host (GNOME needs the *AppIndicator* extension), and
window placement / always-on-top are not guaranteed under Wayland. Logitech's own Solaar must not be running at
the same time if it holds the receiver exclusively.

## Status

Tested on Windows 11 with a K750 on a Unifying receiver; partly tested on Ubuntu (see [Linux](#linux)).

## Acknowledgements

Protocol knowledge comes from [Solaar](https://github.com/pwr-Solaar/Solaar) and [OpenLogi](https://github.com/AprilNEA/OpenLogi).

## License

GPL-3.0-or-later. See [LICENSE](LICENSE).
