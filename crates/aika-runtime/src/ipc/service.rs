//! IPC service: request routing plus the command queue that marshals work
//! onto the main thread (the only thread allowed to touch Lua or modules).
//!
//! Pipe connection threads run `handle_request`; operations that need the
//! scripting runtime are sent as [`Command`]s and executed by
//! `Runtime::pump` on the main thread.

use super::protocol::{codes, ErrorPayload, Request, Response, PROTOCOL_VERSION};
use crate::event::{Event, EventBus, EventPayload};
use serde_json::{json, Value};
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

/// Default time a request waits for the main thread to answer.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug)]
pub enum Op {
    Status,
    ScriptsList,
    ScriptsReload {
        module: String,
    },
    ModulesList,
    ModuleToggle {
        id: String,
        enabled: bool,
    },
    EventsCatalog,
    EventsTail {
        owner: String,
        pattern: Option<String>,
        max_events: usize,
        duration_ms: u64,
        reply: Sender<Result<Receiver<Value>, ErrorPayload>>,
    },
    Unsubscribe {
        owner: String,
    },
    ObserversList,
    Diagnostics,
    Eval {
        module: String,
        code: String,
    },
    RenderStats,
    EventsStats,
    InputStats,
    NetworkStats,
    RuntimeHealth,
    SessionStart,
    SessionStop,
    SessionExport {
        base: Option<String>,
        dest: Option<String>,
    },
    EventsSearch {
        pattern: Option<String>,
        limit: usize,
    },
    Shutdown,
}

pub struct Command {
    pub op: Op,
    pub reply: Option<Sender<Result<Value, ErrorPayload>>>,
}

/// Producer side of the main-thread command queue.
#[derive(Clone, Debug)]
pub struct CommandQueue {
    sender: Sender<Command>,
}

/// Consumer side, owned by the runtime.
#[derive(Debug)]
pub struct CommandReceiver {
    receiver: Receiver<Command>,
}

pub fn command_queue() -> (CommandQueue, CommandReceiver) {
    let (sender, receiver) = std::sync::mpsc::channel();
    (CommandQueue { sender }, CommandReceiver { receiver })
}

impl CommandQueue {
    pub fn send(&self, command: Command) {
        let _ = self.sender.send(command);
    }
}

impl CommandReceiver {
    pub fn try_recv(&self) -> Option<Command> {
        self.receiver.try_recv().ok()
    }
}

/// Serialize an event for IPC consumers (network data as bounded hex).
pub fn event_to_json(event: &Event) -> Value {
    let source = match event.source {
        crate::event::ThreadSource::Main => "main".to_string(),
        crate::event::ThreadSource::Worker(id) => format!("worker:{id}"),
        crate::event::ThreadSource::Ipc => "ipc".to_string(),
    };
    let payload = match &event.payload {
        EventPayload::Empty => json!({ "kind": "empty" }),
        EventPayload::Tick { delta_ms, frame } => {
            json!({ "kind": "tick", "delta_ms": delta_ms, "frame": frame })
        }
        EventPayload::Net {
            direction,
            opcode,
            data,
        } => {
            let mut value = json!({
                "kind": "net",
                "direction": match direction { crate::event::Direction::Send => "send", crate::event::Direction::Recv => "recv" },
                "opcode": opcode,
                "size": data.len(),
            });
            if data.len() <= 256 {
                let hex: String = data.iter().map(|b| format!("{b:02x}")).collect();
                value["data_hex"] = json!(hex);
            }
            value
        }
        EventPayload::Window {
            hwnd,
            msg,
            wparam,
            lparam,
        } => json!({
            "kind": "window", "hwnd": hwnd, "message": msg, "wparam": wparam, "lparam": lparam
        }),
        EventPayload::Text(text) => json!({ "kind": "text", "text": text.as_ref() }),
        EventPayload::Custom(_) => json!({ "kind": "custom" }),
    };
    json!({
        "id": event.id.as_str(),
        "version": event.version,
        "seq": event.seq,
        "source": source,
        "timestamp_ms": event.timestamp_ms,
        "payload": payload,
    })
}

fn hello_response(id: u64) -> Response {
    Response::ok(
        id,
        json!({
            "protocol_version": PROTOCOL_VERSION,
            "runtime_version": crate::VERSION,
            "api_version": format!("{}.{}", crate::API_VERSION_MAJOR, crate::API_VERSION_MINOR),
            "pid": std::process::id(),
            "max_message_bytes": super::protocol::MAX_MESSAGE_BYTES,
        }),
    )
}

/// Route one request. Runs on the pipe thread; returns the response to send.
pub fn handle_request(request: Request, commands: &CommandQueue, bus: &EventBus) -> Response {
    let id = request.id;
    if request.method == "runtime.hello" {
        return hello_response(id);
    }
    let op = match request.method.as_str() {
        "runtime.status" => Op::Status,
        "scripts.list" => Op::ScriptsList,
        "scripts.reload" => match request.params.get("module").and_then(Value::as_str) {
            Some(module) => Op::ScriptsReload {
                module: module.to_string(),
            },
            None => return Response::err(id, codes::PARAM_INVALID, "missing 'module' parameter"),
        },
        "modules.list" => Op::ModulesList,
        "modules.enable" | "modules.disable" => {
            match request.params.get("id").and_then(Value::as_str) {
                Some(module_id) => Op::ModuleToggle {
                    id: module_id.to_string(),
                    enabled: request.method == "modules.enable",
                },
                None => return Response::err(id, codes::PARAM_INVALID, "missing 'id' parameter"),
            }
        }
        "events.catalog" => Op::EventsCatalog,
        "events.tail" => {
            let pattern = request
                .params
                .get("pattern")
                .and_then(Value::as_str)
                .map(str::to_string);
            let max_events = request
                .params
                .get("max_events")
                .and_then(Value::as_u64)
                .unwrap_or(32)
                .min(1024) as usize;
            let duration_ms = request
                .params
                .get("duration_ms")
                .and_then(Value::as_u64)
                .unwrap_or(1000)
                .min(30_000);
            let (reply_tx, reply_rx) = std::sync::mpsc::channel();
            commands.send(Command {
                op: Op::EventsTail {
                    owner: format!("ipc-tail-{id}"),
                    pattern,
                    max_events,
                    duration_ms,
                    reply: reply_tx,
                },
                reply: None,
            });
            return match reply_rx.recv_timeout(COMMAND_TIMEOUT) {
                Ok(Ok(events_rx)) => {
                    let mut events = Vec::new();
                    let deadline = std::time::Instant::now() + Duration::from_millis(duration_ms);
                    while events.len() < max_events {
                        let remaining =
                            deadline.saturating_duration_since(std::time::Instant::now());
                        if remaining.is_zero() {
                            break;
                        }
                        match events_rx.recv_timeout(remaining) {
                            Ok(value) => events.push(value),
                            Err(_) => break,
                        }
                    }
                    commands.send(Command {
                        op: Op::Unsubscribe {
                            owner: format!("ipc-tail-{id}"),
                        },
                        reply: None,
                    });
                    let truncated = events.len() >= max_events;
                    Response::ok(id, json!({ "events": events, "truncated": truncated }))
                }
                Ok(Err(error)) => Response {
                    id,
                    result: None,
                    error: Some(error),
                },
                Err(_) => Response::err(id, codes::TIMEOUT, "main thread did not answer in time"),
            };
        }
        "observers.list" => Op::ObserversList,
        "diagnostics.snapshot" => Op::Diagnostics,
        "lua.eval" => {
            let module = request
                .params
                .get("module")
                .and_then(Value::as_str)
                .unwrap_or("console");
            let Some(code) = request.params.get("code").and_then(Value::as_str) else {
                return Response::err(id, codes::PARAM_INVALID, "missing 'code' parameter");
            };
            Op::Eval {
                module: module.to_string(),
                code: code.to_string(),
            }
        }
        "render.stats" => Op::RenderStats,
        "events.stats" => Op::EventsStats,
        "input.stats" => Op::InputStats,
        "network.stats" => Op::NetworkStats,
        "runtime.health" => Op::RuntimeHealth,
        "session.start" => Op::SessionStart,
        "session.stop" => Op::SessionStop,
        "session.export" => Op::SessionExport {
            base: request
                .params
                .get("base")
                .and_then(Value::as_str)
                .map(str::to_string),
            dest: request
                .params
                .get("dest")
                .and_then(Value::as_str)
                .map(str::to_string),
        },
        "events.search" => Op::EventsSearch {
            pattern: request
                .params
                .get("pattern")
                .and_then(Value::as_str)
                .map(str::to_string),
            limit: request
                .params
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(50)
                .min(1000) as usize,
        },
        "runtime.shutdown" => Op::Shutdown,
        other => {
            return Response::err(
                id,
                codes::UNKNOWN_METHOD,
                format!("unknown method: {other}"),
            )
        }
    };

    if matches!(op, Op::EventsTail { .. }) {
        unreachable!("handled above");
    }
    let (reply_tx, reply_rx) = std::sync::mpsc::channel();
    commands.send(Command {
        op,
        reply: Some(reply_tx),
    });
    let _ = bus;
    match reply_rx.recv_timeout(COMMAND_TIMEOUT) {
        Ok(Ok(result)) => Response::ok(id, result),
        Ok(Err(error)) => Response {
            id,
            result: None,
            error: Some(error),
        },
        Err(_) => Response::err(id, codes::TIMEOUT, "main thread did not answer in time"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{EventClass, EventId, EventMeta, Stability};

    fn bus() -> EventBus {
        let bus = EventBus::new(Default::default());
        bus.register_event(EventMeta::new(
            "test.event",
            EventClass::Reliable,
            Stability::Stable,
            "t",
        ))
        .unwrap();
        bus
    }

    fn executor(commands: CommandReceiver) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            while let Some(command) = {
                std::thread::sleep(Duration::from_millis(1));
                commands.try_recv()
            } {
                match command.op {
                    Op::Status => command
                        .reply
                        .unwrap()
                        .send(Ok(json!({"state": "running"})))
                        .unwrap(),
                    Op::Shutdown => {
                        command.reply.unwrap().send(Ok(json!({}))).unwrap();
                    }
                    other => command
                        .reply
                        .unwrap()
                        .send(Err(ErrorPayload {
                            code: codes::INTERNAL.into(),
                            message: format!("unexpected op: {other:?}"),
                            data: Value::Null,
                        }))
                        .unwrap(),
                }
            }
        })
    }

    fn request(id: u64, method: &str) -> Request {
        Request {
            id,
            method: method.into(),
            params: Value::Null,
        }
    }

    #[test]
    fn hello_is_answered_locally() {
        let (queue, _receiver) = command_queue();
        let bus = bus();
        let response = handle_request(request(1, "runtime.hello"), &queue, &bus);
        assert_eq!(response.id, 1);
        let result = response.result.unwrap();
        assert_eq!(result["protocol_version"], PROTOCOL_VERSION);
        assert_eq!(result["runtime_version"], crate::VERSION);
        assert_eq!(result["pid"], std::process::id());
    }

    #[test]
    fn unknown_method_is_rejected() {
        let (queue, _receiver) = command_queue();
        let bus = bus();
        let response = handle_request(request(2, "nope.nope"), &queue, &bus);
        assert_eq!(response.error.unwrap().code, codes::UNKNOWN_METHOD);
    }

    #[test]
    fn status_roundtrips_through_the_queue() {
        let (queue, receiver) = command_queue();
        let worker = executor(receiver);
        let bus = bus();
        let response = handle_request(request(3, "runtime.status"), &queue, &bus);
        assert_eq!(response.result.unwrap()["state"], "running");
        drop(queue);
        worker.join().unwrap();
    }

    #[test]
    fn timeout_when_main_thread_is_absent() {
        let (queue, _receiver) = command_queue();
        let bus = bus();
        let response = handle_request(request(4, "runtime.status"), &queue, &bus);
        assert_eq!(response.error.unwrap().code, codes::TIMEOUT);
    }

    #[test]
    fn events_tail_collects_matching_events() {
        let bus = Arc::new(bus());
        let (queue, receiver) = command_queue();
        let bus_exec = Arc::clone(&bus);
        let worker = std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(1));
            let Some(command) = receiver.try_recv() else {
                continue;
            };
            match command.op {
                Op::EventsTail { reply, owner, .. } => {
                    let (tx, rx) = std::sync::mpsc::channel();
                    bus_exec
                        .subscribe(
                            &EventId::new("test.event"),
                            crate::observer::Subscriber {
                                priority: 0,
                                once: false,
                                filter: crate::observer::Filter::All,
                                affinity: crate::event::Affinity::Main,
                                callback: crate::observer::CallbackKind::Rust(Arc::new(
                                    move |event| {
                                        let _ = tx.send(event_to_json(event));
                                        crate::observer::CallbackResult::Continue
                                    },
                                )),
                                owner: Some(owner),
                            },
                        )
                        .unwrap();
                    reply.send(Ok(rx)).unwrap();
                }
                Op::Unsubscribe { owner } => {
                    bus_exec.revoke_owner(&owner);
                }
                Op::Shutdown => break,
                _ => {}
            }
        });
        let tail_queue = queue.clone();
        let tail_bus = Arc::clone(&bus);
        let tailer = std::thread::spawn(move || {
            handle_request(
                Request {
                    id: 5,
                    method: "events.tail".into(),
                    params: json!({"duration_ms": 300, "max_events": 2}),
                },
                &tail_queue,
                &tail_bus,
            )
        });
        // Feed events while the tail window is open (robust under load).
        while !tailer.is_finished() {
            bus.publish(Event::new(EventId::new("test.event"), EventPayload::Empty));
            bus.pump_main(Duration::from_millis(10));
            std::thread::sleep(Duration::from_millis(10));
        }
        let response = tailer.join().unwrap();
        let result = response.result.unwrap();
        assert_eq!(result["events"].as_array().unwrap().len(), 2);
        queue.send(Command {
            op: Op::Shutdown,
            reply: None,
        });
        worker.join().unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while !bus.observers().is_empty() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(bus.observers().len(), 0, "tail observer must be removed");
    }

    use std::sync::Arc;
}
