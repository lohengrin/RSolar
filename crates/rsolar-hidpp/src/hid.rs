//! hidapi-backed transport.

use std::time::Duration;

use hidapi::{HidApi, HidDevice};

use crate::device::{Error, Transport};

pub const LOGITECH_VID: u16 = 0x046D;
/// Vendor-defined usage page used by HID++ collections.
pub const HIDPP_USAGE_PAGE: u16 = 0xFF00;
/// Usage of the long-report (20 byte) HID++ collection.
pub const LONG_USAGE: u16 = 0x0002;

/// A Logitech HID interface as seen by the OS.
#[derive(Debug, Clone)]
pub struct HidInfo {
    pub product_id: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub product: String,
    pub path: String,
}

/// List all Logitech HID interfaces (for diagnostics).
///
/// # Errors
/// hidapi initialisation failure.
pub fn list_logitech() -> Result<Vec<HidInfo>, Error> {
    let api = HidApi::new().map_err(|e| Error::Io(e.to_string()))?;
    Ok(api
        .device_list()
        .filter(|d| d.vendor_id() == LOGITECH_VID)
        .map(|d| HidInfo {
            product_id: d.product_id(),
            usage_page: d.usage_page(),
            usage: d.usage(),
            product: d.product_string().unwrap_or_default().to_owned(),
            path: d.path().to_string_lossy().into_owned(),
        })
        .collect())
}

pub struct HidTransport {
    dev: HidDevice,
}

impl HidTransport {
    /// Open every Logitech long-report HID++ collection (one per receiver),
    /// returning `(product_id, transport)` pairs. Interfaces that fail to
    /// open are skipped.
    ///
    /// # Errors
    /// hidapi initialisation failure.
    pub fn open_all_long() -> Result<Vec<(u16, Self)>, Error> {
        let api = HidApi::new().map_err(|e| Error::Io(e.to_string()))?;
        Ok(api
            .device_list()
            .filter(|d| {
                d.vendor_id() == LOGITECH_VID
                    && d.usage_page() == HIDPP_USAGE_PAGE
                    && d.usage() == LONG_USAGE
            })
            .filter_map(|d| {
                Some((
                    d.product_id(),
                    Self {
                        dev: d.open_device(&api).ok()?,
                    },
                ))
            })
            .collect())
    }
}

impl Transport for HidTransport {
    fn write(&mut self, data: &[u8]) -> Result<(), Error> {
        self.dev
            .write(data)
            .map(|_| ())
            .map_err(|e| Error::Io(e.to_string()))
    }

    fn read(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>, Error> {
        let mut buf = [0u8; 64];
        let ms = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
        match self.dev.read_timeout(&mut buf, ms) {
            Ok(0) => Ok(None),
            Ok(n) => Ok(Some(buf[..n].to_vec())),
            Err(e) => Err(Error::Io(e.to_string())),
        }
    }
}
