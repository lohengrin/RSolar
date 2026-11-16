//! Device state model and display helpers (gauge mapping, battery status).

pub mod history;

/// Upper bound of the lux gauge, as on the original Solar App dial.
pub const GAUGE_MAX_LUX: f32 = 500.0;

/// Human-readable battery state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryStatus {
    Critical,
    Low,
    Good,
    Excellent,
}

impl BatteryStatus {
    #[must_use]
    pub const fn from_charge(percent: u8) -> Self {
        match percent {
            0..=9 => Self::Critical,
            10..=29 => Self::Low,
            30..=69 => Self::Good,
            _ => Self::Excellent,
        }
    }
}

/// Map a lux value to a gauge position in `0.0..=1.0` (square-root scale so
/// low light levels remain readable, saturating at [`GAUGE_MAX_LUX`]).
#[must_use]
pub fn gauge_position(lux: u16) -> f32 {
    (f32::from(lux) / GAUGE_MAX_LUX).clamp(0.0, 1.0).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_buckets() {
        assert_eq!(BatteryStatus::from_charge(5), BatteryStatus::Critical);
        assert_eq!(BatteryStatus::from_charge(100), BatteryStatus::Excellent);
    }

    #[test]
    fn gauge_bounds() {
        assert_eq!(gauge_position(0), 0.0);
        assert_eq!(gauge_position(5000), 1.0);
        assert!(gauge_position(125) > 0.49 && gauge_position(125) < 0.51);
    }
}
