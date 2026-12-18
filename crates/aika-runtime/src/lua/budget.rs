//! Instruction budget enforcement for Lua.

use crate::error::{ErrorKind, ScriptError};
use mlua::{HookTriggers, Lua, VmState};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Number of VM instructions between hook checks.
pub const HOOK_PERIOD: u64 = 10_000;

/// Install the count hook that consumes the shared per-callback budget.
pub fn install_hook(lua: &Lua, remaining: Arc<AtomicU64>) -> Result<(), ScriptError> {
    let triggers = HookTriggers::new().every_nth_instruction(HOOK_PERIOD as u32);
    lua.set_hook(triggers, move |_lua, _debug| {
        let left = remaining.load(Ordering::SeqCst);
        if left <= HOOK_PERIOD {
            remaining.store(0, Ordering::SeqCst);
            return Err(mlua::Error::RuntimeError(
                "instruction budget exceeded".into(),
            ));
        }
        remaining.fetch_sub(HOOK_PERIOD, Ordering::SeqCst);
        Ok(VmState::Continue)
    })
    .map_err(|err| {
        ScriptError::new(
            ErrorKind::Lua,
            format!("cannot install instruction hook: {err}"),
        )
    })
}
