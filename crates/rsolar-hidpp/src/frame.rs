//! HID++ report framing.
//!
//! Layout: `[report_id, device_index, feature_index, (function << 4 | sw_id), params...]`.

use thiserror::Error;

/// Report kinds used by HID++ (report ID byte).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportKind {
    Short,
    Long,
}

impl ReportKind {
    #[must_use]
    pub const fn id(self) -> u8 {
        match self {
            Self::Short => 0x10,
            Self::Long => 0x11,
        }
    }

    #[must_use]
    pub const fn len(self) -> usize {
        match self {
            Self::Short => 7,
            Self::Long => 20,
        }
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        false
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum FrameError {
    #[error("unsupported report id {0:#04x}")]
    UnknownReport(u8),
    #[error("report too short: expected {expected} bytes, got {got}")]
    TooShort { expected: usize, got: usize },
    #[error("too many parameters ({0}) for a long report")]
    TooManyParams(usize),
}

/// A decoded HID++ 2.0 frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    pub kind: ReportKind,
    pub device_index: u8,
    pub feature_index: u8,
    /// Function (high nibble) or notification address nibble.
    pub function: u8,
    /// Software id (low nibble); 0 for notifications.
    pub sw_id: u8,
    pub params: Vec<u8>,
}

impl Frame {
    /// Parse a raw report as read from the HID device.
    ///
    /// # Errors
    /// Fails on unknown report ids or truncated buffers.
    pub fn parse(buf: &[u8]) -> Result<Self, FrameError> {
        let id = *buf.first().ok_or(FrameError::TooShort {
            expected: 1,
            got: 0,
        })?;
        let kind = match id {
            0x10 => ReportKind::Short,
            0x11 => ReportKind::Long,
            other => return Err(FrameError::UnknownReport(other)),
        };
        if buf.len() < kind.len() {
            return Err(FrameError::TooShort {
                expected: kind.len(),
                got: buf.len(),
            });
        }
        Ok(Self {
            kind,
            device_index: buf[1],
            feature_index: buf[2],
            function: buf[3] >> 4,
            sw_id: buf[3] & 0x0F,
            params: buf[4..kind.len()].to_vec(),
        })
    }

    /// Serialize into a long report (always 20 bytes, zero padded).
    ///
    /// # Errors
    /// Fails if `params` does not fit in a long report.
    pub fn encode(&self) -> Result<Vec<u8>, FrameError> {
        let len = ReportKind::Long.len();
        if self.params.len() > len - 4 {
            return Err(FrameError::TooManyParams(self.params.len()));
        }
        let mut out = vec![0u8; len];
        out[0] = ReportKind::Long.id();
        out[1] = self.device_index;
        out[2] = self.feature_index;
        out[3] = (self.function << 4) | (self.sw_id & 0x0F);
        out[4..4 + self.params.len()].copy_from_slice(&self.params);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let f = Frame {
            kind: ReportKind::Long,
            device_index: 2,
            feature_index: 0x09,
            function: 0,
            sw_id: 1,
            params: vec![15, 2],
        };
        let bytes = f.encode().unwrap();
        assert_eq!(bytes.len(), 20);
        let back = Frame::parse(&bytes).unwrap();
        assert_eq!(back.device_index, 2);
        assert_eq!(back.feature_index, 9);
        assert_eq!(back.sw_id, 1);
        assert_eq!(&back.params[..2], &[15, 2]);
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(
            Frame::parse(&[0x20, 0, 0, 0]),
            Err(FrameError::UnknownReport(0x20))
        );
        assert!(matches!(
            Frame::parse(&[0x11, 0, 0]),
            Err(FrameError::TooShort { .. })
        ));
        assert!(Frame::parse(&[]).is_err());
    }
}
