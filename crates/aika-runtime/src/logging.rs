//! Minimal structured logger: level filtering, optional file sink and an
//! in-memory ring buffer used by the developer console and IPC snapshots.

use std::collections::VecDeque;
use std::fs::File;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    pub fn parse(text: &str) -> Level {
        match text.to_ascii_lowercase().as_str() {
            "debug" | "trace" => Level::Debug,
            "warn" | "warning" => Level::Warn,
            "error" => Level::Error,
            _ => Level::Info,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    /// Milliseconds since the Unix epoch, for IPC correlation.
    pub timestamp_ms: u128,
    pub level: Level,
    pub target: String,
    pub message: String,
}

impl LogEntry {
    pub fn format_line(&self) -> String {
        let time = format_clock(self.timestamp_ms);
        format!(
            "[{time}] {:<5} {}: {}",
            self.level.as_str(),
            self.target,
            self.message
        )
    }
}

fn format_clock(timestamp_ms: u128) -> String {
    let total_secs = (timestamp_ms / 1000) as u64;
    let millis = timestamp_ms % 1000;
    let secs_of_day = total_secs % 86_400;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        secs_of_day / 3600,
        (secs_of_day / 60) % 60,
        secs_of_day % 60,
        millis
    )
}

fn now_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[derive(Debug)]
struct LoggerInner {
    min_level: Level,
    file: Mutex<Option<File>>,
    ring: Mutex<VecDeque<LogEntry>>,
    ring_capacity: usize,
}

/// Cheap cloneable logger handle shared across subsystems.
#[derive(Debug, Clone)]
pub struct Logger {
    inner: Arc<LoggerInner>,
}

impl Logger {
    pub fn new(min_level: Level, ring_capacity: usize) -> Self {
        Self {
            inner: Arc::new(LoggerInner {
                min_level,
                file: Mutex::new(None),
                ring: Mutex::new(VecDeque::with_capacity(ring_capacity.min(4096))),
                ring_capacity: ring_capacity.max(1),
            }),
        }
    }

    /// Attach (or replace) the file sink. Errors are intentionally ignored by
    /// callers: logging must never take the runtime down.
    pub fn attach_file(&self, file: File) {
        *self.inner.file.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
    }

    pub fn min_level(&self) -> Level {
        self.inner.min_level
    }

    pub fn enabled(&self, level: Level) -> bool {
        level >= self.inner.min_level
    }

    pub fn log(&self, level: Level, target: &str, message: impl AsRef<str>) {
        if !self.enabled(level) {
            return;
        }
        let entry = LogEntry {
            timestamp_ms: now_ms(),
            level,
            target: target.to_string(),
            message: message.as_ref().to_string(),
        };
        let line = entry.format_line();
        if let Some(file) = self
            .inner
            .file
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            let _ = writeln!(file, "{line}");
            let _ = file.flush();
        }
        let mut ring = self.inner.ring.lock().unwrap_or_else(|e| e.into_inner());
        if ring.len() >= self.inner.ring_capacity {
            ring.pop_front();
        }
        ring.push_back(entry);
    }

    pub fn debug(&self, target: &str, message: impl AsRef<str>) {
        self.log(Level::Debug, target, message);
    }

    pub fn info(&self, target: &str, message: impl AsRef<str>) {
        self.log(Level::Info, target, message);
    }

    pub fn warn(&self, target: &str, message: impl AsRef<str>) {
        self.log(Level::Warn, target, message);
    }

    pub fn error(&self, target: &str, message: impl AsRef<str>) {
        self.log(Level::Error, target, message);
    }

    /// Last `n` entries, oldest first.
    pub fn recent(&self, n: usize) -> Vec<LogEntry> {
        let ring = self.inner.ring.lock().unwrap_or_else(|e| e.into_inner());
        let skip = ring.len().saturating_sub(n);
        ring.iter().skip(skip).cloned().collect()
    }
}

impl Default for Logger {
    fn default() -> Self {
        Self::new(Level::Info, 2048)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_by_level() {
        let logger = Logger::new(Level::Warn, 16);
        logger.info("t", "hidden");
        logger.warn("t", "shown");
        let entries = logger.recent(10);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].message, "shown");
    }

    #[test]
    fn ring_buffer_is_bounded() {
        let logger = Logger::new(Level::Debug, 3);
        for i in 0..10 {
            logger.debug("t", format!("entry {i}"));
        }
        let entries = logger.recent(100);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[2].message, "entry 9");
    }

    #[test]
    fn formats_entry_line() {
        let entry = LogEntry {
            timestamp_ms: 86_400_000 + 3_723_456,
            level: Level::Error,
            target: "lua".into(),
            message: "boom".into(),
        };
        let line = entry.format_line();
        assert!(line.contains("ERROR"));
        assert!(line.contains("lua: boom"));
    }
}
