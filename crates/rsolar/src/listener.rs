//! Background thread: finds the K750, keeps the HID++ channel open and
//! forwards Solar events. Reconnects automatically.

use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

use rsolar_hidpp::hid::HidTransport;
use rsolar_hidpp::solar::decode_notification;
use rsolar_hidpp::{Error, Session, SolarEvent, SolarReading, SOLAR_DASHBOARD};

/// Events sent to the application.
#[derive(Debug, Clone, Copy)]
pub enum Event {
    Connected,
    Disconnected,
    Reading(SolarReading),
    KeyPressed,
}

/// Commands accepted by the listener.
#[derive(Debug, Clone, Copy)]
pub enum Command {
    /// Ask the keyboard for `count` reports (2 s apart).
    Refresh(u8),
}

const BACKGROUND_PERIOD: Duration = Duration::from_secs(600);
const RECONNECT_DELAY: Duration = Duration::from_secs(1);
const SCAN_TIMEOUT: Duration = Duration::from_millis(700);

/// Where the keyboard was last found. The feature index is stable, so it is
/// cached: the K750 sleeps when idle and then ignores requests, but its key
/// notifications still reach the receiver and we must keep listening for them.
#[derive(Clone, Copy)]
struct Known {
    pid: u16,
    dev: u8,
    feat: u8,
}

fn cache_path() -> Option<std::path::PathBuf> {
    dirs::data_dir().map(|d| d.join("rsolar").join("device.txt"))
}

/// Cached location from a previous run: scanning for the keyboard takes
/// tens of seconds, during which the Solar key would be ignored.
fn load_known() -> Option<Known> {
    let text = std::fs::read_to_string(cache_path()?).ok()?;
    let mut it = text.trim().split(',');
    Some(Known {
        pid: it.next()?.parse().ok()?,
        dev: it.next()?.parse().ok()?,
        feat: it.next()?.parse().ok()?,
    })
}

fn store_known(k: Option<Known>) {
    let Some(path) = cache_path() else { return };
    match k {
        Some(k) => {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(path, format!("{},{},{}", k.pid, k.dev, k.feat));
        }
        None => {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Start the listener. `notify` is called (from the listener thread) after
/// each event is queued, e.g. to wake the UI.
pub fn spawn(notify: impl Fn() + Send + 'static) -> (Receiver<Event>, Sender<Command>) {
    let (ev_tx, ev_rx) = mpsc::channel();
    let (cmd_tx, cmd_rx) = mpsc::channel();
    thread::Builder::new()
        .name("hidpp-listener".into())
        .spawn(move || {
            let mut known = load_known();
            loop {
                let r = run_session(&mut known, &ev_tx, &cmd_rx, &notify);
                if matches!(r, Err(Error::Device(_))) {
                    // Stale cache (e.g. receiver re-paired): rescan next time.
                    known = None;
                    store_known(None);
                }
                // Errors also happen with the receiver plugged in (e.g. the
                // keyboard sleeps during the first scan): don't report those.
                if !receiver_present(known) {
                    let _ = ev_tx.send(Event::Disconnected);
                    notify();
                }
                thread::sleep(RECONNECT_DELAY);
            }
        })
        .expect("failed to spawn listener thread");
    (ev_rx, cmd_tx)
}

/// Locate the keyboard. Receivers are probed in parallel because silent
/// (non-existent) device indices cost a full request timeout each.
fn scan() -> Result<(Session<HidTransport>, Known), Error> {
    let (tx, rx) = mpsc::channel();
    for (pid, transport) in HidTransport::open_all_long()? {
        let tx = tx.clone();
        thread::spawn(move || {
            let mut s = Session::new(transport);
            s.set_timeout(SCAN_TIMEOUT);
            for dev in 1..=6u8 {
                if s.ping(dev) {
                    if let Ok(feat) = s.feature_index(dev, SOLAR_DASHBOARD) {
                        s.set_timeout(Duration::from_millis(1500));
                        let _ = tx.send((s, Known { pid, dev, feat }));
                        return;
                    }
                }
            }
        });
    }
    drop(tx);
    rx.recv().map_err(|_| Error::Io("K750 not found".into()))
}

fn open_known(k: Known) -> Result<Session<HidTransport>, Error> {
    HidTransport::open_all_long()?
        .into_iter()
        .find(|(pid, _)| *pid == k.pid)
        .map(|(_, t)| Session::new(t))
        .ok_or_else(|| Error::Io("receiver not found".into()))
}

fn receiver_present(known: Option<Known>) -> bool {
    HidTransport::open_all_long().is_ok_and(|all| {
        all.iter()
            .any(|(pid, _)| known.is_none_or(|k| k.pid == *pid))
    })
}

/// Requests may time out while the keyboard sleeps; only I/O errors are fatal.
fn soft(r: Result<rsolar_hidpp::Frame, Error>) -> Result<(), Error> {
    match r {
        Err(e @ (Error::Io(_) | Error::Device(_))) => Err(e),
        _ => Ok(()),
    }
}

fn run_session(
    known: &mut Option<Known>,
    ev: &Sender<Event>,
    cmd: &Receiver<Command>,
    notify: &impl Fn(),
) -> Result<(), Error> {
    let (mut s, k) = match *known {
        Some(k) => (open_known(k)?, k),
        None => scan()?,
    };
    if known.is_none() {
        store_known(Some(k));
    }
    *known = Some(k);
    let (dev, feat) = (k.dev, k.feat);
    let send = |e: Event| {
        let _ = ev.send(e);
        notify();
    };
    send(Event::Connected);
    soft(s.request(dev, feat, 0, &[1, 2]))?;
    let mut next_background = Instant::now() + BACKGROUND_PERIOD;

    loop {
        while let Ok(Command::Refresh(n)) = cmd.try_recv() {
            soft(s.request(dev, feat, 0, &[n, 2]))?;
        }
        if Instant::now() >= next_background {
            soft(s.request(dev, feat, 0, &[1, 2]))?;
            next_background = Instant::now() + BACKGROUND_PERIOD;
        }
        let Some(f) = s.next_frame(Duration::from_millis(500))? else {
            continue;
        };
        // HID++ 1.0 "device connection" notification: the keyboard just woke
        // up or reconnected; re-arm the report chain.
        if f.device_index == dev && f.feature_index == 0x41 {
            soft(s.request(dev, feat, 0, &[1, 2]))?;
            continue;
        }
        if f.device_index != dev || f.feature_index != feat {
            continue;
        }
        match decode_notification(&f) {
            Some(SolarEvent::Reading(r)) => send(Event::Reading(r)),
            Some(SolarEvent::KeyPressed) => send(Event::KeyPressed),
            None => {}
        }
    }
}
