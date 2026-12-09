//! The popup window. It runs as a short-lived child process (`rsolar ui`)
//! started by the tray daemon, so no GPU driver stays resident while hidden.
//! Updates arrive on stdin as lines `R <charge> <lux|-> <unix_secs>` (a
//! reading) and `C <0|1>` (receiver connected or not).

use std::io::BufRead;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, TimeZone, Timelike};

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke,
    StrokeKind, Vec2,
};
use rsolar_core::history::{now_secs, read_samples, Sample};
use rsolar_core::{gauge_position, BatteryStatus, GAUGE_TICKS};

use crate::i18n::tr;
use crate::paths;

const MARGIN: f32 = 16.0;
const GAUGE_H: f32 = 258.0;
const STATUS_H: f32 = 16.0;
const TABS_H: f32 = 38.0;
const PANEL_H: f32 = 170.0;
const GAP: f32 = 10.0;
/// Client size that fits the content exactly (no empty space at the bottom).
const WINDOW_SIZE: Vec2 = Vec2::new(
    320.0,
    MARGIN + GAUGE_H + GAP + STATUS_H + GAP + TABS_H + GAP + PANEL_H + MARGIN,
);
const GRID: Color32 = Color32::from_rgba_premultiplied(16, 16, 16, 16);
const REPOSITORY: &str = "https://github.com/lohengrin/RSolar";
const HISTORY_RELOAD: Duration = Duration::from_secs(30);

const BG: Color32 = Color32::from_rgb(24, 26, 30);
const PANEL: Color32 = Color32::from_rgb(34, 37, 43);
const TEXT: Color32 = Color32::from_rgb(225, 228, 232);
const MUTED: Color32 = Color32::from_rgb(130, 136, 146);
const ACCENT: Color32 = Color32::from_rgb(255, 196, 61);
const ALERT: Color32 = Color32::from_rgb(225, 70, 60);
/// Opacity of the values while the receiver is missing.
const STALE_OPACITY: f32 = 0.35;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Tab {
    Battery,
    History,
}

enum Msg {
    Reading {
        charge: u8,
        lux: Option<u16>,
        unix_secs: u64,
    },
    Connected(bool),
    Eof,
}

struct UiApp {
    rx: Receiver<Msg>,
    charge: Option<u8>,
    lux: Option<u16>,
    measured_at: Option<u64>,
    connected: bool,
    samples: Vec<Sample>,
    last_load: Instant,
    tab: Tab,
    about_open: bool,
    positioned: bool,
    /// Corner position already requested while the window is still hidden.
    target: Option<Pos2>,
    frames: u32,
}

fn parse(line: &str) -> Option<Msg> {
    let mut it = line.split_whitespace();
    match it.next()? {
        "R" => Some(Msg::Reading {
            charge: it.next()?.parse().ok()?,
            lux: it.next()?.parse().ok(),
            unix_secs: it.next()?.parse().ok()?,
        }),
        "C" => Some(Msg::Connected(it.next()? == "1")),
        _ => None,
    }
}

fn load_samples() -> Vec<Sample> {
    paths::history_file().map_or_else(Vec::new, |p| {
        read_samples(&p, now_secs().saturating_sub(7 * 24 * 3600))
    })
}

/// Initial coordinate keeping the window off every monitor until it is placed.
const OFFSCREEN: f32 = -10_000.0;

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RSolar")
            .with_inner_size(WINDOW_SIZE)
            .with_resizable(false)
            .with_maximize_button(false)
            .with_minimize_button(false)
            .with_always_on_top()
            .with_icon(crate::icon::window_icon())
            .with_taskbar(false)
            // Created far off-screen so the first frame is painted before it is moved into
            // the screen corner once the monitor size is known (first frames).
            .with_position(Pos2::new(OFFSCREEN, OFFSCREEN)),
        ..Default::default()
    };
    eframe::run_native(
        "RSolar",
        options,
        Box::new(|cc| {
            configure_style(&cc.egui_ctx);
            let (tx, rx) = mpsc::channel();
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                    if let Some(m) = parse(&line) {
                        let _ = tx.send(m);
                        ctx.request_repaint();
                    }
                }
                let _ = tx.send(Msg::Eof);
                ctx.request_repaint();
            });
            Ok(Box::new(UiApp {
                rx,
                charge: None,
                lux: None,
                measured_at: None,
                connected: true,
                samples: load_samples(),
                last_load: Instant::now(),
                tab: Tab::Battery,
                about_open: false,
                positioned: false,
                target: None,
                frames: 0,
            }))
        }),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

impl eframe::App for UiApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Reading {
                    charge,
                    lux,
                    unix_secs,
                } => {
                    self.measured_at = Some(unix_secs);
                    self.charge = Some(charge);
                    self.lux = lux.or(self.lux);
                }
                Msg::Connected(c) => self.connected = c,
                // The daemon went away.
                Msg::Eof => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            }
        }
        // Escape closes the About box first, then the popup.
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !std::mem::take(&mut self.about_open)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if !self.positioned {
            self.frames += 1;
            // The window starts off-screen (already painted); take focus once it has been moved
            // into the corner, so it never shows at a wrong position or unpainted.
            let ready = if let Some(target) = self.target {
                let moved = ctx.input(|i| {
                    i.viewport()
                        .outer_rect
                        .is_some_and(|r| (r.min - target).abs().max_elem() < 2.0)
                });
                moved || self.frames >= 10
            } else {
                if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
                    let ppp = ctx
                        .input(|i| i.viewport().native_pixels_per_point)
                        .unwrap_or_else(|| ctx.pixels_per_point());
                    // Bottom-right corner of the work area (above the taskbar).
                    let (right, bottom) = rsolar_workarea::primary_work_area().map_or_else(
                        || (m.x, m.y - 72.0),
                        |r| (r.right as f32 / ppp, r.bottom as f32 / ppp),
                    );
                    let pos =
                        Pos2::new(right - WINDOW_SIZE.x - 16.0, bottom - WINDOW_SIZE.y - 16.0);
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
                    self.target = Some(pos);
                }
                // Fall back to a fixed position if the monitor size never shows up.
                let give_up = self.target.is_none() && self.frames >= 5;
                if give_up {
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(Pos2::new(
                        100.0, 100.0,
                    )));
                }
                give_up
            };
            if ready {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                self.positioned = true;
            } else {
                ctx.request_repaint();
            }
        }
        if self.last_load.elapsed() >= HISTORY_RELOAD {
            self.samples = load_samples();
            self.last_load = Instant::now();
        }
        ctx.request_repaint_after(HISTORY_RELOAD);
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();

        // Glide the needle to the new reading instead of jumping.
        let target = self.lux.map_or(0.0, gauge_position);
        let needle = ctx.animate_value_with_time(egui::Id::unique("needle"), target, 0.6);

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(MARGIN))
            .show(root, |ui| {
                let opacity = if self.connected { 1.0 } else { STALE_OPACITY };
                ui.scope(|ui| {
                    ui.multiply_opacity(opacity);
                    gauge(ui, self.lux, needle);
                });
                if about_button(ui) {
                    self.about_open = true;
                }
                ui.add_space(GAP);
                status_line(ui, self.connected, self.measured_at);
                ui.add_space(GAP);
                tabs(ui, &mut self.tab);
                ui.add_space(GAP);
                match self.tab {
                    Tab::Battery => {
                        ui.scope(|ui| {
                            ui.multiply_opacity(opacity);
                            battery(ui, self.charge);
                        });
                    }
                    Tab::History => history_chart(ui, &self.samples),
                }
            });

        if self.about_open && about_box(&ctx) {
            self.about_open = false;
        }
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

fn gauge(ui: &mut egui::Ui, lux: Option<u16>, needle: f32) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), GAUGE_H), Sense::hover());
    let p = ui.painter();
    let c = Pos2::new(rect.center().x, rect.top() + GAUGE_H / 2.0);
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

    // Ticks and labels: majors are evenly spaced, minors subdivide each interval.
    let majors = GAUGE_TICKS.len() - 1;
    for seg in 0..majors {
        for k in 0..5 {
            let t = (seg as f32 + k as f32 / 5.0) / majors as f32;
            let dir = Vec2::angled(a0 + sweep * t);
            let (len, width) = if k == 0 {
                (11.0, 2.0_f32)
            } else {
                (6.0, 1.0_f32)
            };
            p.line_segment(
                [c + (r - 4.0 - len) * dir, c + (r - 4.0) * dir],
                Stroke::new(width, MUTED),
            );
        }
    }
    // Tick mark for the last label (the loop above stops one short).
    {
        let dir = Vec2::angled(a0 + sweep);
        p.line_segment(
            [c + (r - 15.0) * dir, c + (r - 4.0) * dir],
            Stroke::new(2.0_f32, MUTED),
        );
    }
    for (i, v) in GAUGE_TICKS.iter().enumerate() {
        let dir = Vec2::angled(a0 + sweep * (i as f32 / majors as f32));
        p.text(
            c + (r - 30.0) * dir,
            Align2::CENTER_CENTER,
            v.to_string(),
            FontId::proportional(13.0),
            MUTED,
        );
    }

    // Needle.
    let dir = Vec2::angled(a0 + sweep * needle);
    p.line_segment([c, c + (r - 22.0) * dir], Stroke::new(3.5_f32, ACCENT));
    p.circle_filled(c, 9.0, Color32::from_gray(200));
    p.circle_filled(c, 4.0, PANEL);

    // Digital readout.
    let ro = Rect::from_center_size(c + Vec2::new(0.0, r * 0.62), Vec2::new(80.0, 34.0));
    p.rect_filled(ro, CornerRadius::same(6), Color32::from_rgb(14, 15, 18));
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

/// Receiver problem if any, else when the values shown were measured.
fn status_line(ui: &mut egui::Ui, connected: bool, measured_at: Option<u64>) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), STATUS_H), Sense::hover());
    let (text, color) = if !connected {
        (tr().disconnected.to_owned(), ALERT)
    } else if let Some(d) = measured_at.and_then(local) {
        let pattern = format!("{} %H:%M:%S", tr().date_format);
        let when = d.format(&pattern);
        (format!("{} : {when}", tr().last_measurement), MUTED)
    } else {
        (tr().no_measurement.to_owned(), MUTED)
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(13.0),
        color,
    );
}

/// Round "i" button in the top right corner, beside the gauge.
fn about_button(ui: &mut egui::Ui) -> bool {
    let corner = ui.max_rect().right_top();
    let rect = Rect::from_min_size(corner + Vec2::new(-24.0, 0.0), Vec2::splat(24.0));
    let response = ui
        .interact(rect, egui::Id::unique("about_button"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr().about);
    let color = if response.hovered() { ACCENT } else { MUTED };
    let p = ui.painter();
    p.circle_stroke(rect.center(), 10.0, Stroke::new(1.5_f32, color));
    p.circle_filled(rect.center() - Vec2::new(0.0, 4.5), 1.6, color);
    p.line_segment(
        [
            rect.center() - Vec2::new(0.0, 1.0),
            rect.center() + Vec2::new(0.0, 5.5),
        ],
        Stroke::new(2.5_f32, color),
    );
    response.clicked()
}

/// Link text in the accent colour: the theme's text override would hide it.
fn link(text: &str) -> RichText {
    RichText::new(text).color(ACCENT).underline()
}

/// Version, credits and project link. Returns true when it should close.
fn about_box(ctx: &egui::Context) -> bool {
    let mut close = false;
    let modal = egui::Modal::new(egui::Id::unique("about")).show(ctx, |ui| {
        ui.set_width(240.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new("RSolar").size(22.0).color(ACCENT));
            ui.label(format!("{} {}", tr().version, env!("CARGO_PKG_VERSION")));
            ui.add_space(GAP);
            ui.label(format!("{} lohengrin", tr().author));
            ui.add_space(GAP);
            ui.label(tr().protocol_credits);
            ui.hyperlink_to(link("Solaar"), "https://github.com/pwr-Solaar/Solaar");
            ui.hyperlink_to(link("OpenLogi"), "https://github.com/AprilNEA/OpenLogi");
            ui.add_space(GAP);
            ui.hyperlink_to(link(tr().project_page), REPOSITORY);
            ui.add_space(GAP);
            ui.label(RichText::new("GPL-3.0-or-later").size(11.0).color(MUTED));
            ui.label(RichText::new(tr().not_affiliated).size(11.0).color(MUTED));
            ui.add_space(GAP);
            close = ui.button(tr().close).clicked();
        });
    });
    // A click outside the box closes it too.
    close || modal.backdrop_response.clicked()
}

fn battery(ui: &mut egui::Ui, charge: Option<u8>) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), PANEL_H), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(12), PANEL);

    let body = Rect::from_center_size(rect.center() - Vec2::new(8.0, 14.0), Vec2::new(200.0, 70.0));
    p.rect_stroke(
        body,
        CornerRadius::same(8),
        Stroke::new(2.0_f32, Color32::from_gray(150)),
        StrokeKind::Middle,
    );
    p.rect_filled(
        Rect::from_center_size(
            Pos2::new(body.right() + 7.0, body.center().y),
            Vec2::new(8.0, 28.0),
        ),
        CornerRadius::same(2),
        Color32::from_gray(150),
    );
    let pct = f32::from(charge.unwrap_or(0)) / 100.0;
    let inner = body.shrink(5.0);
    let fill = Rect::from_min_size(inner.min, Vec2::new(inner.width() * pct, inner.height()));
    p.rect_filled(fill, CornerRadius::same(5), ramp(pct.max(0.05)));
    p.text(
        body.center(),
        Align2::CENTER_CENTER,
        charge.map_or("--".to_owned(), |c| format!("{c}%")),
        FontId::proportional(26.0),
        Color32::WHITE,
    );

    let status = charge.map_or(tr().status_unknown, |c| {
        match BatteryStatus::from_charge(c) {
            BatteryStatus::Critical => tr().status_critical,
            BatteryStatus::Low => tr().status_low,
            BatteryStatus::Good => tr().status_good,
            BatteryStatus::Excellent => tr().status_excellent,
        }
    });
    p.text(
        Pos2::new(rect.center().x, rect.bottom() - 28.0),
        Align2::CENTER_CENTER,
        format!("{} : {status}", tr().status),
        FontId::proportional(16.0),
        TEXT,
    );
}

/// Tick spacing candidates (seconds) for the time axis.
const TIME_STEPS: [u64; 8] = [
    3600,
    2 * 3600,
    3 * 3600,
    6 * 3600,
    12 * 3600,
    24 * 3600,
    2 * 24 * 3600,
    7 * 24 * 3600,
];

fn local(t: u64) -> Option<DateTime<Local>> {
    Local.timestamp_opt(i64::try_from(t).ok()?, 0).single()
}

fn time_label(t: u64, step: u64) -> String {
    let Some(d) = local(t) else {
        return String::new();
    };
    if step >= 24 * 3600 || (d.hour() == 0 && d.minute() == 0) {
        d.format(tr().date_format).to_string()
    } else {
        d.format("%H:%M").to_string()
    }
}

fn history_chart(ui: &mut egui::Ui, samples: &[Sample]) {
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), PANEL_H), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(12), PANEL);

    if samples.len() < 2 {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            tr().collecting,
            FontId::proportional(14.0),
            MUTED,
        );
        return;
    }

    // Time runs left (oldest) to right (now) over the last 7 days.
    let plot = Rect::from_min_max(
        rect.min + Vec2::new(36.0, 30.0),
        rect.max - Vec2::new(40.0, 26.0),
    );
    let end = now_secs();
    let start = end.saturating_sub(7 * 24 * 3600);
    let span = (end - start) as f32;
    let x = |t: u64| plot.left() + plot.width() * (t.saturating_sub(start) as f32 / span);
    let y = |f: f32| plot.bottom() - plot.height() * f;

    let label = FontId::proportional(10.0);
    let title = FontId::proportional(11.0);

    // Horizontal grid. Both Y axes share the same lines: 0..100 % on the left
    // and the dial's lux ticks on the right (same spacing as the gauge).
    let rows = GAUGE_TICKS.len() - 1;
    for (i, lux) in GAUGE_TICKS.iter().enumerate() {
        let f = i as f32 / rows as f32;
        p.line_segment(
            [Pos2::new(plot.left(), y(f)), Pos2::new(plot.right(), y(f))],
            Stroke::new(1.0_f32, GRID),
        );
        p.text(
            Pos2::new(plot.left() - 6.0, y(f)),
            Align2::RIGHT_CENTER,
            format!("{}", (f * 100.0).round()),
            label.clone(),
            ACCENT,
        );
        p.text(
            Pos2::new(plot.right() + 6.0, y(f)),
            Align2::LEFT_CENTER,
            lux.to_string(),
            label.clone(),
            MUTED,
        );
    }

    // Vertical grid on round local times.
    let offset = local(start).map_or(0, |d| i64::from(d.offset().local_minus_utc()));
    let step = TIME_STEPS
        .iter()
        .copied()
        .find(|s| (end - start) / s <= 7)
        .unwrap_or(TIME_STEPS[TIME_STEPS.len() - 1]);
    let step_i = step as i64;
    let mut t = ((start as i64 + offset + step_i - 1) / step_i) * step_i - offset;
    while t <= end as i64 {
        let tt = t as u64;
        if tt >= start {
            p.line_segment(
                [
                    Pos2::new(x(tt), plot.top()),
                    Pos2::new(x(tt), plot.bottom()),
                ],
                Stroke::new(1.0_f32, GRID),
            );
            p.text(
                Pos2::new(x(tt), plot.bottom() + 5.0),
                Align2::CENTER_TOP,
                time_label(tt, step),
                label.clone(),
                MUTED,
            );
        }
        t += step_i;
    }

    // Axis frame and titles.
    p.rect_stroke(
        plot,
        CornerRadius::ZERO,
        Stroke::new(1.0_f32, Color32::from_white_alpha(40)),
        StrokeKind::Middle,
    );
    p.text(
        Pos2::new(plot.left(), rect.top() + 14.0),
        Align2::LEFT_CENTER,
        tr().history_charge,
        title.clone(),
        ACCENT,
    );
    p.text(
        Pos2::new(plot.right(), rect.top() + 14.0),
        Align2::RIGHT_CENTER,
        tr().history_light,
        title,
        MUTED,
    );

    // Data.
    let clip = p.with_clip_rect(plot.expand(1.0));
    let pts = |f: &dyn Fn(&Sample) -> Option<f32>| -> Vec<Pos2> {
        samples
            .iter()
            .filter(|s| s.unix_secs >= start)
            .filter_map(|s| Some(Pos2::new(x(s.unix_secs), y(f(s)?))))
            .collect()
    };
    clip.add(Shape::line(
        pts(&|s| s.lux.map(gauge_position)),
        Stroke::new(1.5_f32, MUTED),
    ));
    clip.add(Shape::line(
        pts(&|s| Some(f32::from(s.charge) / 100.0)),
        Stroke::new(2.5_f32, ACCENT),
    ));
}

fn tabs(ui: &mut egui::Ui, tab: &mut Tab) {
    let (w, h, gap) = (136.0, TABS_H, 10.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        ui.add_space(((ui.available_width() - 2.0 * w - gap) / 2.0).max(0.0));
        for (t, text) in [
            (Tab::Battery, tr().tab_battery),
            (Tab::History, tr().tab_history),
        ] {
            let selected = *tab == t;
            let button = egui::Button::new(RichText::new(text).size(16.0).color(if selected {
                BG
            } else {
                TEXT
            }))
            .min_size(Vec2::new(w, h))
            .fill(if selected { ACCENT } else { PANEL })
            .corner_radius(CornerRadius::same(10));
            if ui.add(button).clicked() {
                *tab = t;
            }
        }
    });
}
