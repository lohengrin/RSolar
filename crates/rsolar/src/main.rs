// No console window for the tray daemon in release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod autostart;
mod daemon;
mod dump;
mod i18n;
mod icon;
mod listener;
mod paths;
mod ui;

fn fail(e: impl std::fmt::Display) -> ! {
    eprintln!("error: {e}");
    std::process::exit(1);
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("ui") => ui::run().unwrap_or_else(|e| fail(e)),
        Some("dump") => dump::run().unwrap_or_else(|e| fail(e)),
        Some("autostart") => match std::env::args().nth(2).as_deref() {
            Some("on") => autostart::set_enabled(true).unwrap_or_else(|e| fail(e)),
            Some("off") => autostart::set_enabled(false).unwrap_or_else(|e| fail(e)),
            _ => println!(
                "autostart: {}",
                if autostart::is_enabled() { "on" } else { "off" }
            ),
        },
        Some("--help" | "-h") => println!(
            "RSolar {}\n\
             usage: rsolar                      run the tray application\n       \
                    rsolar autostart [on|off]   start at login\n       \
                    rsolar ui                   popup window (started by the tray app)\n       \
                    rsolar dump                 protocol debugging",
            env!("CARGO_PKG_VERSION")
        ),
        _ => {
            let Some(_lock) = autostart::acquire_lock() else {
                eprintln!("RSolar is already running.");
                return;
            };
            daemon::run().unwrap_or_else(|e| fail(e));
        }
    }
}
