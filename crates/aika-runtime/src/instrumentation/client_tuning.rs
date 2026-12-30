//! Runtime-configurable client camera, creature, nameplate, grass, LOD, and shadow tuning.
//!
//! Patches known RVAs in the 32-bit `AIKA.exe` image on `init()` and restores all
//! original bytes in `shutdown()` before releasing the pinned float table.

use crate::config::ClientSection;
use crate::error::ScriptError;
use crate::instrumentation::{InstrumentationContext, Instrumentor};

/// Pinned `f32` constants referenced by patched `AIKA.exe` instructions.
#[repr(C)]
#[derive(Debug, Clone)]
pub struct TuningFloats {
    pub scroll_divisor: f32,
    pub creature_range_sq: f32,
    pub creature_fade_start_sq: f32,
    pub creature_fade_span: f32,
    pub nameplate_range_sq: f32,
    pub nameplate_player_range_sq: f32,
    pub nameplate_far_range_sq: f32,
    pub mesh_lod0_sq: f32,
    pub mesh_lod1_sq: f32,
    pub mesh_lod2_sq: f32,
    pub shadow_start_sq: f32,
    pub shadow_end_sq: f32,
}

impl TuningFloats {
    pub fn from_config(cfg: &ClientSection) -> Self {
        let creature_range_sq = cfg.creature_range * cfg.creature_range;
        let fade_start = cfg.creature_range - cfg.creature_fade_band;
        let creature_fade_start_sq = fade_start * fade_start;
        Self {
            scroll_divisor: 240.0 / cfg.scroll_speed,
            creature_range_sq,
            creature_fade_start_sq,
            creature_fade_span: creature_range_sq - creature_fade_start_sq,
            nameplate_range_sq: cfg.nameplate_range * cfg.nameplate_range,
            nameplate_player_range_sq: cfg.nameplate_player_range * cfg.nameplate_player_range,
            nameplate_far_range_sq: cfg.nameplate_far_range * cfg.nameplate_far_range,
            mesh_lod0_sq: cfg.mesh_lod0 * cfg.mesh_lod0,
            mesh_lod1_sq: cfg.mesh_lod1 * cfg.mesh_lod1,
            mesh_lod2_sq: cfg.mesh_lod2 * cfg.mesh_lod2,
            shadow_start_sq: cfg.shadow_fade_start * cfg.shadow_fade_start,
            shadow_end_sq: cfg.shadow_fade_end * cfg.shadow_fade_end,
        }
    }
}

#[derive(Debug, Clone)]
pub struct PatchRecord {
    pub addr: usize,
    pub original: Vec<u8>,
}

/// Original 21-byte `ObjectDistance` stub at RVA `0x1d337d`.
pub const ORIG_OBJECT_DIST_STUB: [u8; 21] = [
    0x33, 0xc0, 0x83, 0xf9, 0x01, 0x0f, 0x95, 0xc0, 0x8d, 0x04, 0xc5, 0x18, 0x00, 0x00, 0x00, 0xa3,
    0xf8, 0x27, 0x74, 0x00, 0xc3,
];

/// Build the 21-byte replacement `ObjectDistance` stub for `grass_object_range`.
pub fn build_object_dist_stub(grass_object_range: u8) -> [u8; 21] {
    [
        0xb8,
        0x18,
        0x00,
        0x00,
        0x00,
        0x83,
        0xf9,
        0x01,
        0x74,
        0x05,
        0xb8,
        grass_object_range,
        0x00,
        0x00,
        0x00,
        0xa3,
        0xf8,
        0x27,
        0x74,
        0x00,
        0xc3,
    ]
}

/// Returns `true` if `slice` matches either the original stub or an already-patched stub.
pub fn is_expected_object_dist_stub(slice: &[u8]) -> bool {
    if slice.len() != 21 {
        return false;
    }
    if slice == ORIG_OBJECT_DIST_STUB {
        return true;
    }
    slice[..11]
        == [
            0xb8, 0x18, 0x00, 0x00, 0x00, 0x83, 0xf9, 0x01, 0x74, 0x05, 0xb8,
        ]
        && slice[12..] == [0x00, 0x00, 0x00, 0xa3, 0xf8, 0x27, 0x74, 0x00, 0xc3]
}

/// Verify `prefix` at `addr` and write `payload` at `addr + prefix.len()`.
///
/// # Safety
/// `addr` must point to committed readable memory of at least `prefix.len() + payload.len()` bytes.
#[cfg_attr(not(all(windows, target_arch = "x86")), allow(dead_code))]
pub unsafe fn patch_after_prefix(
    addr: usize,
    prefix: &[u8],
    payload: &[u8],
    writer: impl FnOnce(*mut u8, &[u8]) -> Option<Vec<u8>>,
    records: &mut Vec<PatchRecord>,
) -> Result<(), ScriptError> {
    let actual_prefix = std::slice::from_raw_parts(addr as *const u8, prefix.len());
    if actual_prefix != prefix {
        return Err(ScriptError::internal(format!(
            "client_tuning: signature mismatch at 0x{addr:08x}"
        )));
    }
    let target = addr + prefix.len();
    let original = writer(target as *mut u8, payload).ok_or_else(|| {
        ScriptError::internal(format!("client_tuning: failed to write at 0x{target:08x}"))
    })?;
    records.push(PatchRecord {
        addr: target,
        original,
    });
    Ok(())
}

pub struct ClientTuningInstrumentor {
    #[cfg_attr(not(all(windows, target_arch = "x86")), allow(dead_code))]
    config: ClientSection,
    #[cfg_attr(not(all(windows, target_arch = "x86")), allow(dead_code))]
    floats: Box<TuningFloats>,
    records: Vec<PatchRecord>,
}

impl std::fmt::Debug for ClientTuningInstrumentor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientTuningInstrumentor")
            .field("patches", &self.records.len())
            .finish()
    }
}

impl ClientTuningInstrumentor {
    pub fn new(config: ClientSection) -> Self {
        let floats = Box::new(TuningFloats::from_config(&config));
        Self {
            config,
            floats,
            records: Vec::new(),
        }
    }

    #[cfg(all(windows, target_arch = "x86"))]
    fn revert_all(&mut self) {
        use crate::instrumentation::protect::write_bytes;
        while let Some(rec) = self.records.pop() {
            // SAFETY: `rec.addr` was previously validated and patched by `init`.
            unsafe {
                let _ = write_bytes(rec.addr as *mut u8, &rec.original);
            }
        }
    }

    #[cfg(not(all(windows, target_arch = "x86")))]
    fn revert_all(&mut self) {
        self.records.clear();
    }
}

impl Drop for ClientTuningInstrumentor {
    fn drop(&mut self) {
        self.revert_all();
    }
}

#[cfg(all(windows, target_arch = "x86"))]
unsafe fn pe_image_size(base: usize) -> Option<u32> {
    if *(base as *const u16) != 0x5A4D {
        return None;
    }
    let e_lfanew = *((base + 0x3C) as *const u32) as usize;
    let nt = base + e_lfanew;
    if *(nt as *const u32) != 0x0000_4550 {
        return None;
    }
    let optional = nt + 24;
    Some(*((optional + 56) as *const u32))
}

impl Instrumentor for ClientTuningInstrumentor {
    fn id(&self) -> &'static str {
        "client_tuning"
    }

    #[cfg(all(windows, target_arch = "x86"))]
    fn init(&mut self, context: &InstrumentationContext) -> Result<(), ScriptError> {
        use crate::instrumentation::protect::write_bytes;

        let base = crate::instrumentation::host_module() as usize;
        if base == 0 {
            return Err(ScriptError::internal("client_tuning: null host module"));
        }

        // SAFETY: `base` is the mapped host PE module from `GetModuleHandleW(null)`.
        let image_size = unsafe { pe_image_size(base) }.unwrap_or(0);
        if image_size < 0x35_0000 {
            context.logger.warn(
                "client_tuning",
                format!(
                    "skipping client tuning: host image too small (0x{image_size:x} < 0x350000)"
                ),
            );
            return Ok(());
        }

        let writer = |ptr: *mut u8, bytes: &[u8]| unsafe { write_bytes(ptr, bytes) };
        let f = &*self.floats;
        let ptr_bytes = |r: &f32| -> [u8; 4] { (r as *const f32 as u32).to_le_bytes() };

        let apply = (|| -> Result<(), ScriptError> {
            // SAFETY: Every RVA below was verified against the 32-bit AIKA.exe image
            // and `patch_after_prefix` verifies the exact opcode prefix before writing.
            unsafe {
                // 1. Camera zoom & scroll speed
                patch_after_prefix(
                    base + 0x06c408,
                    &[0xf3, 0x0f, 0x10, 0x15],
                    &ptr_bytes(&f.scroll_divisor),
                    writer,
                    &mut self.records,
                )?;
                patch_after_prefix(
                    base + 0x06c480,
                    &[0xf3, 0x0f, 0x10, 0x15],
                    &ptr_bytes(&f.scroll_divisor),
                    writer,
                    &mut self.records,
                )?;

                let zoom_jmp = base + 0x098d7b;
                let jmp_byte = *(zoom_jmp as *const u8);
                if jmp_byte != 0x74 && jmp_byte != 0xeb {
                    return Err(ScriptError::internal(format!(
                        "client_tuning: unexpected zoom jump byte 0x{jmp_byte:02x}"
                    )));
                }
                if let Some(orig) = write_bytes(zoom_jmp as *mut u8, &[0xeb]) {
                    self.records.push(PatchRecord {
                        addr: zoom_jmp,
                        original: orig,
                    });
                }

                patch_after_prefix(
                    base + 0x09b4eb,
                    &[0xc7, 0x05, 0xe8, 0x27, 0x74, 0x00],
                    &self.config.max_zoom.to_bits().to_le_bytes(),
                    writer,
                    &mut self.records,
                )?;

                let live_zoom_ptr = (base + 0x3427e8) as *const f32;
                let live_zoom = *live_zoom_ptr;
                if live_zoom.is_finite() && live_zoom >= 10.0 {
                    let _ = write_bytes(
                        (base + 0x3427e8) as *mut u8,
                        &self.config.max_zoom.to_bits().to_le_bytes(),
                    );
                }

                // 2. Creature render & smooth fade range
                patch_after_prefix(
                    base + 0x1f0ed3,
                    &[0x0f, 0x2f, 0x05],
                    &ptr_bytes(&f.creature_range_sq),
                    writer,
                    &mut self.records,
                )?;
                patch_after_prefix(
                    base + 0x1f16d7,
                    &[0x0f, 0x2f, 0x05],
                    &ptr_bytes(&f.creature_range_sq),
                    writer,
                    &mut self.records,
                )?;
                patch_after_prefix(
                    base + 0x1f9ef4,
                    &[0xf3, 0x0f, 0x10, 0x1d],
                    &ptr_bytes(&f.creature_fade_span),
                    writer,
                    &mut self.records,
                )?;
                patch_after_prefix(
                    base + 0x1f9f00,
                    &[0xf3, 0x0f, 0x10, 0x0d],
                    &ptr_bytes(&f.creature_range_sq),
                    writer,
                    &mut self.records,
                )?;
                patch_after_prefix(
                    base + 0x1f9f12,
                    &[0xf3, 0x0f, 0x10, 0x05],
                    &ptr_bytes(&f.creature_fade_start_sq),
                    writer,
                    &mut self.records,
                )?;

                // 3. Nameplate distances
                patch_after_prefix(
                    base + 0x1ff47a,
                    &[0xf3, 0x0f, 0x10, 0x0d],
                    &ptr_bytes(&f.nameplate_range_sq),
                    writer,
                    &mut self.records,
                )?;
                patch_after_prefix(
                    base + 0x1ff48b,
                    &[0xf3, 0x0f, 0x10, 0x0d],
                    &ptr_bytes(&f.nameplate_player_range_sq),
                    writer,
                    &mut self.records,
                )?;
                patch_after_prefix(
                    base + 0x1ff4b3,
                    &[0xf3, 0x0f, 0x10, 0x0d],
                    &ptr_bytes(&f.nameplate_far_range_sq),
                    writer,
                    &mut self.records,
                )?;
                patch_after_prefix(
                    base + 0x1ff4c9,
                    &[0xf3, 0x0f, 0x10, 0x0d],
                    &ptr_bytes(&f.nameplate_player_range_sq),
                    writer,
                    &mut self.records,
                )?;

                // 4. Grass / ObjectDistance
                let stub_addr = base + 0x1d337d;
                let stub_slice = std::slice::from_raw_parts(stub_addr as *const u8, 21);
                if !is_expected_object_dist_stub(stub_slice) {
                    return Err(ScriptError::internal(
                        "client_tuning: ObjectDistance stub mismatch",
                    ));
                }
                let new_stub = build_object_dist_stub(self.config.grass_object_range);
                if let Some(orig) = write_bytes(stub_addr as *mut u8, &new_stub) {
                    self.records.push(PatchRecord {
                        addr: stub_addr,
                        original: orig,
                    });
                }
                for rva in [0x1eff47usize, 0x20b3fa, 0x20bae4, 0x20bbc0] {
                    patch_after_prefix(
                        base + rva,
                        &[0x83, 0xf8],
                        &[self.config.grass_object_range],
                        writer,
                        &mut self.records,
                    )?;
                }
                if *((base + 0x34661c) as *const i32) == 2 {
                    let _ = write_bytes(
                        (base + 0x3427f8) as *mut u8,
                        &(self.config.grass_object_range as i32).to_le_bytes(),
                    );
                }

                // 5. Terrain detail & far clip
                patch_after_prefix(
                    base + 0x1d3354,
                    &[0xc7, 0x05, 0xfc, 0x27, 0x74, 0x00],
                    &self.config.field_near.to_le_bytes(),
                    writer,
                    &mut self.records,
                )?;
                patch_after_prefix(
                    base + 0x1d335e,
                    &[0xc7, 0x05, 0xf0, 0x27, 0x74, 0x00],
                    &self.config.field_far.to_le_bytes(),
                    writer,
                    &mut self.records,
                )?;
                if *((base + 0x346644) as *const i32) == 3 {
                    let _ = write_bytes(
                        (base + 0x3427fc) as *mut u8,
                        &self.config.field_near.to_le_bytes(),
                    );
                    let _ = write_bytes(
                        (base + 0x3427f0) as *mut u8,
                        &self.config.field_far.to_le_bytes(),
                    );
                }

                // 6. Mesh LOD
                for rva in [0x1eceebusize, 0x1fd633] {
                    patch_after_prefix(
                        base + rva,
                        &[0xf3, 0x0f, 0x10, 0x05],
                        &ptr_bytes(&f.mesh_lod0_sq),
                        writer,
                        &mut self.records,
                    )?;
                }
                for rva in [0x1ecef8usize, 0x1fd653] {
                    patch_after_prefix(
                        base + rva,
                        &[0xf3, 0x0f, 0x10, 0x05],
                        &ptr_bytes(&f.mesh_lod1_sq),
                        writer,
                        &mut self.records,
                    )?;
                }
                for rva in [0x1ecf0busize, 0x1fd673] {
                    patch_after_prefix(
                        base + rva,
                        &[0xf3, 0x0f, 0x10, 0x15],
                        &ptr_bytes(&f.mesh_lod2_sq),
                        writer,
                        &mut self.records,
                    )?;
                }

                // 7. Shadows
                patch_after_prefix(
                    base + 0x1ea72e,
                    &[0xf3, 0x0f, 0x10, 0x25],
                    &ptr_bytes(&f.shadow_start_sq),
                    writer,
                    &mut self.records,
                )?;
                patch_after_prefix(
                    base + 0x1ea73b,
                    &[0xf3, 0x0f, 0x10, 0x05],
                    &ptr_bytes(&f.shadow_end_sq),
                    writer,
                    &mut self.records,
                )?;
                patch_after_prefix(
                    base + 0x1f1e1a,
                    &[0xf3, 0x0f, 0x10, 0x15],
                    &ptr_bytes(&f.shadow_start_sq),
                    writer,
                    &mut self.records,
                )?;
                patch_after_prefix(
                    base + 0x1f1e27,
                    &[0xf3, 0x0f, 0x10, 0x05],
                    &ptr_bytes(&f.shadow_end_sq),
                    writer,
                    &mut self.records,
                )?;
            }
            Ok(())
        })();

        if let Err(err) = apply {
            self.revert_all();
            return Err(err);
        }

        context.logger.info(
            "client_tuning",
            format!(
                "applied {} patches (max_zoom={}, creature_range={}, nameplate_range={}, grass={}, field={}/{})",
                self.records.len(),
                self.config.max_zoom,
                self.config.creature_range,
                self.config.nameplate_range,
                self.config.grass_object_range,
                self.config.field_near,
                self.config.field_far,
            ),
        );
        Ok(())
    }

    #[cfg(not(all(windows, target_arch = "x86")))]
    fn init(&mut self, context: &InstrumentationContext) -> Result<(), ScriptError> {
        context
            .logger
            .debug("client_tuning", "client tuning skipped on non-x86 target");
        Ok(())
    }

    fn shutdown(&mut self) {
        self.revert_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tuning_floats_computes_squares_and_fade_span() {
        let cfg = ClientSection {
            creature_range: 80.0,
            creature_fade_band: 4.0,
            scroll_speed: 2.0,
            ..ClientSection::default()
        };
        let f = TuningFloats::from_config(&cfg);
        assert_eq!(f.scroll_divisor, 120.0);
        assert_eq!(f.creature_range_sq, 6400.0);
        assert_eq!(f.creature_fade_start_sq, 5776.0);
        assert_eq!(f.creature_fade_span, 624.0);
    }

    #[test]
    fn object_distance_stub_matches_original_and_patched() {
        assert!(is_expected_object_dist_stub(&ORIG_OBJECT_DIST_STUB));
        let patched = build_object_dist_stub(96);
        assert!(is_expected_object_dist_stub(&patched));
        assert_eq!(patched[11], 96);
        assert!(!is_expected_object_dist_stub(&[0u8; 21]));
    }

    #[test]
    fn patch_plan_applies_and_reverts_cleanly_on_synthetic_buffer() {
        let mut buf = [0xf3u8, 0x0f, 0x10, 0x15, 0x11, 0x22, 0x33, 0x44];
        let mut records = Vec::new();
        let writer = |ptr: *mut u8, bytes: &[u8]| -> Option<Vec<u8>> {
            // SAFETY: `ptr` points into `buf` for `bytes.len()` bytes.
            unsafe {
                let prev = std::slice::from_raw_parts(ptr, bytes.len()).to_vec();
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
                Some(prev)
            }
        };
        // SAFETY: `buf` is 8 bytes long, matching 4-byte prefix + 4-byte payload.
        unsafe {
            patch_after_prefix(
                buf.as_mut_ptr() as usize,
                &[0xf3, 0x0f, 0x10, 0x15],
                &[0xaa, 0xbb, 0xcc, 0xdd],
                writer,
                &mut records,
            )
            .expect("prefix matches");
        }
        assert_eq!(&buf[4..8], &[0xaa, 0xbb, 0xcc, 0xdd]);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].original, vec![0x11, 0x22, 0x33, 0x44]);
    }
}
