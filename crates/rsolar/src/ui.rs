//! The popup window. It runs as a short-lived child process (`rsolar ui`)
//! started by the tray daemon, so no GPU driver stays resident while hidden.
//! Readings arrive on stdin as lines `R <charge> <lux|->`.

use std::io::BufRead;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, Rounding, Sense, Shape, Stroke, Vec2,
};
use rsolar_core::history::{now_secs, read_samples, Sample};
use rsolar_core::{gauge_position, BatteryStatus, GAUGE_MAX_LUX};

use crate::i18n::tr;
use crate::paths;

const OFFSCREEN: Pos2 = Pos2::new(-10_000.0, -10_000.0);
const WINDOW_SIZE: Vec2 = Vec2::new(320.0, 620.0);
const HISTORY_RELOAD: Duration = Duration::from_secs(30);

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

enum Msg {
    Reading { charge: u8, lux: Option<u16> },
    Eof,
}

struct UiApp {
    rx: Receiver<Msg>,
    charge: Option<u8>,
    lux: Option<u16>,
    samples: Vec<Sample>,
    last_load: Instant,
    tab: Tab,
    positioned: bool,
}

fn parse(line: &str) -> Option<Msg> {
    let mut it = line.split_whitespace();
    (it.next()? == "R").then_some(())?;
    let charge = it.next()?.parse().ok()?;
    let lux = it.next().and_then(|s| s.parse().ok());
    Some(Msg::Reading { charge, lux })
}

fn load_samples() -> Vec<Sample> {
    paths::history_file().map_or_else(Vec::new, |p| {
        read_samples(&p, now_secs().saturating_sub(7 * 24 * 3600))
    })
}

pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RSolar")
            .with_inner_size(WINDOW_SIZE)
            .with_resizable(false)
            .with_maximize_button(false)
            .with_always_on_top()
            .with_taskbar(false)
            // Moved to the screen corner on the first frame, once the monitor size is known.
            .with_position(OFFSCREEN),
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
                samples: load_samples(),
                last_load: Instant::now(),
                tab: Tab::Battery,
                positioned: false,
            }))
        }),
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

impl eframe::App for UiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Reading { charge, lux } => {
                    self.charge = Some(charge);
                    self.lux = lux.or(self.lux);
                }
                // The daemon went away.
                Msg::Eof => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if !self.positioned {
            if let Some(m) = ctx.input(|i| i.viewport().monitor_size) {
                // Bottom-right corner, above the taskbar.
                let pos = Pos2::new(m.x - WINDOW_SIZE.x - 16.0, m.y - WINDOW_SIZE.y - 72.0);
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                self.positioned = true;
            }
        }
        if self.last_load.elapsed() >= HISTORY_RELOAD {
            self.samples = load_samples();
            self.last_load = Instant::now();
        }
        ctx.request_repaint_after(HISTORY_RELOAD);

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(16.0))
            .show(ctx, |ui| {
                gauge(ui, self.lux);
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.tab, Tab::Battery, tr().tab_battery);
                    ui.selectable_value(&mut self.tab, Tab::History, tr().tab_history);
                });
                ui.add_space(8.0);
                match self.tab {
                    Tab::Battery => battery(ui, self.charge),
                    Tab::History => history_chart(ui, &self.samples),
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

fn history_chart(ui: &mut egui::Ui, samples: &[Sample]) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 150.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, Rounding::same(12.0), PANEL);
    let plot = rect.shrink2(Vec2::new(14.0, 18.0));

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
    let now = now_secs();
    let span = (7 * 24 * 3600) as f32;
    let x = |t: u64| plot.right() - plot.width() * (now.saturating_sub(t) as f32 / span).min(1.0);
    let pts = |f: &dyn Fn(&Sample) -> Option<f32>| -> Vec<Pos2> {
        samples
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
        tr().history_legend,
        FontId::proportional(11.0),
        MUTED,
    );
}
