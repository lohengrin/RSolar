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

/// Labelled lux values of the dial. They are spaced evenly around the dial,
/// like on the original Solar App, so low light levels stay readable.
pub const GAUGE_TICKS: [u16; 6] = [0, 25, 50, 100, 250, 500];

/// Map a lux value to a dial position in `0.0..=1.0`: linear between the
/// [`GAUGE_TICKS`], which sit at `i / 5`, saturating at [`GAUGE_MAX_LUX`].
#[must_use]
pub fn gauge_position(lux: u16) -> f32 {
    let lux = f32::from(lux).min(GAUGE_MAX_LUX);
    let segments = (GAUGE_TICKS.len() - 1) as f32;
    for (i, pair) in GAUGE_TICKS.windows(2).enumerate() {
        let (lo, hi) = (f32::from(pair[0]), f32::from(pair[1]));
        if lux <= hi {
            return (i as f32 + (lux - lo) / (hi - lo)) / segments;
        }
    }
    1.0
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
    fn gauge_ticks_are_evenly_spaced() {
        for (i, t) in GAUGE_TICKS.iter().enumerate() {
            let expected = i as f32 / 5.0;
            assert!((gauge_position(*t) - expected).abs() < 1e-6, "tick {t}");
        }
        assert!((gauge_position(75) - 0.5).abs() < 1e-6);
        assert_eq!(gauge_position(5000), 1.0);
    }
}
