//! Session recorder: incremental JSONL capture of runtime activity.
//!
//! One recorder per process. It subscribes a Rust observer (owner
//! `session-recorder`) to every registered event and appends each one to
//! `<dir>/<base>.jsonl`, rotating at [`MAX_FILE_BYTES`] into
//! `<base>.part-<n>.jsonl`. Lines are `{"type": "session_start" | "event" |
//! "metrics" | "session_continue" | "session_stop", ...}` so a truncated file
//! (process kill) stays recoverable: the export keeps complete lines and skips
//! the trailing partial record.
//!
//! No credentials or tokens are recorded: events carry only what the runtime
//! instrumentation publishes (message ids, opcodes, lengths, host/path).

use crate::error::{ErrorKind, ScriptError};
use crate::event::Event;
use crate::ipc::event_to_json;
use crate::observer::{CallbackKind, CallbackResult, Subscriber};
use serde_json::{json, Value};
use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Rotation threshold per file.
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
const OWNER: &str = "session-recorder";

struct Inner {
    dir: PathBuf,
    base: String,
    part: u32,
    written: u64,
    writer: BufWriter<File>,
    path: PathBuf,
    events: u64,
    started_unix_ms: u64,
    bus: Arc<crate::event::EventBus>,
}

static STATE: Mutex<Option<Inner>> = Mutex::new(None);

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn part_path(dir: &Path, base: &str, part: u32) -> PathBuf {
    if part == 0 {
        dir.join(format!("{base}.jsonl"))
    } else {
        dir.join(format!("{base}.part-{part}.jsonl"))
    }
}

fn open_part(dir: &Path, base: &str, part: u32) -> Result<(BufWriter<File>, PathBuf), ScriptError> {
    let path = part_path(dir, base, part);
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| {
            ScriptError::new(
                ErrorKind::Io,
                format!("cannot open {}: {e}", path.display()),
            )
        })?;
    Ok((BufWriter::new(file), path))
}

fn write_line(writer: &mut BufWriter<File>, value: &Value) -> Result<u64, std::io::Error> {
    let line = serde_json::to_vec(value).unwrap_or_default();
    writer.write_all(&line)?;
    writer.write_all(b"\n")?;
    Ok(line.len() as u64 + 1)
}

/// Summary of a finished session.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SessionSummary {
    pub path: String,
    pub parts: u32,
    pub events: u64,
    pub bytes: u64,
    pub started_unix_ms: u64,
    pub stopped_unix_ms: u64,
}

fn record_callback(event: &mut Event) -> CallbackResult {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(inner) = guard.as_mut() else {
        return CallbackResult::Continue;
    };
    let line = json!({
        "type": "event",
        "id": event.id.as_str(),
        "seq": event.seq,
        "ts_ms": event.timestamp_ms,
        "source": match event.source {
            crate::event::ThreadSource::Main => "main".to_string(),
            crate::event::ThreadSource::Worker(id) => format!("worker:{id}"),
            crate::event::ThreadSource::Ipc => "ipc".to_string(),
        },
        "payload": event_to_json(event).get("payload").cloned().unwrap_or(Value::Null),
    });
    if let Ok(size) = write_line(&mut inner.writer, &line) {
        inner.written += size;
        inner.events += 1;
    }
    if inner.events % 500 == 0 {
        let metrics = inner.bus.metrics();
        let line = json!({
            "type": "metrics",
            "ts_ms": unix_ms(),
            "published": metrics.published,
            "dispatched": metrics.dispatched,
            "callbacks": metrics.callbacks,
            "backpressure": metrics.backpressure,
            "reliable_dropped": metrics.reliable.dropped,
            "lossy_dropped": metrics.lossy.dropped,
        });
        if let Ok(size) = write_line(&mut inner.writer, &line) {
            inner.written += size;
        }
    }
    if inner.written >= MAX_FILE_BYTES {
        inner.part += 1;
        let part = inner.part;
        if let Ok((writer, path)) = open_part(&inner.dir, &inner.base, part) {
            let _ = inner.writer.flush();
            inner.writer = writer;
            inner.path = path;
            inner.written = 0;
            let header = json!({"type": "session_continue", "part": part, "ts_ms": unix_ms()});
            if let Ok(size) = write_line(&mut inner.writer, &header) {
                inner.written += size;
            }
        }
    }
    CallbackResult::Continue
}

/// Start recording every bus event into `dir`.
pub fn start(
    bus: Arc<crate::event::EventBus>,
    dir: &Path,
    modules: Vec<String>,
) -> Result<Value, ScriptError> {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_some() {
        return Err(ScriptError::new(
            ErrorKind::Internal,
            "a session is already being recorded",
        ));
    }
    std::fs::create_dir_all(dir).map_err(|e| {
        ScriptError::new(
            ErrorKind::Io,
            format!("cannot create {}: {e}", dir.display()),
        )
    })?;
    let started = unix_ms();
    let base = format!("session-{}-{started}", std::process::id());
    let (mut writer, path) = open_part(dir, &base, 0)?;
    let header = json!({
        "type": "session_start",
        "pid": std::process::id(),
        "ts_ms": started,
        "runtime_version": crate::VERSION,
        "api_version": format!("{}.{}", crate::API_VERSION_MAJOR, crate::API_VERSION_MINOR),
        "modules": modules,
    });
    let written = write_line(&mut writer, &header).unwrap_or(0);
    writer
        .flush()
        .map_err(|e| ScriptError::new(ErrorKind::Io, e.to_string()))?;
    *guard = Some(Inner {
        dir: dir.to_path_buf(),
        base: base.clone(),
        part: 0,
        written,
        writer,
        path: path.clone(),
        events: 0,
        started_unix_ms: started,
        bus: Arc::clone(&bus),
    });
    drop(guard);
    for meta in bus.catalog() {
        bus.subscribe(
            &meta.id,
            Subscriber {
                priority: 0,
                once: false,
                filter: crate::observer::Filter::All,
                affinity: crate::event::Affinity::Main,
                callback: CallbackKind::Rust(Arc::new(record_callback)),
                owner: Some(OWNER.to_string()),
            },
        )
        .map_err(|e| ScriptError::new(ErrorKind::Internal, e.to_string()))?;
    }
    Ok(json!({
        "path": path.to_string_lossy(),
        "started_unix_ms": started,
        "base": base,
    }))
}

/// Stop the active session and write its footer.
pub fn stop() -> Result<SessionSummary, ScriptError> {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(mut inner) = guard.take() else {
        return Err(ScriptError::new(
            ErrorKind::Internal,
            "no session is being recorded",
        ));
    };
    inner.bus.revoke_owner(OWNER);
    let stopped = unix_ms();
    let footer = json!({
        "type": "session_stop",
        "ts_ms": stopped,
        "events": inner.events,
        "parts": inner.part,
    });
    if let Ok(size) = write_line(&mut inner.writer, &footer) {
        inner.written += size;
    }
    let _ = inner.writer.flush();
    Ok(SessionSummary {
        path: inner.path.to_string_lossy().to_string(),
        parts: inner.part + 1,
        events: inner.events,
        bytes: inner.written,
        started_unix_ms: inner.started_unix_ms,
        stopped_unix_ms: stopped,
    })
}

/// Whether a session is being recorded.
pub fn is_recording() -> bool {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// Base name of the active session, if any.
pub fn active_base() -> Option<String> {
    STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|inner| inner.base.clone())
}

/// Base name of the most recent recorded session in `dir`, if any.
pub fn latest_base(dir: &Path) -> Option<String> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            e.file_name()
                .to_string_lossy()
                .strip_suffix(".jsonl")
                .map(str::to_string)
        })
        .filter(|n| n.starts_with("session-") && !n.contains(".part-") && !n.contains(".export"))
        .collect();
    names.sort();
    names.pop()
}

fn is_safe_session_base(base: &str) -> bool {
    !base.is_empty()
        && !base.contains("..")
        && !base.contains('/')
        && !base.contains('\\')
        && !base.contains(':')
        && !base.contains('\0')
        && base
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Export the recorded parts of `base` (or the active session) to a clean
/// JSONL file, deduplicating events by `(seq, id)` and skipping truncated
/// trailing lines.
pub fn export(dir: &Path, base: Option<&str>, dest: Option<&Path>) -> Result<Value, ScriptError> {
    let base = match base {
        Some(base) => base.to_string(),
        None => {
            let guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
            let Some(inner) = guard.as_ref() else {
                return Err(ScriptError::new(
                    ErrorKind::Internal,
                    "no active session and no base given",
                ));
            };
            inner.base.clone()
        }
    };
    if !is_safe_session_base(&base) {
        return Err(ScriptError::new(
            ErrorKind::Config,
            format!("invalid session base name: {base:?}"),
        ));
    }
    if let Some(d) = dest {
        if d.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(ScriptError::new(
                ErrorKind::Config,
                format!("destination path must not contain '..': {}", d.display()),
            ));
        }
    }
    let dest = dest
        .map(Path::to_path_buf)
        .unwrap_or_else(|| dir.join(format!("{base}.export.jsonl")));
    let mut parts: Vec<PathBuf> = vec![dir.join(format!("{base}.jsonl"))];
    for n in 1..1000 {
        let p = dir.join(format!("{base}.part-{n}.jsonl"));
        if !p.exists() {
            break;
        }
        parts.push(p);
    }
    let mut seen = std::collections::HashSet::new();
    let mut events = 0u64;
    let mut duplicates = 0u64;
    let mut invalid = 0u64;
    let mut meta = Vec::new();
    let out_file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&dest)
        .map_err(|e| {
            ScriptError::new(
                ErrorKind::Io,
                format!("cannot create {}: {e}", dest.display()),
            )
        })?;
    let mut out = BufWriter::new(out_file);
    for part in &parts {
        let Ok(text) = std::fs::read_to_string(part) else {
            continue;
        };
        for line in text.lines() {
            let Ok(value) = serde_json::from_str::<Value>(line) else {
                invalid += 1; // truncated trailing line or garbage
                continue;
            };
            match value.get("type").and_then(Value::as_str) {
                Some("event") => {
                    let key = (
                        value.get("seq").and_then(Value::as_u64).unwrap_or(0),
                        value
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                    );
                    if !seen.insert(key) {
                        duplicates += 1;
                        continue;
                    }
                    events += 1;
                    writeln!(out, "{value}").map_err(|e| {
                        ScriptError::new(ErrorKind::Io, format!("write failed: {e}"))
                    })?;
                }
                _ => meta.push(value),
            }
        }
    }
    for m in &meta {
        writeln!(out, "{m}")
            .map_err(|e| ScriptError::new(ErrorKind::Io, format!("write failed: {e}")))?;
    }
    out.flush()
        .map_err(|e| ScriptError::new(ErrorKind::Io, format!("flush failed: {e}")))?;
    Ok(json!({
        "source_parts": parts.iter().map(|p| p.to_string_lossy().to_string()).collect::<Vec<_>>(),
        "dest": dest.to_string_lossy(),
        "events": events,
        "duplicates": duplicates,
        "invalid_lines": invalid,
        "meta_records": meta.len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{register_standard_events, EventBus, EventId, EventPayload};

    fn test_bus() -> Arc<EventBus> {
        let bus = Arc::new(EventBus::new(crate::event::BusConfig::default()));
        register_standard_events(&bus).unwrap();
        bus
    }

    #[test]
    fn records_stops_and_exports_deduplicated() {
        let dir = std::env::temp_dir().join(format!("aika-session-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let bus = test_bus();

        assert!(!is_recording());
        let info = start(Arc::clone(&bus), &dir, vec!["m1".to_string()]).unwrap();
        assert!(is_recording());
        let base = info["base"].as_str().unwrap().to_string();
        assert_eq!(active_base().as_deref(), Some(base.as_str()));
        let err = start(Arc::clone(&bus), &dir, vec![]).unwrap_err();
        assert!(err.message.contains("already"), "{}", err.message);

        for _ in 0..3 {
            bus.publish(Event::new(
                EventId::new("window.message"),
                EventPayload::Empty,
            ));
        }
        bus.pump_main(std::time::Duration::from_millis(50));

        let summary = stop().unwrap();
        assert_eq!(summary.events, 3);
        assert!(summary.started_unix_ms > 0);
        assert!(!is_recording());

        assert!(export(&dir, Some("../escape"), None).is_err());

        // Simulate a killed process: duplicate line + truncated trailing line.
        let path = PathBuf::from(&summary.path);
        let mut text = std::fs::read_to_string(&path).unwrap();
        let first_event = text
            .lines()
            .find(|line| line.contains("\"type\":\"event\""))
            .unwrap()
            .to_string();
        text.push_str(&first_event);
        text.push('\n');
        text.push_str("{\"type\":\"event\",\"seq\":1,\"id\":\"wi");
        std::fs::write(&path, text).unwrap();

        let value = export(&dir, Some(&base), None).unwrap();
        assert_eq!(value["events"], 3, "deduplicated events: {value}");
        assert_eq!(value["duplicates"], 1);
        assert!(value["invalid_lines"].as_u64().unwrap() >= 1);
        let exported = std::fs::read_to_string(value["dest"].as_str().unwrap()).unwrap();
        assert!(exported.contains("\"type\":\"session_start\""));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
