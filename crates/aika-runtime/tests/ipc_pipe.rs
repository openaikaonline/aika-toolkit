//! End-to-end IPC test: a real runtime with a real named pipe, driven by the
//! same client the host CLI uses.
#![cfg(windows)]

use aika_runtime::config::RuntimeConfig;
use aika_runtime::ipc::{PipeClient, Request, Response};
use aika_runtime::runtime::Runtime;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn boot() -> (Arc<Runtime>, u32) {
    static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let unique = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("aika-ipc-{}-{unique}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut config = RuntimeConfig::default();
    // Unique pipe per runtime instance: several tests share one process.
    config.ipc.pipe = format!("\\\\.\\pipe\\aika-ipc-test-{}-{unique}", std::process::id());
    let runtime = Runtime::boot(dir, config).expect("runtime boots with IPC");
    let pid = std::process::id();
    (runtime, pid)
}

fn connect(runtime: &Runtime) -> PipeClient {
    let name = runtime
        .ipc
        .as_ref()
        .expect("ipc running")
        .name()
        .to_string();
    PipeClient::connect(&name, Duration::from_secs(2)).expect("connect")
}

fn request(client: &mut PipeClient, id: u64, method: &str, params: Value) -> Response {
    client
        .request(&Request {
            id,
            method: method.into(),
            params,
        })
        .expect("request succeeds")
}

#[test]
fn ipc_roundtrip_against_real_pipe() {
    let (runtime, pid) = boot();
    // The runtime's main thread is this test thread; pump while the pipe
    // threads work.
    let pump_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let pump_thread = {
        let runtime = Arc::clone(&runtime);
        let pump_stop = Arc::clone(&pump_stop);
        std::thread::spawn(move || {
            while !pump_stop.load(std::sync::atomic::Ordering::SeqCst) {
                runtime.pump(Duration::from_millis(10));
                std::thread::sleep(Duration::from_millis(2));
            }
        })
    };

    let mut client = connect(&runtime);

    let hello = request(
        &mut client,
        1,
        "runtime.hello",
        json!({ "protocol_version": aika_runtime::ipc::PROTOCOL_VERSION }),
    );
    assert_eq!(hello.result.unwrap()["pid"], pid);

    let status = request(&mut client, 2, "runtime.status", Value::Null);
    let status = status.result.expect("status result");
    assert_eq!(status["state"], "running");
    assert!(status["ipc"]["pipe"]
        .as_str()
        .unwrap()
        .contains(&pid.to_string()));

    // lua.eval executes on the main thread via the command queue.
    let eval = request(
        &mut client,
        3,
        "lua.eval",
        json!({ "code": "return 6 * 7" }),
    );
    assert_eq!(eval.result.expect("eval result")["output"], "42");

    // A Lua error comes back as an error payload, not a crash.
    let eval_err = request(
        &mut client,
        4,
        "lua.eval",
        json!({ "code": "error('bad')" }),
    );
    assert!(eval_err.error.is_some());

    let modules = request(&mut client, 5, "modules.list", Value::Null);
    assert!(modules.result.unwrap().is_array());

    let catalog = request(&mut client, 6, "events.catalog", Value::Null);
    let catalog = catalog.result.unwrap();
    assert!(catalog["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["id"] == "client.tick"));

    let observers = request(&mut client, 7, "observers.list", Value::Null);
    assert!(observers.result.unwrap().is_array());

    let diagnostics = request(&mut client, 8, "diagnostics.snapshot", Value::Null);
    assert!(
        diagnostics.result.unwrap()["lua_memory"]["limit_bytes"]
            .as_u64()
            .unwrap()
            > 0
    );

    // Unknown method is a protocol-level error.
    let unknown = request(&mut client, 9, "nope.nope", Value::Null);
    assert_eq!(unknown.error.unwrap().code, "UNKNOWN_METHOD");

    // Reconnection: dropping the client and connecting again works.
    drop(client);
    let mut client = connect(&runtime);
    let status = request(&mut client, 10, "runtime.status", Value::Null);
    assert_eq!(status.result.unwrap()["state"], "running");

    // Shutdown command transitions the runtime state.
    let shutdown = request(&mut client, 11, "runtime.shutdown", Value::Null);
    assert!(shutdown.result.is_some());
    let deadline = Instant::now() + Duration::from_secs(2);
    while runtime.state().name() != "shutting_down" && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(runtime.state().name(), "shutting_down");

    pump_stop.store(true, std::sync::atomic::Ordering::SeqCst);
    pump_thread.join().unwrap();
}

#[test]
fn events_tail_streams_through_the_pipe() {
    let (runtime, _pid) = boot();
    let pump_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let pump_thread = {
        let runtime = Arc::clone(&runtime);
        let pump_stop = Arc::clone(&pump_stop);
        std::thread::spawn(move || {
            while !pump_stop.load(std::sync::atomic::Ordering::SeqCst) {
                runtime.pump(Duration::from_millis(10));
                std::thread::sleep(Duration::from_millis(2));
            }
        })
    };
    let mut client = connect(&runtime);

    let publisher = {
        let runtime = Arc::clone(&runtime);
        std::thread::spawn(move || {
            for frame in 0..5u64 {
                std::thread::sleep(Duration::from_millis(30));
                runtime.bus.publish(aika_runtime::event::Event::new(
                    aika_runtime::event::EventId::new("client.tick"),
                    aika_runtime::event::EventPayload::Tick {
                        delta_ms: 16.0,
                        frame,
                    },
                ));
            }
        })
    };

    let tail = request(
        &mut client,
        1,
        "events.tail",
        json!({ "pattern": "client.tick", "duration_ms": 400, "max_events": 3 }),
    );
    let tail = tail.result.expect("tail result");
    assert_eq!(tail["events"].as_array().unwrap().len(), 3);
    publisher.join().unwrap();

    pump_stop.store(true, std::sync::atomic::Ordering::SeqCst);
    pump_thread.join().unwrap();
}

#[test]
fn ipc_handles_large_request_and_response_over_20kib() {
    let (runtime, _pid) = boot();
    let pump_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let pump_thread = {
        let runtime = Arc::clone(&runtime);
        let pump_stop = Arc::clone(&pump_stop);
        std::thread::spawn(move || {
            while !pump_stop.load(std::sync::atomic::Ordering::SeqCst) {
                runtime.pump(Duration::from_millis(10));
                std::thread::sleep(Duration::from_millis(2));
            }
        })
    };

    let mut client = connect(&runtime);
    let padding = "x".repeat(20_000);
    let code = format!("-- {padding}\nreturn string.rep('A', 24000)");
    let resp = request(&mut client, 1, "lua.eval", json!({ "code": code }));
    let output = resp
        .result
        .expect("large eval succeeds")
        .get("output")
        .and_then(Value::as_str)
        .expect("output string")
        .to_string();
    assert_eq!(output.len(), 24_000);
    assert!(output.bytes().all(|b| b == b'A'));

    pump_stop.store(true, std::sync::atomic::Ordering::SeqCst);
    pump_thread.join().unwrap();
}
