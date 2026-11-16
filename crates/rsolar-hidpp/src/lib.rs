//! Minimal HID++ framing and Solar Dashboard (feature 0x4301) decoding.
//!
//! Protocol details are derived from the Solaar project (GPL-2.0-or-later).

pub mod frame;
pub mod solar;

pub use frame::{Frame, FrameError, ReportKind};
pub use solar::{SolarEvent, SolarReading, SOLAR_DASHBOARD};
