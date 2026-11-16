//! Request/response session over an abstract transport.

use std::time::{Duration, Instant};

use thiserror::Error;

use crate::frame::{Frame, FrameError, ReportKind};

/// Byte transport carrying raw HID++ reports (implemented by hidapi, or a mock in tests).
pub trait Transport {
    /// Write one raw report (including report id).
    ///
    /// # Errors
    /// Transport-specific I/O failure.
    fn write(&mut self, data: &[u8]) -> Result<(), Error>;

    /// Read one raw report, waiting at most `timeout`. `Ok(None)` on timeout.
    ///
    /// # Errors
    /// Transport-specific I/O failure.
    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, Error>;
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(String),
    #[error(transparent)]
    Frame(#[from] FrameError),
    #[error("timed out waiting for a response")]
    Timeout,
    #[error("device returned error code {0:#04x}")]
    Device(u8),
    #[error("feature {0:#06x} not supported by device")]
    Unsupported(u16),
}

/// Software id used in our requests (low nibble; must be non-zero to tell
/// responses from notifications).
const SW_ID: u8 = 0x0A;
const ROOT_FEATURE: u8 = 0x00;
const DEFAULT_TIMEOUT: Duration = Duration::from_millis(1500);

/// A request/response session. Notifications seen while waiting for a
/// response are kept in [`Session::pending`].
pub struct Session<T: Transport> {
    transport: T,
    timeout: Duration,
    pub pending: Vec<Frame>,
}

impl<T: Transport> Session<T> {
    pub const fn new(transport: T) -> Self {
        Self {
            transport,
            timeout: DEFAULT_TIMEOUT,
            pending: Vec::new(),
        }
    }

    /// Change how long [`Session::request`] waits for a response.
    pub const fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }

    /// Send a request and wait for the matching response.
    ///
    /// # Errors
    /// Timeout, device error, or transport failure.
    pub fn request(
        &mut self,
        device_index: u8,
        feature_index: u8,
        function: u8,
        params: &[u8],
    ) -> Result<Frame, Error> {
        let req = Frame {
            kind: ReportKind::Long,
            device_index,
            feature_index,
            function,
            sw_id: SW_ID,
            params: params.to_vec(),
        };
        self.transport.write(&req.encode()?)?;

        let deadline = Instant::now() + self.timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Error::Timeout);
            }
            let Some(raw) = self.transport.read(left)? else {
                continue;
            };
            let Ok(f) = Frame::parse(&raw) else { continue };
            if f.device_index != device_index {
                self.pending.push(f);
                continue;
            }
            // HID++ 1.0 error (0x8F) or HID++ 2.0 error (0xFF).
            if matches!(f.feature_index, 0x8F | 0xFF) {
                let code = if f.feature_index == 0x8F {
                    f.params.get(1)
                } else {
                    f.params.get(2)
                };
                return Err(Error::Device(code.copied().unwrap_or(0)));
            }
            if f.feature_index == feature_index && f.function == function && f.sw_id == SW_ID {
                return Ok(f);
            }
            self.pending.push(f);
        }
    }

    /// Returns true if a HID++ 2.0 device answers at `device_index`.
    pub fn ping(&mut self, device_index: u8) -> bool {
        self.request(device_index, ROOT_FEATURE, 1, &[0, 0, SW_ID])
            .is_ok()
    }

    /// Resolve the runtime index of `feature_id` on a device (IRoot.GetFeature).
    ///
    /// # Errors
    /// [`Error::Unsupported`] when the device lacks the feature.
    pub fn feature_index(&mut self, device_index: u8, feature_id: u16) -> Result<u8, Error> {
        let r = self.request(device_index, ROOT_FEATURE, 0, &feature_id.to_be_bytes())?;
        match r.params.first() {
            Some(&idx) if idx != 0 => Ok(idx),
            _ => Err(Error::Unsupported(feature_id)),
        }
    }

    /// Read the next raw frame (notification), waiting at most `timeout`.
    ///
    /// # Errors
    /// Transport failure.
    pub fn next_frame(&mut self, timeout: Duration) -> Result<Option<Frame>, Error> {
        if !self.pending.is_empty() {
            return Ok(Some(self.pending.remove(0)));
        }
        Ok(self
            .transport
            .read(timeout)?
            .and_then(|raw| Frame::parse(&raw).ok()))
    }

    /// Mutable access to the underlying transport.
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    struct Mock {
        replies: VecDeque<Vec<u8>>,
    }
    impl Transport for Mock {
        fn write(&mut self, _: &[u8]) -> Result<(), Error> {
            Ok(())
        }
        fn read(&mut self, _: Duration) -> Result<Option<Vec<u8>>, Error> {
            Ok(self.replies.pop_front())
        }
    }

    fn long(dev: u8, feat: u8, func_sw: u8, params: &[u8]) -> Vec<u8> {
        let mut v = vec![0u8; 20];
        v[0] = 0x11;
        v[1] = dev;
        v[2] = feat;
        v[3] = func_sw;
        v[4..4 + params.len()].copy_from_slice(params);
        v
    }

    #[test]
    fn resolves_feature_index_and_keeps_notifications() {
        let mut s = Session::new(Mock {
            replies: VecDeque::from([
                long(1, 0x09, 0x20, &[]),        // notification for dev 1
                long(1, 0x00, 0x0A, &[0x09, 0]), // GetFeature response
            ]),
        });
        assert_eq!(s.feature_index(1, 0x4301).unwrap(), 9);
        assert_eq!(s.pending.len(), 1);
    }

    #[test]
    fn zero_index_means_unsupported() {
        let mut s = Session::new(Mock {
            replies: VecDeque::from([long(2, 0x00, 0x0A, &[0, 0])]),
        });
        assert!(matches!(
            s.feature_index(2, 0x4301),
            Err(Error::Unsupported(0x4301))
        ));
    }

    #[test]
    fn hidpp1_error_is_reported() {
        let mut s = Session::new(Mock {
            replies: VecDeque::from([vec![0x10, 3, 0x8F, 0x00, 0x00, 0x09, 0x00]]),
        });
        assert!(!s.ping(3));
    }
}
