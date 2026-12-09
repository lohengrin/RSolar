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
    /// When `reading` was received (Unix seconds).
    reading_at: u64,
    connected: bool,
    popup: Option<UiProcess>,
    last_toggle: Instant,
    last_refresh: Instant,
    #[cfg(not(target_os = "linux"))]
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
        reading_at: 0,
        connected: true,
        popup: None,
        last_toggle: Instant::now() - KEY_DEBOUNCE,
        last_refresh: Instant::now(),
        #[cfg(not(target_os = "linux"))]
        tray: None,
    };
    #[cfg(target_os = "linux")]
    spawn_gtk_tray(daemon.ui_tx.clone(), daemon.proxy.clone())?;
    event_loop.run_app(&mut daemon)?;
    Ok(())
}

fn tray_icon_image() -> Icon {
    let (rgba, w, h) = crate::icon::tray_rgba();
    Icon::from_rgba(rgba, w, h).expect("valid icon")
}

fn build_tray(
    ui_tx: &Sender<Ui>,
    proxy: &EventLoopProxy<()>,
) -> Result<(TrayIcon, CheckMenuItem), Box<dyn std::error::Error>> {
    let menu = Menu::new();
    let show = MenuItem::new(tr().tray_show_hide, true, None);
    let auto = CheckMenuItem::new(tr().tray_autostart, true, autostart::is_enabled(), None);
    let quit = MenuItem::new(tr().tray_quit, true, None);
    menu.append_items(&[&show, &auto, &quit])?;
    let (show_id, auto_id, quit_id) = (show.id().clone(), auto.id().clone(), quit.id().clone());

    let (tx, wake) = (ui_tx.clone(), proxy.clone());
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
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
    })));
    let (tx, wake) = (ui_tx.clone(), proxy.clone());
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
    Ok((tray, auto))
}

/// Name of the application icon in the freedesktop icon theme (installed by the
/// packages and by `install.sh` as `.../hicolor/<size>/apps/rsolar.png`).
#[cfg(target_os = "linux")]
const THEME_ICON: &str = "rsolar";

/// Linux tray published with a theme icon *name*.
///
/// `tray-icon` publishes a path to a temporary PNG, which some panels cannot
/// load (Raspberry Pi OS's `wf-panel-pi` shows an invisible icon, with a working
/// menu). Every StatusNotifier host can resolve a theme icon name, so use that
/// whenever the icon is installed. Returns `None` when it is not (running from
/// a build tree), so the caller falls back to `tray-icon`.
#[cfg(target_os = "linux")]
fn build_theme_tray(
    ui_tx: &Sender<Ui>,
    proxy: &EventLoopProxy<()>,
) -> Option<Box<dyn std::any::Any>> {
    use gtk::prelude::*;
    use libappindicator::{AppIndicator, AppIndicatorStatus};

    if !gtk::IconTheme::default()?.has_icon(THEME_ICON) {
        return None;
    }
    let notify = |tx: &Sender<Ui>, wake: &EventLoopProxy<()>, msg: Ui| {
        let _ = tx.send(msg);
        let _ = wake.send_event(());
    };

    let mut menu = gtk::Menu::new();
    let show = gtk::MenuItem::with_label(tr().tray_show_hide);
    let auto = gtk::CheckMenuItem::with_label(tr().tray_autostart);
    auto.set_active(autostart::is_enabled());
    let quit = gtk::MenuItem::with_label(tr().tray_quit);
    let (tx, wake) = (ui_tx.clone(), proxy.clone());
    show.connect_activate(move |_| notify(&tx, &wake, Ui::Toggle));
    let (tx, wake) = (ui_tx.clone(), proxy.clone());
    auto.connect_activate(move |_| notify(&tx, &wake, Ui::Autostart));
    let (tx, wake) = (ui_tx.clone(), proxy.clone());
    quit.connect_activate(move |_| notify(&tx, &wake, Ui::Quit));
    menu.append(&show);
    menu.append(&auto);
    menu.append(&quit);
    menu.show_all();

    let mut indicator = AppIndicator::new("RSolar", "");
    indicator.set_title("RSolar");
    indicator.set_icon_full(THEME_ICON, "RSolar");
    indicator.set_status(AppIndicatorStatus::Active);
    indicator.set_menu(&mut menu);
    Some(Box::new((indicator, menu)))
}

#[cfg(target_os = "linux")]
fn build_linux_tray(
    ui_tx: &Sender<Ui>,
    proxy: &EventLoopProxy<()>,
) -> Result<Box<dyn std::any::Any>, Box<dyn std::error::Error>> {
    match build_theme_tray(ui_tx, proxy) {
        Some(tray) => Ok(tray),
        None => Ok(Box::new(build_tray(ui_tx, proxy)?)),
    }
}

/// The tray needs a GTK main loop on the thread that owns the icon, which
/// `winit` does not provide, so the tray gets a thread of its own.
#[cfg(target_os = "linux")]
fn spawn_gtk_tray(ui_tx: Sender<Ui>, proxy: EventLoopProxy<()>) -> Result<(), String> {
    let (ready_tx, ready_rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("gtk-tray".into())
        .spawn(move || {
            let tray = gtk::init()
                .map_err(|e| e.to_string())
                .and_then(|()| build_linux_tray(&ui_tx, &proxy).map_err(|e| e.to_string()));
            match tray {
                Ok(_tray) => {
                    let _ = ready_tx.send(Ok(()));
                    gtk::main();
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            }
        })
        .map_err(|e| e.to_string())?;
    ready_rx
        .recv()
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("cannot create tray icon: {e}"))
}

impl Daemon {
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
        self.send_connected();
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

    /// Write one line of the popup protocol (see `ui`), if it is open.
    fn send_line(&mut self, line: &str) {
        let Some(p) = &mut self.popup else { return };
        if writeln!(p.stdin, "{line}").is_err() {
            self.popup = None;
        }
    }

    fn send_reading(&mut self, r: SolarReading) {
        let lux = r.lux.map_or("-".to_owned(), |l| l.to_string());
        self.send_line(&format!("R {} {lux} {}", r.charge, self.reading_at));
    }

    fn send_connected(&mut self) {
        self.send_line(&format!("C {}", u8::from(self.connected)));
    }

    fn set_connected(&mut self, connected: bool) {
        if self.connected != connected {
            self.connected = connected;
            self.send_connected();
        }
    }

    fn drain(&mut self, el: &ActiveEventLoop) {
        while let Ok(e) = self.events.try_recv() {
            match e {
                Event::Connected => self.set_connected(true),
                Event::Disconnected => self.set_connected(false),
                Event::KeyPressed => self.toggle(),
                Event::Reading(r) => {
                    let merged = SolarReading {
                        lux: r.lux.or_else(|| self.reading.and_then(|p| p.lux)),
                        ..r
                    };
                    self.reading = Some(merged);
                    self.reading_at = now_secs();
                    if let Some(h) = &mut self.history {
                        let _ = h.record(Sample {
                            unix_secs: self.reading_at,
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
                // The menu item lives on the GTK thread and has already
                // flipped its own check state; follow it.
                #[cfg(target_os = "linux")]
                Ui::Autostart => {
                    if let Err(e) = autostart::set_enabled(!autostart::is_enabled()) {
                        eprintln!("error: cannot change autostart: {e}");
                    }
                }
                #[cfg(not(target_os = "linux"))]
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
    #[cfg(target_os = "linux")]
    fn resumed(&mut self, _: &ActiveEventLoop) {}

    #[cfg(not(target_os = "linux"))]
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.tray.is_none() {
            match build_tray(&self.ui_tx, &self.proxy) {
                Ok(tray) => self.tray = Some(tray),
                Err(e) => {
                    eprintln!("error: cannot create tray icon: {e}");
                    el.exit();
                }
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
