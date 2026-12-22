//! Diagnostics log: in-memory ring of the last 200 timestamped lines
//! plus an append-only file mirror (the feedback port, AGENTS.md
//! §Log / §Tests): an external reader (owner or agent) can tail the
//! file to analyze how the running program behaved.
//!
//! Destination is chosen once from `SIMPLECHESS_LOG`:
//! - unset: `<data-dir>/logs/simplechess-YYYY-MM-DD.log` (off in tests)
//! - `off`: ring only, nothing written
//! - `stderr`: ring + stderr
//! - any other value: that file path (append)
//!
//! Timestamps are UTC `HH:mm:ss` from the system clock (no time crate).

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_LINES: usize = 200;

#[allow(dead_code)] // LogsDir is constructed only in non-test builds
enum Dest {
    Off,
    Stderr,
    Custom(PathBuf),
    LogsDir(PathBuf),
}

fn dest() -> &'static Dest {
    static DEST: OnceLock<Dest> = OnceLock::new();
    DEST.get_or_init(|| match std::env::var("SIMPLECHESS_LOG") {
        Ok(v) if v == "off" => Dest::Off,
        Ok(v) if v == "stderr" => Dest::Stderr,
        Ok(path) => Dest::Custom(PathBuf::from(path)),
        Err(_) => {
            #[cfg(test)]
            {
                Dest::Off
            }
            #[cfg(not(test))]
            {
                match crate::settings::Settings::data_dir() {
                    Some(mut dir) => {
                        dir.push("logs");
                        Dest::LogsDir(dir)
                    }
                    None => Dest::Off,
                }
            }
        }
    })
}

fn ring() -> &'static Mutex<VecDeque<String>> {
    static RING: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
    RING.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_hms() -> String {
    let secs = epoch_secs() % 86_400;
    format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
}

/// Days-from-civil algorithm (Howard Hinnant): days since 1970-01-01
/// → (year, month, day), all UTC.
fn civil_from_days(z_in: i64) -> (i64, u32, u32) {
    let z = z_in + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// `YYYY-MM-DD-HHMMSS` (UTC) — suggested saved-game file names.
pub fn now_stamp() -> String {
    format!("{}-{}", today_utc(), now_hms().replace(':', ""))
}

/// `YYYY-MM-DD HH:mm:ss` (UTC) for a Unix timestamp (file listings).
pub fn format_timestamp(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let (y, m, d) = civil_from_days(days);
    let s = secs % 86_400;
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        s / 3600,
        (s % 3600) / 60,
        s % 60
    )
}

fn today_utc() -> String {
    let days = (epoch_secs() / 86_400) as i64;
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

pub fn add(msg: &str) {
    let line = format!("{}  {msg}", now_hms());
    if let Ok(mut guard) = ring().lock() {
        guard.push_back(line.clone());
        while guard.len() > MAX_LINES {
            guard.pop_front();
        }
    }
    match dest() {
        Dest::Off => {}
        Dest::Stderr => eprintln!("{line}"),
        Dest::Custom(path) => write_log_line(path, None, &line),
        Dest::LogsDir(dir) => {
            let path = dir.join(format!("simplechess-{}.log", today_utc()));
            write_log_line(&path, Some(dir), &line);
        }
    }
}

static LOG_FILE: Mutex<Option<(String, std::fs::File)>> = Mutex::new(None);

fn open_log_file(path: &Path) -> Option<std::fs::File> {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .ok()
}

/// Delete daily logs older than 30 days (default log dir only).
fn prune_old_logs(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("simplechess-") || !name.ends_with(".log") {
            continue;
        }
        let stale = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .map_or(false, |age| age > std::time::Duration::from_secs(30 * 86_400));
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Append one line to the cached log file handle, reopening when the
/// target path changes (daily rollover in the default log dir).
fn write_log_line(path: &Path, prune_dir: Option<&Path>, line: &str) {
    let key = path.display().to_string();
    let mut guard = LOG_FILE.lock().unwrap_or_else(|e| e.into_inner());
    let reopen = match &*guard {
        None => true,
        Some((existing, _)) => *existing != key,
    };
    if reopen {
        if let Some(dir) = prune_dir {
            prune_old_logs(dir);
        }
        *guard = open_log_file(path).map(|f| (key, f));
    }
    if let Some((_, f)) = guard.as_mut() {
        let _ = writeln!(f, "{line}");
    }
}

pub fn lines() -> Vec<String> {
    ring()
        .lock()
        .map(|g| g.iter().cloned().collect())
        .unwrap_or_default()
}

/// Where the file mirror goes (for `--diag`/docs), if anywhere.
pub fn file_path() -> Option<String> {
    match dest() {
        Dest::Custom(p) => Some(p.display().to_string()),
        Dest::LogsDir(d) => Some(
            d.join(format!("simplechess-{}.log", today_utc()))
                .display()
                .to_string(),
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ring_caps_at_200() {
        for i in 0..250 {
            super::add(&format!("line {i}"));
        }
        let lines = super::lines();
        assert_eq!(lines.len(), 200);
        assert!(lines.last().unwrap().contains("line 249"));
    }

    #[test]
    fn civil_date_known_values() {
        assert_eq!(super::civil_from_days(0), (1970, 1, 1));
        // 2026-12-11 is 20798 days after 1970-01-01.
        assert_eq!(super::civil_from_days(20_798), (2026, 12, 11));
    }
}
