//! Generic Import Address Table hooking.
//!
//! Patches one entry of a module's IAT (by function name or ordinal) and can
//! restore it exactly. This is the mechanism the network instrumentation will
//! use against the game's `WSOCK32` thunks; it is validated here against the
//! test executable's own imports, no game required.

use windows_sys::Win32::Foundation::HMODULE;

/// One patched IAT slot. Restores the original pointer on `uninstall`/drop.
#[derive(Debug)]
pub struct ImportHook {
    slot: *mut usize,
    original: usize,
}

unsafe impl Send for ImportHook {}

struct PeView {
    base: usize,
}

impl PeView {
    /// # Safety
    /// `base` must point at a mapped PE image.
    unsafe fn new(base: usize) -> Option<Self> {
        let dos_magic = *(base as *const u16);
        if dos_magic != 0x5A4D {
            return None;
        }
        Some(Self { base })
    }

    unsafe fn e_lfanew(&self) -> u32 {
        *((self.base + 0x3C) as *const u32)
    }

    unsafe fn nt_headers(&self) -> usize {
        self.base + self.e_lfanew() as usize
    }

    unsafe fn is_pe32_plus(&self) -> bool {
        let optional = self.nt_headers() + 24;
        *(optional as *const u16) == 0x20B
    }

    unsafe fn import_directory(&self) -> (u32, u32) {
        let optional = self.nt_headers() + 24;
        let magic = *(optional as *const u16);
        let data_dirs = if magic == 0x20B {
            optional + 112
        } else {
            optional + 96
        };
        let rva = *((data_dirs + 8) as *const u32);
        let size = *((data_dirs + 12) as *const u32);
        (rva, size)
    }
}

#[repr(C)]
struct ImportDescriptor {
    original_first_thunk: u32, // union with Characteristics
    timestamp: u32,
    forwarder_chain: u32,
    name: u32,
    first_thunk: u32,
}

fn read_cstr(base: usize, offset: usize) -> String {
    let mut bytes = Vec::new();
    let mut index = 0usize;
    loop {
        let byte = unsafe { *((base + offset + index) as *const u8) };
        if byte == 0 {
            break;
        }
        bytes.push(byte);
        index += 1;
    }
    String::from_utf8_lossy(&bytes).to_string()
}

impl ImportHook {
    /// Patch `library!function` in the IAT of `module`.
    ///
    /// # Safety
    /// `module` must be a valid loaded module handle, `detour` a valid
    /// function with the exact signature of the imported function.
    pub unsafe fn install(
        module: HMODULE,
        library: &str,
        function: &str,
        detour: usize,
    ) -> Option<Self> {
        Self::install_inner(module, library, Some(function), None, detour, None)
    }

    /// Like [Self::install], but publishes the original pointer into `original_sink` **before** the IAT is patched, so a detour running on another thread never sees a null original.
    ///
    /// # Safety
    /// Same requirements as [Self::install].
    pub unsafe fn install_with_original(
        module: HMODULE,
        library: &str,
        function: &str,
        detour: usize,
        original_sink: &std::sync::atomic::AtomicUsize,
    ) -> Option<Self> {
        Self::install_inner(
            module,
            library,
            Some(function),
            None,
            detour,
            Some(original_sink),
        )
    }

    /// Patch by export ordinal (WSOCK32 imports are ordinal-only).
    ///
    /// # Safety
    /// Same requirements as [`Self::install`].
    pub unsafe fn install_ordinal(
        module: HMODULE,
        library: &str,
        ordinal: u16,
        detour: usize,
    ) -> Option<Self> {
        Self::install_inner(module, library, None, Some(ordinal), detour, None)
    }

    /// Like [`Self::install_ordinal`], publishing the original pointer into
    /// `original_sink` **before** the IAT is patched.
    ///
    /// # Safety
    /// Same requirements as [`Self::install`].
    pub unsafe fn install_ordinal_with_original(
        module: HMODULE,
        library: &str,
        ordinal: u16,
        detour: usize,
        original_sink: &std::sync::atomic::AtomicUsize,
    ) -> Option<Self> {
        Self::install_inner(
            module,
            library,
            None,
            Some(ordinal),
            detour,
            Some(original_sink),
        )
    }
    unsafe fn install_inner(
        module: HMODULE,
        library: &str,
        function: Option<&str>,
        ordinal: Option<u16>,
        detour: usize,
        original_sink: Option<&std::sync::atomic::AtomicUsize>,
    ) -> Option<Self> {
        let view = PeView::new(module as usize)?;
        let (import_rva, import_size) = view.import_directory();
        if import_rva == 0 || import_size == 0 {
            return None;
        }
        // The module is mapped: RVAs are direct offsets from the image base.
        let descriptors = import_rva as usize;
        let pe32_plus = view.is_pe32_plus();
        let mut index = 0usize;
        loop {
            let descriptor =
                &*((view.base + descriptors + index * std::mem::size_of::<ImportDescriptor>())
                    as *const ImportDescriptor);
            if descriptor.name == 0 {
                return None;
            }
            let library_name = read_cstr(view.base, descriptor.name as usize);
            if library_name.eq_ignore_ascii_case(library) {
                // Walk thunks: the lookup table (OFT) names the imports; the
                // IAT (FT) holds the addresses to patch.
                let lookup_rva = if descriptor.original_first_thunk != 0 {
                    descriptor.original_first_thunk
                } else {
                    descriptor.first_thunk
                };
                let entry_size = if pe32_plus { 8u32 } else { 4u32 };
                let ordinal_flag: u64 = if pe32_plus {
                    0x8000_0000_0000_0000
                } else {
                    0x8000_0000
                };
                let name_mask: u64 = !ordinal_flag;
                let mut i = 0u32;
                loop {
                    let lookup = (lookup_rva + i * entry_size) as usize;
                    let value: u64 = if pe32_plus {
                        *((view.base + lookup) as *const u64)
                    } else {
                        *((view.base + lookup) as *const u32) as u64
                    };
                    if value == 0 {
                        return None;
                    }
                    let matched = if (value & ordinal_flag) != 0 {
                        ordinal == Some((value & 0xFFFF) as u16)
                    } else {
                        match function {
                            Some(function) => {
                                let name_off = (value & name_mask) as usize;
                                let name = read_cstr(view.base, name_off + 2);
                                name.eq_ignore_ascii_case(function)
                            }
                            None => false,
                        }
                    };
                    if matched {
                        let slot_offset = (descriptor.first_thunk + i * entry_size) as usize;
                        let slot = (view.base + slot_offset) as *mut usize;
                        // The original must be published BEFORE patching:
                        // another thread can call through the IAT as soon as
                        // the slot points to the detour.
                        let original = *slot;
                        if let Some(sink) = original_sink {
                            sink.store(original, std::sync::atomic::Ordering::SeqCst);
                        }
                        let patched = super::protect::write_pointer(slot, detour)?;
                        debug_assert_eq!(patched, original);
                        return Some(Self {
                            slot,
                            original: patched,
                        });
                    }
                    i += 1;
                }
            }
            index += 1;
        }
    }

    /// Address that was in the IAT before patching.
    pub fn original(&self) -> usize {
        self.original
    }

    /// Current pointer stored in the patched IAT slot (diagnostics).
    pub fn slot_value(&self) -> usize {
        unsafe { *self.slot }
    }

    /// Restore the IAT entry.
    pub fn uninstall(&mut self) {
        if !self.slot.is_null() {
            unsafe {
                super::protect::write_pointer(self.slot, self.original);
            }
        }
    }
}

impl Drop for ImportHook {
    fn drop(&mut self) {
        self.uninstall();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;

    static REAL_GET_PID: AtomicUsize = AtomicUsize::new(0);
    static DETOUR_HITS: AtomicUsize = AtomicUsize::new(0);

    unsafe extern "system" fn get_pid_detour() -> u32 {
        DETOUR_HITS.fetch_add(1, Ordering::SeqCst);
        let original: unsafe extern "system" fn() -> u32 =
            std::mem::transmute(REAL_GET_PID.load(Ordering::SeqCst));
        original()
    }
    #[test]
    fn hooks_and_restores_a_real_import() {
        let expected_pid = std::process::id();
        let module = unsafe { GetModuleHandleW(std::ptr::null()) };
        let detour_fn: unsafe extern "system" fn() -> u32 = get_pid_detour;
        let detour = detour_fn as usize;
        let mut hook = unsafe {
            ImportHook::install_with_original(
                module,
                "kernel32.dll",
                "GetCurrentProcessId",
                detour,
                &REAL_GET_PID,
            )
        }
        .expect("GetCurrentProcessId is imported by the test executable");

        // The matched slot must be the real import, patched to our detour.
        assert_eq!(hook.slot_value(), detour);
        assert_eq!(hook.original(), REAL_GET_PID.load(Ordering::SeqCst));

        // Invoking the patched pointer executes the detour, which forwards to
        // the original implementation. (std::process::id also goes through the
        // patched slot, so only a lower bound is asserted.)
        let patched: unsafe extern "system" fn() -> u32 =
            unsafe { std::mem::transmute(hook.slot_value()) };
        let pid = unsafe { patched() };
        assert_eq!(pid, expected_pid);
        let hits_hooked = DETOUR_HITS.load(Ordering::SeqCst);
        assert!(hits_hooked >= 1, "detour must observe the call");

        hook.uninstall();
        assert_eq!(hook.slot_value(), hook.original(), "IAT restored");
        let restored: unsafe extern "system" fn() -> u32 =
            unsafe { std::mem::transmute(hook.slot_value()) };
        let pid = unsafe { restored() };
        assert_eq!(pid, expected_pid);
        assert_eq!(
            DETOUR_HITS.load(Ordering::SeqCst),
            hits_hooked,
            "no detour after restore"
        );
    }

    #[test]
    fn missing_import_returns_none() {
        let module = unsafe { GetModuleHandleW(std::ptr::null()) };
        let hook = unsafe {
            ImportHook::install(module, "kernel32.dll", "DefinitelyNotARealFunction", 0x1000)
        };
        assert!(hook.is_none());
    }
}
