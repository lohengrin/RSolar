mod app;
mod dump;
mod listener;

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("dump") => {
            if let Err(e) = dump::run() {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        Some("--help" | "-h") => println!(
            "RSolar {}\nusage: rsolar        run the tray application\n       rsolar dump   protocol debugging",
            env!("CARGO_PKG_VERSION")
        ),
        _ => {
            if let Err(e) = app::run() {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
    }
}
