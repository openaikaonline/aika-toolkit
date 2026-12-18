//! Conversion of bus events into Lua tables.

use crate::event::{Direction, Event, EventPayload, ThreadSource};
use mlua::{Lua, Result as LuaResult, Table};

/// Maximum number of network bytes copied into a Lua string. Larger payloads
/// are only described by size.
pub const MAX_NET_BYTES: usize = 4096;

pub fn event_to_table(lua: &Lua, event: &Event) -> LuaResult<Table> {
    let table = lua.create_table()?;
    table.set("id", event.id.as_str())?;
    table.set("version", event.version)?;
    table.set("seq", event.seq)?;
    table.set("timestamp_ms", event.timestamp_ms)?;
    table.set(
        "source",
        match event.source {
            ThreadSource::Main => "main".to_string(),
            ThreadSource::Worker(id) => format!("worker:{id}"),
            ThreadSource::Ipc => "ipc".to_string(),
        },
    )?;
    match &event.payload {
        EventPayload::Empty => {
            table.set("kind", "empty")?;
        }
        EventPayload::Tick { delta_ms, frame } => {
            table.set("kind", "tick")?;
            table.set("delta_ms", *delta_ms)?;
            table.set("frame", *frame)?;
        }
        EventPayload::Net {
            direction,
            opcode,
            data,
        } => {
            table.set("kind", "net")?;
            table.set(
                "direction",
                match direction {
                    Direction::Send => "send",
                    Direction::Recv => "recv",
                },
            )?;
            table.set("opcode", *opcode)?;
            table.set("size", data.len())?;
            if data.len() <= MAX_NET_BYTES {
                table.set("data", lua.create_string(data.as_ref())?)?;
            }
        }
        EventPayload::Window {
            hwnd,
            msg,
            wparam,
            lparam,
        } => {
            table.set("kind", "window")?;
            table.set("hwnd", *hwnd)?;
            table.set("message", *msg)?;
            table.set("wparam", *wparam)?;
            table.set("lparam", *lparam)?;
        }
        EventPayload::Text(text) => {
            table.set("kind", "text")?;
            table.set("text", text.as_ref())?;
        }
        EventPayload::Custom(_) => {
            table.set("kind", "custom")?;
        }
    }
    Ok(table)
}
