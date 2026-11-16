//! Embedded application icon (a keyboard key with a sun).

use eframe::egui::IconData;

const PNG_256: &[u8] = include_bytes!("../assets/icon-256.png");
const PNG_64: &[u8] = include_bytes!("../assets/icon-64.png");

fn decode(png: &[u8]) -> IconData {
    eframe::icon_data::from_png_bytes(png).expect("embedded icon is a valid PNG")
}

/// Icon for the popup window.
pub fn window_icon() -> IconData {
    decode(PNG_256)
}

/// Icon for the tray, as `(rgba, width, height)`.
pub fn tray_rgba() -> (Vec<u8>, u32, u32) {
    let d = decode(PNG_64);
    (d.rgba, d.width, d.height)
}
