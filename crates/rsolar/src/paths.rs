//! Per-user data locations.

use std::path::PathBuf;

#[must_use]
pub fn data_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("rsolar"))
}

#[must_use]
pub fn history_file() -> Option<PathBuf> {
    data_dir().map(|d| d.join("history.csv"))
}
