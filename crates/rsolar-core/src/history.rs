//! Append-only CSV history (`unix_secs,charge,lux`) with time-based retention.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

/// One recorded sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    pub unix_secs: u64,
    pub charge: u8,
    pub lux: Option<u16>,
}

impl Sample {
    fn to_line(self) -> String {
        match self.lux {
            Some(l) => format!("{},{},{l}\n", self.unix_secs, self.charge),
            None => format!("{},{},\n", self.unix_secs, self.charge),
        }
    }

    fn from_line(line: &str) -> Option<Self> {
        let mut it = line.trim().split(',');
        let unix_secs = it.next()?.parse().ok()?;
        let charge = it.next()?.parse().ok()?;
        let lux = it
            .next()
            .filter(|s| !s.is_empty())
            .and_then(|s| s.parse().ok());
        Some(Self {
            unix_secs,
            charge,
            lux,
        })
    }
}

/// Current time as Unix seconds.
#[must_use]
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Read samples at or after `cutoff` without touching the file (safe to use
/// from a process that does not own the history). Malformed lines are ignored.
#[must_use]
pub fn read_samples(path: &Path, cutoff: u64) -> Vec<Sample> {
    File::open(path).map_or_else(
        |_| Vec::new(),
        |f| {
            BufReader::new(f)
                .lines()
                .map_while(Result::ok)
                .filter_map(|l| Sample::from_line(&l))
                .filter(|s| s.unix_secs >= cutoff)
                .collect()
        },
    )
}

/// History file handle. Samples are kept in memory (a month at 5-minute
/// resolution is under 9 000 entries) and appended to disk.
pub struct History {
    path: PathBuf,
    retention_secs: u64,
    min_interval_secs: u64,
    samples: Vec<Sample>,
}

impl History {
    /// Open (or create) the history at `path`, dropping samples older than
    /// `retention_secs` before `now`. Malformed lines are ignored.
    ///
    /// # Errors
    /// I/O failures other than "file not found".
    pub fn open(
        path: impl Into<PathBuf>,
        retention_secs: u64,
        min_interval_secs: u64,
        now: u64,
    ) -> io::Result<Self> {
        let path = path.into();
        let cutoff = now.saturating_sub(retention_secs);
        let samples = read_samples(&path, cutoff);
        let mut h = Self {
            path,
            retention_secs,
            min_interval_secs,
            samples,
        };
        h.rewrite()?; // compaction: drops expired / malformed lines
        Ok(h)
    }

    /// Record a sample unless one was stored less than `min_interval_secs`
    /// ago and the charge is unchanged. A sample with a light level is also
    /// stored if none was saved during that interval: charge-only reports
    /// must not crowd out the less frequent light measurements. Returns
    /// whether it was stored.
    ///
    /// # Errors
    /// I/O failure while appending.
    pub fn record(&mut self, s: Sample) -> io::Result<bool> {
        if let Some(last) = self.samples.last() {
            let too_soon = s.unix_secs < last.unix_secs + self.min_interval_secs;
            if too_soon && last.charge == s.charge && !self.adds_light(s) {
                return Ok(false);
            }
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        f.write_all(s.to_line().as_bytes())?;
        self.samples.push(s);
        Ok(true)
    }

    /// Whether `s` has a light level and no recent sample does.
    fn adds_light(&self, s: Sample) -> bool {
        s.lux.is_some()
            && !self
                .samples
                .iter()
                .rev()
                .take_while(|p| s.unix_secs < p.unix_secs + self.min_interval_secs)
                .any(|p| p.lux.is_some())
    }

    #[must_use]
    pub fn samples(&self) -> &[Sample] {
        &self.samples
    }

    #[must_use]
    pub const fn retention_secs(&self) -> u64 {
        self.retention_secs
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn rewrite(&mut self) -> io::Result<()> {
        if self.samples.is_empty() && !self.path.exists() {
            return Ok(());
        }
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = self.path.with_extension("tmp");
        let mut f = File::create(&tmp)?;
        for s in &self.samples {
            f.write_all(s.to_line().as_bytes())?;
        }
        drop(f);
        fs::rename(tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("rsolar-test-{}-{name}.csv", std::process::id()));
        let _ = fs::remove_file(&p);
        p
    }

    #[test]
    fn persists_and_throttles() {
        let p = tmp("throttle");
        let mut h = History::open(&p, 1000, 60, 100).unwrap();
        assert!(h
            .record(Sample {
                unix_secs: 100,
                charge: 90,
                lux: Some(40)
            })
            .unwrap());
        assert!(!h
            .record(Sample {
                unix_secs: 120,
                charge: 90,
                lux: Some(41)
            })
            .unwrap());
        assert!(h
            .record(Sample {
                unix_secs: 125,
                charge: 89,
                lux: None
            })
            .unwrap());
        assert!(h
            .record(Sample {
                unix_secs: 200,
                charge: 89,
                lux: Some(5)
            })
            .unwrap());

        let h2 = History::open(&p, 1000, 60, 200).unwrap();
        assert_eq!(h2.samples().len(), 3);
        assert_eq!(h2.samples()[1].lux, None);
        let _ = fs::remove_file(p);
    }

    #[test]
    fn light_is_not_crowded_out_by_charge_only_samples() {
        let p = tmp("light");
        let mut h = History::open(&p, 1000, 60, 100).unwrap();
        let mut record = |unix_secs, lux| {
            h.record(Sample {
                unix_secs,
                charge: 90,
                lux,
            })
            .unwrap()
        };
        assert!(record(100, None));
        assert!(record(110, Some(40)));
        assert!(!record(120, Some(41)));
        assert!(!record(130, None));
        // The charge-only interval restarts; light is still limited to one
        // sample per interval.
        assert!(record(170, None));
        assert!(record(171, Some(42)));
        assert!(!record(200, Some(43)));
        let _ = fs::remove_file(p);
    }

    #[test]
    fn drops_expired_and_malformed() {
        let p = tmp("expire");
        fs::write(&p, "10,50,1\nbad line\n900,60,2\n").unwrap();
        let h = History::open(&p, 500, 0, 1000).unwrap();
        assert_eq!(h.samples().len(), 1);
        assert_eq!(h.samples()[0].unix_secs, 900);
        assert_eq!(fs::read_to_string(&p).unwrap(), "900,60,2\n");
        let _ = fs::remove_file(p);
    }
}
