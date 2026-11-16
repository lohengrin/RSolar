mod app;
mod autostart;
mod dump;
mod listener;

fn fail(e: impl std::fmt::Display) -> ! {
    eprintln!("error: {e}");
    std::process::exit(1);
}

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("dump") => {
            if let Err(e) = dump::run() {
                fail(e);
            }
        }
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
                    rsolar dump                 protocol debugging",
            env!("CARGO_PKG_VERSION")
        ),
        _ => {
            let Some(_lock) = autostart::acquire_lock() else {
                eprintln!("RSolar is already running.");
                return;
            };
            if let Err(e) = app::run() {
                fail(e);
            }
        }
    }
}
