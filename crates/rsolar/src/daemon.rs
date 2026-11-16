//! Resident part: tray icon, HID++ listener and history recording. The popup
//! is a separate short-lived `rsolar ui` process so that no GPU driver stays
//! loaded while the window is closed.

use std::io::Write;
use std::process::{Child, ChildStdin, Command as Proc, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use rsolar_core::history::{now_secs, History, Sample};
use rsolar_hidpp::SolarReading;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

use crate::i18n::tr;
use crate::listener::{self, Command, Event};
use crate::{autostart, paths};

const RETENTION_SECS: u64 = 30 * 24 * 3600;
const SAMPLE_INTERVAL_SECS: u64 = 3600;
const KEY_DEBOUNCE: Duration = Duration::from_millis(400);
const REAP_PERIOD: Duration = Duration::from_secs(1);
/// A Refresh(15) burst lasts 15 x 2 s; renew it before it runs out while the popup is open.
const REFRESH_PERIOD: Duration = Duration::from_secs(20);

enum Ui {
    Toggle,
    Autostart,
    Quit,
}

struct UiProcess {
    child: Child,
    stdin: ChildStdin,
}

struct Daemon {
    proxy: EventLoopProxy<()>,
    events: Receiver<Event>,
    commands: Sender<Command>,
    ui_tx: Sender<Ui>,
    ui_rx: Receiver<Ui>,
    history: Option<History>,
    reading: Option<SolarReading>,
    popup: Option<UiProcess>,
    last_toggle: Instant,
    last_refresh: Instant,
    tray: Option<(TrayIcon, CheckMenuItem)>,
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::<()>::with_user_event().build()?;
    let proxy = event_loop.create_proxy();
    let wake = proxy.clone();
    let (events, commands) = listener::spawn(move || {
        let _ = wake.send_event(());
    });
    let history = paths::history_file()
        .and_then(|p| History::open(p, RETENTION_SECS, SAMPLE_INTERVAL_SECS, now_secs()).ok());
    let (ui_tx, ui_rx) = mpsc::channel();
    let mut daemon = Daemon {
        proxy,
        events,
        commands,
        ui_tx,
        ui_rx,
        history,
        reading: None,
        popup: None,
        last_toggle: Instant::now() - KEY_DEBOUNCE,
        last_refresh: Instant::now(),
        tray: None,
    };
    event_loop.run_app(&mut daemon)?;
    Ok(())
}

fn tray_icon_image() -> Icon {
    let (rgba, w, h) = crate::icon::tray_rgba();
    Icon::from_rgba(rgba, w, h).expect("valid icon")
}

impl Daemon {
    fn build_tray(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let menu = Menu::new();
        let show = MenuItem::new(tr().tray_show_hide, true, None);
        let auto = CheckMenuItem::new(tr().tray_autostart, true, autostart::is_enabled(), None);
        let quit = MenuItem::new(tr().tray_quit, true, None);
        menu.append_items(&[&show, &auto, &quit])?;
        let (show_id, auto_id, quit_id) = (show.id().clone(), auto.id().clone(), quit.id().clone());

        let (tx, wake) = (self.ui_tx.clone(), self.proxy.clone());
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            let msg = if e.id == show_id {
                Ui::Toggle
            } else if e.id == auto_id {
                Ui::Autostart
            } else if e.id == quit_id {
                Ui::Quit
            } else {
                return;
            };
            let _ = tx.send(msg);
            let _ = wake.send_event(());
        }));
        let (tx, wake) = (self.ui_tx.clone(), self.proxy.clone());
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                let _ = tx.send(Ui::Toggle);
                let _ = wake.send_event(());
            }
        }));
        let tray = TrayIconBuilder::new()
            .with_tooltip("RSolar")
            .with_icon(tray_icon_image())
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        self.tray = Some((tray, auto));
        Ok(())
    }

    /// Forget the popup if its process has exited.
    fn reap(&mut self) {
        if let Some(p) = &mut self.popup {
            if !matches!(p.child.try_wait(), Ok(None)) {
                self.popup = None;
            }
        }
    }

    fn close_popup(&mut self) {
        if let Some(mut p) = self.popup.take() {
            let _ = p.child.kill();
            let _ = p.child.wait();
        }
    }

    fn open_popup(&mut self) {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let mut cmd = Proc::new(exe);
        cmd.arg("ui").stdin(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let Ok(mut child) = cmd.spawn() else { return };
        let Some(stdin) = child.stdin.take() else {
            let _ = child.kill();
            return;
        };
        self.popup = Some(UiProcess { child, stdin });
        if let Some(r) = self.reading {
            self.send_reading(r);
        }
        // Live updates while the window is open.
        let _ = self.commands.send(Command::Refresh(15));
        self.last_refresh = Instant::now();
    }

    fn toggle(&mut self) {
        if self.last_toggle.elapsed() < KEY_DEBOUNCE {
            return;
        }
        self.last_toggle = Instant::now();
        self.reap();
        if self.popup.is_some() {
            self.close_popup();
        } else {
            self.open_popup();
        }
    }

    fn send_reading(&mut self, r: SolarReading) {
        let Some(p) = &mut self.popup else { return };
        let lux = r.lux.map_or("-".to_owned(), |l| l.to_string());
        if writeln!(p.stdin, "R {} {lux}", r.charge).is_err() {
            self.popup = None;
        }
    }

    fn drain(&mut self, el: &ActiveEventLoop) {
        while let Ok(e) = self.events.try_recv() {
            match e {
                Event::Connected | Event::Disconnected => {}
                Event::KeyPressed => self.toggle(),
                Event::Reading(r) => {
                    let merged = SolarReading {
                        lux: r.lux.or_else(|| self.reading.and_then(|p| p.lux)),
                        ..r
                    };
                    self.reading = Some(merged);
                    if let Some(h) = &mut self.history {
                        let _ = h.record(Sample {
                            unix_secs: now_secs(),
                            charge: r.charge,
                            lux: r.lux,
                        });
                    }
                    self.send_reading(merged);
                }
            }
        }
        while let Ok(u) = self.ui_rx.try_recv() {
            match u {
                Ui::Toggle => self.toggle(),
                Ui::Autostart => {
                    if let Some((_, item)) = &self.tray {
                        // The item has already flipped its own check state.
                        let want = item.is_checked();
                        if autostart::set_enabled(want).is_err() {
                            item.set_checked(!want);
                        }
                    }
                }
                Ui::Quit => {
                    self.close_popup();
                    el.exit();
                }
            }
        }
    }
}

impl ApplicationHandler<()> for Daemon {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.tray.is_none() {
            if let Err(e) = self.build_tray() {
                eprintln!("error: cannot create tray icon: {e}");
                el.exit();
            }
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, (): ()) {
        self.drain(el);
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.reap();
        if self.popup.is_some() && self.last_refresh.elapsed() >= REFRESH_PERIOD {
            let _ = self.commands.send(Command::Refresh(15));
            self.last_refresh = Instant::now();
        }
        el.set_control_flow(if self.popup.is_some() {
            ControlFlow::WaitUntil(Instant::now() + REAP_PERIOD)
        } else {
            ControlFlow::Wait
        });
    }
}
