//! egui popup + tray icon.

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Instant;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Shape, Stroke, Vec2,
};
use rsolar_core::history::{History, Sample};
use rsolar_core::{gauge_position, BatteryStatus, GAUGE_MAX_LUX};
use rsolar_hidpp::SolarReading;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::autostart;
use crate::listener::{self, Command, Event};

const RETENTION_SECS: u64 = 30 * 24 * 3600;
const SAMPLE_INTERVAL_SECS: u64 = 300;
const OFFSCREEN: Pos2 = Pos2::new(-10_000.0, -10_000.0);
const WINDOW_SIZE: Vec2 = Vec2::new(320.0, 620.0);
const KEY_DEBOUNCE: Duration = Duration::from_millis(400);

const BG: Color32 = Color32::from_rgb(24, 26, 30);
const PANEL: Color32 = Color32::from_rgb(34, 37, 43);
const TEXT: Color32 = Color32::from_rgb(225, 228, 232);
const MUTED: Color32 = Color32::from_rgb(130, 136, 146);
const ACCENT: Color32 = Color32::from_rgb(255, 196, 61);

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Battery,
    History,
}

enum Ui {
    Autostart,
    Toggle,
    Quit,
}

struct App {
    events: Receiver<Event>,
    commands: Sender<Command>,
    ui_events: Receiver<Ui>,
    history: Option<History>,
    reading: Option<SolarReading>,
    connected: bool,
    visible: bool,
    quitting: bool,
    tab: Tab,
    last_toggle: Instant,
    autostart_item: CheckMenuItem,
    _tray: TrayIcon,
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RSolar")
            .with_inner_size(WINDOW_SIZE)
            .with_resizable(false)
            .with_maximize_button(false)
            .with_always_on_top()
            // A hidden window is never redrawn, so the "hidden" state is an
            // off-screen window without taskbar entry; this keeps update() running.
            .with_position(OFFSCREEN)
            .with_taskbar(false),
        ..Default::default()
    };
    eframe::run_native(
        "RSolar",
        options,
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)?))),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn tray_icon_image() -> Icon {
    // 32x32 yellow disc, transparent corners.
    let n = 32u32;
    let mut rgba = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (x as f32 - 15.5, y as f32 - 15.5);
            let inside = dx * dx + dy * dy <= 14.0 * 14.0;
            rgba.extend_from_slice(if inside {
                &[255, 196, 61, 255]
            } else {
                &[0, 0, 0, 0]
            });
        }
    }
    Icon::from_rgba(rgba, n, n).expect("valid icon")
}

impl App {
    fn new(ctx: &egui::Context) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        configure_style(ctx);

        let wake = ctx.clone();
        let (events, commands) = {
            let (e, c) = listener::spawn(move || wake.request_repaint());
            (e, c)
        };

        // Tray menu + click handling, forwarded into one channel.
        let menu = Menu::new();
        let show = MenuItem::new("Show / Hide", true, None);
        let quit = MenuItem::new("Quit", true, None);
        let autostart_item =
            CheckMenuItem::new("Start at login", true, autostart::is_enabled(), None);
        menu.append_items(&[&show, &autostart_item, &quit])?;
        let (show_id, quit_id, auto_id): (MenuId, MenuId, MenuId) = (
            show.id().clone(),
            quit.id().clone(),
            autostart_item.id().clone(),
        );

        let (ui_tx, ui_events) = mpsc::channel();
        let (tx1, c1) = (ui_tx.clone(), ctx.clone());
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            if e.id == show_id {
                let _ = tx1.send(Ui::Toggle);
            } else if e.id == auto_id {
                let _ = tx1.send(Ui::Autostart);
            } else if e.id == quit_id {
                let _ = tx1.send(Ui::Quit);
            }
            c1.request_repaint();
        }));
        let c2 = ctx.clone();
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                let _ = ui_tx.send(Ui::Toggle);
                c2.request_repaint();
            }
        }));
        let tray = TrayIconBuilder::new()
            .with_tooltip("RSolar")
            .with_icon(tray_icon_image())
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;

        let path = dirs::data_dir().map(|d| d.join("rsolar").join("history.csv"));
        let history = path
            .and_then(|p| History::open(p, RETENTION_SECS, SAMPLE_INTERVAL_SECS, now_secs()).ok());

        Ok(Self {
            events,
            commands,
            ui_events,
            history,
            reading: None,
            connected: false,
            visible: false,
            quitting: false,
            tab: Tab::Battery,
            last_toggle: Instant::now() - KEY_DEBOUNCE,
            autostart_item,
            _tray: tray,
        })
    }

    fn toggle(&mut self, ctx: &egui::Context) {
        if self.last_toggle.elapsed() < KEY_DEBOUNCE {
            return;
        }
        self.last_toggle = Instant::now();
        self.set_visible(ctx, !self.visible);
    }

    fn set_visible(&mut self, ctx: &egui::Context, visible: bool) {
        self.visible = visible;
        if visible {
            // Bottom-right corner of the primary monitor, above the taskbar.
            let pos = ctx
                .input(|i| i.viewport().monitor_size)
                .map_or(Pos2::new(100.0, 100.0), |m| {
                    Pos2::new(m.x - WINDOW_SIZE.x - 16.0, m.y - WINDOW_SIZE.y - 72.0)
                });
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            // Live updates while the window is open.
            let _ = self.commands.send(Command::Refresh(15));
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(OFFSCREEN));
        }
    }

    fn drain(&mut self, ctx: &egui::Context) {
        while let Ok(e) = self.events.try_recv() {
            match e {
                Event::Connected => self.connected = true,
                Event::Disconnected => self.connected = false,
                Event::KeyPressed => self.toggle(ctx),
                Event::Reading(r) => {
                    self.reading = Some(SolarReading {
                        lux: r.lux.or_else(|| self.reading.and_then(|p| p.lux)),
                        ..r
                    });
                    if let Some(h) = &mut self.history {
                        let _ = h.record(Sample {
                            unix_secs: now_secs(),
                            charge: r.charge,
                            lux: r.lux,
                        });
                    }
                }
            }
        }
        while let Ok(u) = self.ui_events.try_recv() {
            match u {
                Ui::Toggle => self.toggle(ctx),
                Ui::Autostart => {
                    // The item has already flipped its own check state.
                    let want = self.autostart_item.is_checked();
                    if autostart::set_enabled(want).is_err() {
                        self.autostart_item.set_checked(!want);
                    }
                }
                Ui::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain(ctx);

        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting {
            // Closing the window only hides it; the tray menu quits.
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.set_visible(ctx, false);
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(16.0))
            .show(ctx, |ui| {
                gauge(ui, self.reading.and_then(|r| r.lux));
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.tab, Tab::Battery, "Battery");
                    ui.selectable_value(&mut self.tab, Tab::History, "History");
                });
                ui.add_space(8.0);
                match self.tab {
                    Tab::Battery => battery(ui, self.reading.map(|r| r.charge)),
                    Tab::History => history_chart(ui, self.history.as_ref()),
                }
                ui.add_space(8.0);
                if !self.connected {
                    ui.colored_label(
                        MUTED,
                        "Keyboard not found – press any key on it to wake it.",
                    );
                }
            });
    }
}

fn configure_style(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = ACCENT.gamma_multiply(0.35);
    ctx.set_visuals(v);
}

fn arc(center: Pos2, r: f32, a0: f32, a1: f32, n: usize) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            center + r * Vec2::angled(a)
        })
        .collect()
}

fn ramp(t: f32) -> Color32 {
    let lerp = |a: [u8; 3], b: [u8; 3], k: f32| {
        let m = |i: usize| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * k) as u8;
        Color32::from_rgb(m(0), m(1), m(2))
    };
    let (red, yellow, green) = ([225, 70, 60], [235, 195, 50], [70, 205, 90]);
    if t < 0.5 {
        lerp(red, yellow, t * 2.0)
    } else {
        lerp(yellow, green, (t - 0.5) * 2.0)
    }
}

fn gauge(ui: &mut egui::Ui, lux: Option<u16>) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 270.0), Sense::hover());
    let p = ui.painter();
    let c = Pos2::new(rect.center().x, rect.top() + 130.0);
    let r = 110.0;
    let (a0, sweep) = (135f32.to_radians(), 270f32.to_radians());

    p.circle_filled(c, r + 14.0, PANEL);
    p.circle_stroke(c, r + 14.0, Stroke::new(1.0_f32, Color32::from_gray(60)));

    // Colour ramp arc.
    let steps = 90;
    for i in 0..steps {
        let t0 = i as f32 / steps as f32;
        let t1 = (i + 1) as f32 / steps as f32;
        p.add(Shape::line(
            arc(c, r, a0 + sweep * t0, a0 + sweep * t1 + 0.01, 2),
            Stroke::new(8.0_f32, ramp(t0)),
        ));
    }

    // Ticks and labels (square-root scale, like the original dial).
    for v in [0.0_f32, 25.0, 50.0, 100.0, 250.0, GAUGE_MAX_LUX] {
        let t = gauge_position(v as u16);
        let a = a0 + sweep * t;
        let dir = Vec2::angled(a);
        p.line_segment(
            [c + (r - 14.0) * dir, c + (r - 4.0) * dir],
            Stroke::new(2.0_f32, MUTED),
        );
        p.text(
            c + (r - 30.0) * dir,
            Align2::CENTER_CENTER,
            format!("{v}"),
            FontId::proportional(13.0),
            MUTED,
        );
    }

    // Needle.
    let t = lux.map_or(0.0, gauge_position);
    let dir = Vec2::angled(a0 + sweep * t);
    p.line_segment([c, c + (r - 22.0) * dir], Stroke::new(3.5_f32, ACCENT));
    p.circle_filled(c, 9.0, Color32::from_gray(200));
    p.circle_filled(c, 4.0, PANEL);

    // Digital readout.
    let ro = Rect::from_center_size(c + Vec2::new(0.0, r * 0.62), Vec2::new(96.0, 34.0));
    p.rect_filled(ro, Rounding::same(6.0), Color32::from_rgb(14, 15, 18));
    p.text(
        ro.center(),
        Align2::CENTER_CENTER,
        lux.map_or("--".to_owned(), |l| l.to_string()),
        FontId::monospace(24.0),
        ACCENT,
    );
    p.text(
        c + Vec2::new(0.0, r * 0.62 + 28.0),
        Align2::CENTER_CENTER,
        "LUX",
        FontId::proportional(12.0),
        MUTED,
    );
}

fn battery(ui: &mut egui::Ui, charge: Option<u8>) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 150.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(12.0), PANEL);

    let body = Rect::from_center_size(rect.center() - Vec2::new(8.0, 14.0), Vec2::new(200.0, 70.0));
    p.rect_stroke(
        body,
        Rounding::same(8.0),
        Stroke::new(2.0_f32, Color32::from_gray(150)),
    );
    p.rect_filled(
        Rect::from_center_size(
            Pos2::new(body.right() + 7.0, body.center().y),
            Vec2::new(8.0, 28.0),
        ),
        Rounding::same(2.0),
        Color32::from_gray(150),
    );
    let pct = f32::from(charge.unwrap_or(0)) / 100.0;
    let inner = body.shrink(5.0);
    let fill = Rect::from_min_size(inner.min, Vec2::new(inner.width() * pct, inner.height()));
    p.rect_filled(fill, Rounding::same(5.0), ramp(pct.max(0.05)));
    p.text(
        body.center(),
        Align2::CENTER_CENTER,
        charge.map_or("--".to_owned(), |c| format!("{c}%")),
        FontId::proportional(26.0),
        Color32::WHITE,
    );

    let status = charge.map_or("Unknown", |c| match BatteryStatus::from_charge(c) {
        BatteryStatus::Critical => "Critical",
        BatteryStatus::Low => "Low",
        BatteryStatus::Good => "Good",
        BatteryStatus::Excellent => "Excellent",
    });
    p.text(
        Pos2::new(rect.center().x, rect.bottom() - 28.0),
        Align2::CENTER_CENTER,
        format!("Status: {status}"),
        FontId::proportional(16.0),
        TEXT,
    );
}

fn history_chart(ui: &mut egui::Ui, history: Option<&History>) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 150.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(12.0), PANEL);
    let plot = rect.shrink2(Vec2::new(14.0, 18.0));

    let Some(h) = history.filter(|h| h.samples().len() > 1) else {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Collecting data…",
            FontId::proportional(14.0),
            MUTED,
        );
        return;
    };
    let now = now_secs();
    let span = (7 * 24 * 3600) as f32;
    let x = |t: u64| plot.right() - plot.width() * (now.saturating_sub(t) as f32 / span).min(1.0);
    let pts = |f: &dyn Fn(&Sample) -> Option<f32>| -> Vec<Pos2> {
        h.samples()
            .iter()
            .filter_map(|s| {
                Some(Pos2::new(
                    x(s.unix_secs),
                    plot.bottom() - plot.height() * f(s)?,
                ))
            })
            .collect()
    };
    p.add(Shape::line(
        pts(&|s| s.lux.map(gauge_position)),
        Stroke::new(1.5_f32, MUTED),
    ));
    p.add(Shape::line(
        pts(&|s| Some(f32::from(s.charge) / 100.0)),
        Stroke::new(2.5_f32, ACCENT),
    ));
    p.text(
        rect.left_top() + Vec2::new(14.0, 8.0),
        Align2::LEFT_CENTER,
        "Last 7 days – charge (yellow), light (grey)",
        FontId::proportional(11.0),
        MUTED,
    );
}
