//! C ABI boundary. Every exported function is panic-safe: unwinding never
//! crosses into foreign (game) code.

use crate::config::{RuntimeConfig, CONFIG_FILE_NAME};
use crate::platform;
use crate::runtime;
use std::panic::{catch_unwind, AssertUnwindSafe};

/// Exit codes shared by the exported functions.
pub const STATUS_OK: i32 = 0;
pub const STATUS_INIT_FAILED: i32 = 1;
pub const STATUS_PANIC: i32 = 2;
pub const STATUS_ALREADY_RUNNING: i32 = 3;

fn run_guarded<F>(body: F) -> i32
where
    F: FnOnce() -> Result<(), (i32, String)>,
{
    let outcome = catch_unwind(AssertUnwindSafe(body));
    match outcome {
        Ok(Ok(())) => STATUS_OK,
        Ok(Err((code, message))) => {
            eprintln!("aika-runtime: {message}");
            code
        }
        Err(_) => {
            eprintln!("aika-runtime: panic caught at the FFI boundary");
            STATUS_PANIC
        }
    }
}

/// Initialize the runtime. Called by the proxy DLL outside the loader lock.
#[no_mangle]
pub extern "C" fn aika_runtime_init() -> i32 {
    run_guarded(|| {
        if runtime::running().is_some() {
            return Err((
                STATUS_ALREADY_RUNNING,
                "runtime already initialized".to_string(),
            ));
        }
        let base_dir =
            platform::module_dir().unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let config_path = base_dir.join(CONFIG_FILE_NAME);
        let config = RuntimeConfig::load_or_default(&config_path)
            .map_err(|err| (STATUS_INIT_FAILED, format!("config error: {err}")))?;
        runtime::boot_singleton(base_dir, config)
            .map(|_| ())
            .map_err(|err| (STATUS_INIT_FAILED, format!("init failed: {err}")))
    })
}

/// Request a graceful shutdown of the runtime (does not close the game).
#[no_mangle]
pub extern "C" fn aika_runtime_shutdown() -> i32 {
    run_guarded(|| {
        let requested = runtime::request_shutdown();
        if requested {
            Ok(())
        } else {
            Err((
                STATUS_INIT_FAILED,
                "shutdown requested before init or already requested".to_string(),
            ))
        }
    })
}

/// Hand a live `IDirect3DDevice9` to the Present instrumentation.
///
/// Must be called on the thread that owns the device (e.g. from the
/// `CreateDevice` detour). The caller keeps COM ownership: the runtime never
/// calls `AddRef`/`Release` and the device must stay alive until the runtime
/// shuts down. Returns `STATUS_OK` on success.
#[no_mangle]
pub extern "C" fn aika_runtime_provide_device(device: *mut std::ffi::c_void) -> i32 {
    run_guarded(|| {
        crate::instrumentation::present::PresentInstrumentor::provide_device(
            device,
            crate::instrumentation::present::DeviceSource::HandedOver,
        )
        .map(|_| ())
        .map_err(|err| (STATUS_INIT_FAILED, format!("provide_device failed: {err}")))
    })
}

/// Packed API version: `major << 16 | minor`.
#[no_mangle]
pub extern "C" fn aika_runtime_api_version() -> u32 {
    ((crate::API_VERSION_MAJOR as u32) << 16) | crate::API_VERSION_MINOR as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_version_is_packed() {
        let packed = aika_runtime_api_version();
        assert_eq!(packed >> 16, crate::API_VERSION_MAJOR as u32);
        assert_eq!(packed & 0xFFFF, crate::API_VERSION_MINOR as u32);
    }

    #[test]
    fn guarded_catches_panic() {
        let code = run_guarded(|| -> Result<(), (i32, String)> { panic!("boom") });
        assert_eq!(code, STATUS_PANIC);
    }

    #[test]
    fn guarded_maps_errors() {
        let code = run_guarded(|| Err((STATUS_INIT_FAILED, "nope".to_string())));
        assert_eq!(code, STATUS_INIT_FAILED);
    }
}
