//! Direct3D 9 `IDirect3DDevice9::Present` vtable instrumentation.
//!
//! The hook replaces one entry of the device vtable and restores it exactly
//! on uninstall. The detour publishes `frame.present` (and can drive the tick
//! source) before chaining to the original Present.
//!
//! Validated at the mechanism level with a synthetic vtable; real-device
//! validation requires the client and is tracked in INSTRUMENTATION.md.

use crate::event::{Event, EventBus, EventId, EventPayload};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// Index of `Present` in the `IDirect3DDevice9` vtable (after IUnknown's 3).
pub const PRESENT_VTABLE_INDEX: usize = 17;

type PresentFn =
    unsafe extern "system" fn(*mut std::ffi::c_void, *const Rect, *const Rect, usize, usize) -> i32;

#[repr(C)]
#[derive(Default)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

static ORIGINAL_PRESENT: AtomicUsize = AtomicUsize::new(0);
static PRESENT_BUS: OnceLock<Mutex<Option<Arc<EventBus>>>> = OnceLock::new();

fn bus_slot() -> &'static Mutex<Option<Arc<EventBus>>> {
    PRESENT_BUS.get_or_init(|| Mutex::new(None))
}

unsafe extern "system" fn detour_present(
    device: *mut std::ffi::c_void,
    source: *const Rect,
    dest: *const Rect,
    window: usize,
    dirty: usize,
) -> i32 {
    if let Some(bus) = bus_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
    {
        bus.publish(Event::new(
            EventId::new("frame.present"),
            EventPayload::Empty,
        ));
    }
    let original: PresentFn = std::mem::transmute(ORIGINAL_PRESENT.load(Ordering::SeqCst));
    original(device, source, dest, window, dirty)
}

/// Installed vtable patch. Restores the original entry on drop.
#[derive(Debug)]
pub struct PresentHook {
    slot: *mut usize,
    original: usize,
    installed: bool,
}

unsafe impl Send for PresentHook {}

impl PresentHook {
    /// Patch the `Present` entry of a device vtable.
    ///
    /// # Safety
    /// `device` must be a live `IDirect3DDevice9*` used only from the thread
    /// that owns it (D3D9 devices are not free-threaded).
    pub unsafe fn install(device: *mut std::ffi::c_void, bus: Arc<EventBus>) -> Option<Self> {
        if device.is_null() {
            return None;
        }
        *bus_slot().lock().unwrap_or_else(|e| e.into_inner()) = Some(bus);
        let vtable = *(device as *mut *mut usize);
        if vtable.is_null() {
            return None;
        }
        let slot = vtable.add(PRESENT_VTABLE_INDEX);
        let original = *slot;
        if original == 0 {
            return None;
        }
        ORIGINAL_PRESENT.store(original, Ordering::SeqCst);
        let detour: PresentFn = detour_present;
        super::protect::write_pointer(slot, detour as usize)?;
        Some(Self {
            slot,
            original,
            installed: true,
        })
    }

    pub fn original(&self) -> usize {
        self.original
    }

    /// Restore the vtable entry.
    pub fn uninstall(&mut self) {
        if self.installed {
            unsafe {
                super::protect::write_pointer(self.slot, self.original);
            }
            self.installed = false;
        }
    }
}

impl Drop for PresentHook {
    fn drop(&mut self) {
        self.uninstall();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{register_standard_events, EventBus};
    use std::sync::atomic::AtomicUsize;

    static ORIGINAL_CALLS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "system" fn fake_present(
        _device: *mut std::ffi::c_void,
        _source: *const Rect,
        _dest: *const Rect,
        _window: usize,
        _dirty: usize,
    ) -> i32 {
        ORIGINAL_CALLS.fetch_add(1, Ordering::SeqCst);
        0
    }

    #[test]
    fn hooks_the_present_slot_and_restores_it() {
        // Synthetic vtable with the Present slot filled by `fake_present`.
        let mut vtable: [usize; 20] = [0; 20];
        let fake: PresentFn = fake_present;
        vtable[PRESENT_VTABLE_INDEX] = fake as usize;
        let vtable_ptr = vtable.as_mut_ptr();
        let mut fake_device: *mut usize = vtable_ptr;

        let bus = Arc::new(EventBus::new(Default::default()));
        register_standard_events(&bus).unwrap();
        let seen = Arc::new(AtomicUsize::new(0));
        let seen_cb = Arc::clone(&seen);
        bus.subscribe(
            &EventId::new("frame.present"),
            crate::observer::Subscriber {
                priority: 0,
                once: false,
                filter: crate::observer::Filter::All,
                affinity: crate::event::Affinity::Main,
                callback: crate::observer::CallbackKind::Rust(Arc::new(move |_| {
                    seen_cb.fetch_add(1, Ordering::SeqCst);
                    crate::observer::CallbackResult::Continue
                })),
                owner: None,
            },
        )
        .unwrap();

        let mut hook =
            unsafe { PresentHook::install(&mut fake_device as *mut _ as *mut _, Arc::clone(&bus)) }
                .expect("vtable patched");
        let detour_fn: PresentFn = detour_present;
        assert_eq!(vtable[PRESENT_VTABLE_INDEX], detour_fn as usize);

        // Call through the vtable like the game would.
        let present: PresentFn = unsafe { std::mem::transmute(vtable[PRESENT_VTABLE_INDEX]) };
        unsafe {
            present(
                &mut fake_device as *mut _ as *mut _,
                std::ptr::null(),
                std::ptr::null(),
                0,
                0,
            )
        };
        bus.pump_main(std::time::Duration::from_millis(20));
        assert_eq!(seen.load(Ordering::SeqCst), 1);
        assert_eq!(ORIGINAL_CALLS.load(Ordering::SeqCst), 1);

        hook.uninstall();
        assert_eq!(vtable[PRESENT_VTABLE_INDEX], fake as usize);
        let present: PresentFn = unsafe { std::mem::transmute(vtable[PRESENT_VTABLE_INDEX]) };
        unsafe {
            present(
                &mut fake_device as *mut _ as *mut _,
                std::ptr::null(),
                std::ptr::null(),
                0,
                0,
            )
        };
        bus.pump_main(std::time::Duration::from_millis(20));
        assert_eq!(seen.load(Ordering::SeqCst), 1, "no events after uninstall");
        assert_eq!(ORIGINAL_CALLS.load(Ordering::SeqCst), 2);
    }
}
