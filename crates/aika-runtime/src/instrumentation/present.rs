//! Direct3D 9 `IDirect3DDevice9::Present` vtable instrumentation.
//!
//! The hook replaces one entry of the device vtable and restores it exactly
//! on uninstall. The detour publishes `frame.present` (and can drive the tick
//! source) before chaining to the original Present.
//!
//! `PresentInstrumentor` integrates the hook with the instrumentation
//! registry: it starts when `instrumentation.frame` is enabled and waits for
//! an authorized integration to hand over a live `IDirect3DDevice9` through
//! [`PresentInstrumentor::provide_device`]. The runtime never obtains the
//! device by itself (no hooks on `Direct3DCreate9`/`CreateDevice` here).
//!
//! Validated at the mechanism level with a synthetic vtable and against a
//! real D3D9 device in `examples/present_demo.rs`; real-client validation
//! requires the client and is tracked in INSTRUMENTATION.md.

#[cfg(windows)]
mod imp {
    use crate::error::{ErrorKind, ScriptError};
    use crate::event::{Event, EventBus, EventId, EventPayload};
    use crate::instrumentation::{protect, InstrumentationContext, Instrumentor};
    use crate::logging::Logger;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex, OnceLock};
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;

    /// Index of `Present` in the `IDirect3DDevice9` vtable (after IUnknown's 3).
    pub const PRESENT_VTABLE_INDEX: usize = 17;

    type PresentFn = unsafe extern "system" fn(
        *mut std::ffi::c_void,
        *const Rect,
        *const Rect,
        usize,
        usize,
    ) -> i32;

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
    static PRESENTS: AtomicU64 = AtomicU64::new(0);
    static PRESENT_FAILURES: AtomicU64 = AtomicU64::new(0);
    static PRESENT_DEVICE_LOST: AtomicU64 = AtomicU64::new(0);
    static PRESENT_NANOS: AtomicU64 = AtomicU64::new(0);
    static PRESENT_LAST_HRESULT: AtomicU64 = AtomicU64::new(0);

    /// `D3DERR_DEVICELOST`.
    const D3DERR_DEVICELOST: u32 = 0x8876_01C2;

    /// Number of `Present` calls observed by the detour since process start.
    pub fn presents_count() -> u64 {
        PRESENTS.load(Ordering::Relaxed)
    }

    /// Aggregated render metrics (no per-call events: cheap enough for 1000/s).
    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct RenderStats {
        pub presents: u64,
        pub failures: u64,
        pub device_lost: u64,
        pub total_nanos: u64,
        pub avg_nanos: u64,
        pub last_hresult: u32,
    }

    impl PresentInstrumentor {
        /// Aggregated metrics of the Present detour.
        pub fn render_stats() -> RenderStats {
            let presents = PRESENTS.load(Ordering::Relaxed);
            let total_nanos = PRESENT_NANOS.load(Ordering::Relaxed);
            RenderStats {
                presents,
                failures: PRESENT_FAILURES.load(Ordering::Relaxed),
                device_lost: PRESENT_DEVICE_LOST.load(Ordering::Relaxed),
                total_nanos,
                avg_nanos: total_nanos.checked_div(presents).unwrap_or(0),
                last_hresult: PRESENT_LAST_HRESULT.load(Ordering::Relaxed) as u32,
            }
        }
    }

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
        let started = std::time::Instant::now();
        PRESENTS.fetch_add(1, Ordering::Relaxed);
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
        let result = original(device, source, dest, window, dirty);
        PRESENT_NANOS.fetch_add(started.elapsed().as_nanos() as u64, Ordering::Relaxed);
        if result != 0 {
            PRESENT_FAILURES.fetch_add(1, Ordering::Relaxed);
            PRESENT_LAST_HRESULT.store(result as u32 as u64, Ordering::Relaxed);
            if result as u32 == D3DERR_DEVICELOST {
                PRESENT_DEVICE_LOST.fetch_add(1, Ordering::Relaxed);
            }
        }
        result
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
            protect::write_pointer(slot, detour as usize)?;
            Some(Self {
                slot,
                original,
                installed: true,
            })
        }

        #[allow(dead_code)]
        pub fn original(&self) -> usize {
            self.original
        }

        /// Restore the vtable entry.
        pub fn uninstall(&mut self) {
            if self.installed {
                unsafe {
                    protect::write_pointer(self.slot, self.original);
                }
                self.installed = false;
                // Release the bus reference so a stale detour pointer cannot
                // publish into the old bus after uninstall.
                *bus_slot().lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
        }
    }

    impl Drop for PresentHook {
        fn drop(&mut self) {
            self.uninstall();
        }
    }

    /// How an authorized integration obtained the device it hands over.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum DeviceSource {
        /// The host application created the device on the calling thread.
        CreatedByHost,
        /// Another in-process component handed the device over.
        HandedOver,
    }

    /// One device provided by an authorized integration.
    ///
    /// Contract (see the module docs): the pointer must stay valid until
    /// [`PresentInstrumentor::revoke_device`] is called with its `generation`;
    /// the integration owns the device and is responsible for calling `Release`
    /// only after revoking. The hook must be installed and removed on the thread
    /// that owns the device (`provide`/`revoke` record and enforce it).
    #[derive(Debug)]
    struct DeviceSlot {
        device: *mut std::ffi::c_void,
        source: DeviceSource,
        thread: u32,
        generation: u64,
    }

    #[derive(Default)]
    struct Shared {
        bus: Option<Arc<EventBus>>,
        logger: Option<Logger>,
        device: Option<DeviceSlot>,
        hook: Option<PresentHook>,
        next_generation: u64,
    }

    // SAFETY: all access is serialized by the mutex; `PresentHook` is Send and the
    // raw device pointer is only dereferenced on the thread that provided it.
    unsafe impl Send for Shared {}

    static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

    fn with_shared<T>(f: impl FnOnce(&mut Shared) -> T) -> T {
        let mut guard = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        f(guard.get_or_insert_with(Shared::default))
    }

    fn install_error(message: impl Into<String>) -> ScriptError {
        ScriptError::new(ErrorKind::Instrumentation, message)
    }

    fn try_install(shared: &mut Shared) -> Result<(), ScriptError> {
        if shared.hook.is_some() {
            return Err(install_error("Present hook already installed"));
        }
        let (Some(slot), Some(bus)) = (shared.device.as_ref(), shared.bus.as_ref()) else {
            return Ok(());
        };
        let hook =
            unsafe { PresentHook::install(slot.device, Arc::clone(bus)) }.ok_or_else(|| {
                install_error("could not install Present hook (null device, vtable or slot)")
            })?;
        shared.hook = Some(hook);
        if let Some(logger) = &shared.logger {
            logger.info(
                "instrumentation",
                format!(
                    "Present hook installed on device {:p} (generation {}, {:?})",
                    slot.device, slot.generation, slot.source
                ),
            );
        }
        Ok(())
    }

    /// Instrumentor that owns the Present hook lifecycle.
    #[derive(Default)]
    pub struct PresentInstrumentor;

    impl PresentInstrumentor {
        pub fn new() -> Self {
            Self
        }

        /// Hand a live `IDirect3DDevice9` over to the active instrumentor.
        ///
        /// Returns the device generation, required by [`Self::revoke_device`].
        /// Must be called on the thread that owns the device, after the
        /// instrumentor was started (`instrumentation.frame = true`).
        pub fn provide_device(
            device: *mut std::ffi::c_void,
            source: DeviceSource,
        ) -> Result<u64, ScriptError> {
            if device.is_null() {
                return Err(install_error("device pointer is null"));
            }
            with_shared(|shared| {
                if shared.bus.is_none() {
                    return Err(install_error("present instrumentor is not active"));
                }
                if shared.device.is_some() {
                    return Err(install_error(
                        "a device is already provided; revoke it first",
                    ));
                }
                shared.next_generation += 1;
                let generation = shared.next_generation;
                #[allow(unused_unsafe)]
                let thread = unsafe { GetCurrentThreadId() };
                shared.device = Some(DeviceSlot {
                    device,
                    source,
                    thread,
                    generation,
                });
                try_install(shared)?;
                Ok(generation)
            })
        }

        /// Remove the hook and forget the device. Must run on the owning thread
        /// and before the integration releases the device.
        pub fn revoke_device(generation: u64) -> Result<(), ScriptError> {
            with_shared(|shared| {
                let Some(slot) = shared.device.as_ref() else {
                    return Err(install_error("no device is provided"));
                };
                if slot.generation != generation {
                    return Err(install_error(format!(
                        "generation mismatch: provided {} requested {generation}",
                        slot.generation
                    )));
                }
                #[allow(unused_unsafe)]
                let thread = unsafe { GetCurrentThreadId() };
                if slot.thread != thread {
                    return Err(install_error(
                        "revoke_device must run on the thread that owns the device",
                    ));
                }
                drop(shared.hook.take());
                shared.device = None;
                if let Some(logger) = &shared.logger {
                    logger.info("instrumentation", "Present hook removed (device revoked)");
                }
                Ok(())
            })
        }

        /// Generation of the currently provided device, if any.
        pub fn device_generation() -> Option<u64> {
            with_shared(|shared| shared.device.as_ref().map(|slot| slot.generation))
        }

        /// Whether the hook is currently installed.
        pub fn is_hooked() -> bool {
            with_shared(|shared| shared.hook.is_some())
        }

        /// Snapshot for diagnostics: `initialized` only means the instrumentor
        /// started (registry + bus); the hook is `hooked` only after a device was
        /// provided by an authorized integration.
        pub fn status() -> PresentStatus {
            with_shared(|shared| PresentStatus {
                initialized: shared.bus.is_some(),
                device_available: shared.device.is_some(),
                hooked: shared.hook.is_some(),
                presents_count: presents_count(),
                device_generation: shared.device.as_ref().map(|slot| slot.generation),
            })
        }
    }

    /// Diagnostic snapshot of the Present instrumentation.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct PresentStatus {
        pub initialized: bool,
        pub device_available: bool,
        pub hooked: bool,
        pub presents_count: u64,
        pub device_generation: Option<u64>,
    }

    impl Instrumentor for PresentInstrumentor {
        fn id(&self) -> &'static str {
            "present"
        }

        fn init(&mut self, context: &InstrumentationContext) -> Result<(), ScriptError> {
            with_shared(|shared| {
                if shared.bus.is_some() {
                    return Err(install_error("present instrumentor already initialized"));
                }
                shared.bus = Some(Arc::clone(&context.bus));
                shared.logger = Some(context.logger.clone());
                try_install(shared)
            })
        }

        fn shutdown(&mut self) {
            with_shared(|shared| {
                if let Some(hook) = shared.hook.take() {
                    let owner = shared.device.as_ref().map(|slot| slot.thread);
                    #[allow(unused_unsafe)]
                    let thread = unsafe { GetCurrentThreadId() };
                    if owner.is_some_and(|owner| owner != thread) {
                        // Restoring the vtable from a foreign thread could race the
                        // device owner; leak the hook instead (documented).
                        std::mem::forget(hook);
                        if let Some(logger) = &shared.logger {
                            logger.warn(
                                "instrumentation",
                                "Present hook leaked: shutdown ran on a non-owner thread",
                            );
                        }
                    } else {
                        drop(hook);
                    }
                }
                shared.bus = None;
            });
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::event::{register_standard_events, EventBus};
        use std::sync::atomic::AtomicUsize;

        /// The Present statics are process-wide; serialize the tests of this module.
        static TEST_LOCK: Mutex<()> = Mutex::new(());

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

        fn fake_device(vtable: &mut [usize; 20], holder: &mut *mut usize) -> *mut std::ffi::c_void {
            let fake: PresentFn = fake_present;
            vtable[PRESENT_VTABLE_INDEX] = fake as usize;
            // The device object points at a variable holding the vtable pointer,
            // exactly like a COM object (`*(device) == vtable`).
            *holder = vtable.as_mut_ptr();
            holder as *mut _ as *mut std::ffi::c_void
        }

        #[test]
        fn hooks_the_present_slot_and_restores_it() {
            let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            // Synthetic vtable with the Present slot filled by `fake_present`.
            let mut vtable: [usize; 20] = [0; 20];
            let vtable_ptr = vtable.as_mut_ptr();
            let mut fake_device: *mut usize = vtable_ptr;
            let fake: PresentFn = fake_present;
            vtable[PRESENT_VTABLE_INDEX] = fake as usize;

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

            let mut hook = unsafe {
                PresentHook::install(&mut fake_device as *mut _ as *mut _, Arc::clone(&bus))
            }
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

        fn test_context() -> InstrumentationContext {
            let bus = Arc::new(EventBus::new(Default::default()));
            register_standard_events(&bus).unwrap();
            InstrumentationContext {
                bus,
                logger: Logger::default(),
            }
        }

        #[test]
        fn instrumentor_lifecycle_with_synthetic_device() {
            let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let mut vtable: [usize; 20] = [0; 20];
            let mut holder: *mut usize = std::ptr::null_mut();
            let device = fake_device(&mut vtable, &mut holder);
            let fake: PresentFn = fake_present;

            // Failure paths before the instrumentor is active.
            let err = PresentInstrumentor::provide_device(device, DeviceSource::CreatedByHost)
                .expect_err("providing a device without an active instrumentor must fail");
            assert!(err.message.contains("not active"), "{}", err.message);
            let err = PresentInstrumentor::revoke_device(0).expect_err("no device to revoke");
            assert!(err.message.contains("no device"), "{}", err.message);
            let idle = PresentInstrumentor::status();
            assert!(!idle.initialized && !idle.hooked && idle.device_generation.is_none());

            let mut instrumentor = PresentInstrumentor::new();
            let context = test_context();
            instrumentor.init(&context).expect("init without device");
            assert!(!PresentInstrumentor::is_hooked());
            let initialized = PresentInstrumentor::status();
            assert!(initialized.initialized, "bus registered by init");
            assert!(!initialized.device_available && !initialized.hooked);

            let err = PresentInstrumentor::provide_device(
                std::ptr::null_mut(),
                DeviceSource::CreatedByHost,
            )
            .expect_err("null device must fail");
            assert!(err.message.contains("null"), "{}", err.message);

            let generation =
                PresentInstrumentor::provide_device(device, DeviceSource::CreatedByHost)
                    .expect("device provided");
            assert_eq!(PresentInstrumentor::device_generation(), Some(generation));
            assert!(PresentInstrumentor::is_hooked());
            let active = PresentInstrumentor::status();
            assert!(active.initialized && active.device_available && active.hooked);
            assert_eq!(active.device_generation, Some(generation));
            let detour_fn: PresentFn = detour_present;
            assert_eq!(vtable[PRESENT_VTABLE_INDEX], detour_fn as usize);

            let err = PresentInstrumentor::provide_device(device, DeviceSource::CreatedByHost)
                .expect_err("double provide must fail");
            assert!(err.message.contains("already provided"), "{}", err.message);

            let err = PresentInstrumentor::revoke_device(generation + 1)
                .expect_err("wrong generation must fail");
            assert!(
                err.message.contains("generation mismatch"),
                "{}",
                err.message
            );

            // The detour increments the presentation metric.
            let before = presents_count();
            let present: PresentFn = unsafe { std::mem::transmute(vtable[PRESENT_VTABLE_INDEX]) };
            unsafe { present(device, std::ptr::null(), std::ptr::null(), 0, 0) };
            assert_eq!(presents_count(), before + 1);

            PresentInstrumentor::revoke_device(generation).expect("revoke");
            assert!(!PresentInstrumentor::is_hooked());
            assert_eq!(vtable[PRESENT_VTABLE_INDEX], fake as usize);
            assert_eq!(PresentInstrumentor::device_generation(), None);
            let revoked = PresentInstrumentor::status();
            assert!(revoked.initialized && !revoked.device_available && !revoked.hooked);

            // Reinstall with a fresh generation.
            let generation2 = PresentInstrumentor::provide_device(device, DeviceSource::HandedOver)
                .expect("reinstall");
            assert_ne!(generation, generation2);
            assert!(PresentInstrumentor::is_hooked());

            instrumentor.shutdown();
            assert!(!PresentInstrumentor::is_hooked());
            assert_eq!(vtable[PRESENT_VTABLE_INDEX], fake as usize);
        }
    }
}

#[cfg(windows)]
pub use imp::{presents_count, DeviceSource, PresentInstrumentor, PresentStatus, RenderStats};

#[cfg(not(windows))]
mod stub {
    use crate::error::{ErrorKind, ScriptError};
    use crate::instrumentation::{InstrumentationContext, Instrumentor};

    pub fn presents_count() -> u64 {
        0
    }

    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct RenderStats {
        pub presents: u64,
        pub failures: u64,
        pub device_lost: u64,
        pub total_nanos: u64,
        pub avg_nanos: u64,
        pub last_hresult: u32,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum DeviceSource {
        CreatedByHost,
        HandedOver,
    }

    #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
    pub struct PresentStatus {
        pub initialized: bool,
        pub device_available: bool,
        pub hooked: bool,
        pub presents_count: u64,
        pub device_generation: Option<u64>,
    }

    #[derive(Default)]
    pub struct PresentInstrumentor;

    impl PresentInstrumentor {
        pub fn new() -> Self {
            Self
        }

        pub fn render_stats() -> RenderStats {
            RenderStats::default()
        }

        pub fn provide_device(
            _device: *mut std::ffi::c_void,
            _source: DeviceSource,
        ) -> Result<u64, ScriptError> {
            Err(ScriptError::new(
                ErrorKind::Instrumentation,
                "Present instrumentation is only supported on Windows",
            ))
        }

        pub fn revoke_device(_generation: u64) -> Result<(), ScriptError> {
            Err(ScriptError::new(
                ErrorKind::Instrumentation,
                "Present instrumentation is only supported on Windows",
            ))
        }

        pub fn device_generation() -> Option<u64> {
            None
        }

        pub fn is_hooked() -> bool {
            false
        }

        pub fn status() -> PresentStatus {
            PresentStatus::default()
        }
    }

    impl Instrumentor for PresentInstrumentor {
        fn id(&self) -> &'static str {
            "present"
        }

        fn init(&mut self, _context: &InstrumentationContext) -> Result<(), ScriptError> {
            Err(ScriptError::new(
                ErrorKind::Instrumentation,
                "Present instrumentation is only supported on Windows",
            ))
        }

        fn shutdown(&mut self) {}
    }
}

#[cfg(not(windows))]
pub use stub::{presents_count, DeviceSource, PresentInstrumentor, PresentStatus, RenderStats};
