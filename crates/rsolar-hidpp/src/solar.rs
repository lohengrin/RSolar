//! Solar Dashboard feature (HID++ 2.0 feature id 0x4301).

use crate::frame::Frame;

/// HID++ 2.0 feature id of the Solar Dashboard.
pub const SOLAR_DASHBOARD: u16 = 0x4301;

const MARKER: &[u8; 4] = b"GOOD";

/// A battery/light sample reported by the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SolarReading {
    /// Battery charge in percent.
    pub charge: u8,
    /// Light level in lux; `None` when the report carries only the charge.
    pub lux: Option<u16>,
    /// Raw ADC value (unused for now, kept for diagnostics).
    pub adc: u16,
}

/// Events emitted by the Solar Dashboard feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolarEvent {
    /// Periodic or requested measurement.
    Reading(SolarReading),
    /// The dedicated Solar key was pressed.
    KeyPressed,
}

/// Decode a notification frame for the Solar Dashboard feature.
///
/// The caller must have already matched `frame.feature_index` to the index
/// resolved for [`SOLAR_DASHBOARD`]. Returns `None` for unknown or invalid data.
#[must_use]
pub fn decode_notification(frame: &Frame) -> Option<SolarEvent> {
    match frame.function {
        0x0 | 0x1 => {
            let p = &frame.params;
            if p.len() < 9 || &p[5..9] != MARKER {
                return None;
            }
            let charge = p[0];
            let lux = u16::from_be_bytes([p[1], p[2]]);
            let adc = u16::from_be_bytes([p[3], p[4]]);
            Some(SolarEvent::Reading(SolarReading {
                charge,
                // Function 0 (address 0x00) carries the charge only.
                lux: (frame.function == 0x1).then_some(lux),
                adc,
            }))
        }
        0x2 => Some(SolarEvent::KeyPressed),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::ReportKind;

    fn frame(function: u8, params: Vec<u8>) -> Frame {
        Frame {
            kind: ReportKind::Long,
            device_index: 1,
            feature_index: 9,
            function,
            sw_id: 0,
            params,
        }
    }

    #[test]
    fn decodes_charge_and_lux() {
        let f = frame(1, vec![87, 0x00, 0x24, 0x01, 0x02, b'G', b'O', b'O', b'D']);
        assert_eq!(
            decode_notification(&f),
            Some(SolarEvent::Reading(SolarReading {
                charge: 87,
                lux: Some(36),
                adc: 0x0102
            }))
        );
    }

    #[test]
    fn charge_only_has_no_lux() {
        let f = frame(0, vec![100, 0, 5, 0, 0, b'G', b'O', b'O', b'D']);
        let Some(SolarEvent::Reading(r)) = decode_notification(&f) else {
            panic!()
        };
        assert_eq!((r.charge, r.lux), (100, None));
    }

    #[test]
    fn rejects_missing_marker() {
        assert_eq!(decode_notification(&frame(1, vec![0; 9])), None);
    }

    #[test]
    fn key_press() {
        assert_eq!(
            decode_notification(&frame(2, vec![])),
            Some(SolarEvent::KeyPressed)
        );
    }
}
