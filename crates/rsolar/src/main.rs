use std::time::{Duration, Instant};

use rsolar_hidpp::hid::{list_logitech, HidTransport};
use rsolar_hidpp::solar::decode_notification;
use rsolar_hidpp::{Error, Session, SOLAR_DASHBOARD};

fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("dump") => {
            if let Err(e) = dump() {
                eprintln!("error: {e}");
                std::process::exit(1);
            }
        }
        _ => println!(
            "RSolar {} - usage: rsolar dump   (protocol debugging)",
            env!("CARGO_PKG_VERSION")
        ),
    }
}

/// Debug command: list HID interfaces, locate the K750, and print Solar events.
fn dump() -> Result<(), Error> {
    println!("Logitech HID interfaces:");
    for i in list_logitech()? {
        println!(
            "  pid={:04x} page={:04x} usage={:04x} {:?} {}",
            i.product_id, i.usage_page, i.usage, i.product, i.path
        );
    }

    let mut found = None;
    for (pid, transport) in HidTransport::open_all_long()? {
        let mut s = Session::new(transport);
        println!("receiver {pid:04x}:");
        for idx in 1..=6u8 {
            if s.ping(idx) {
                let solar = s.feature_index(idx, SOLAR_DASHBOARD);
                println!("  device index {idx}: HID++ 2.0, solar feature -> {solar:?}");
                if let Ok(f) = solar {
                    found = Some((s, idx, f));
                    break;
                }
            } else {
                println!("  device index {idx}: no answer");
            }
        }
        if found.is_some() {
            break;
        }
    }
    let Some((mut s, dev, feat)) = found else {
        println!("No device exposing the Solar Dashboard (0x4301) was found.");
        return Ok(());
    };

    // Ask for a chain of 15 reports, 2 s apart (as Solaar does after a key press).
    let r = s.request(dev, feat, 0, &[15, 2]);
    println!("start-report-chain response: {r:?}");
    println!("Listening 60 s: cover/uncover the panel and press the Solar key...");

    let end = Instant::now() + Duration::from_secs(60);
    while Instant::now() < end {
        if let Some(f) = s.next_frame(Duration::from_millis(500))? {
            if f.device_index == dev && f.feature_index == feat {
                println!(
                    "solar frame: fn={:#x} {:02x?} -> {:?}",
                    f.function,
                    f.params,
                    decode_notification(&f)
                );
            } else {
                println!(
                    "other frame: dev={} feat={:#04x} fn={:#x} {:02x?}",
                    f.device_index, f.feature_index, f.function, f.params
                );
            }
        }
    }
    Ok(())
}
