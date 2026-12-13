#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    use aika_formats::table::{ChecksumKind, CipherKind};
    let _ = aika_formats::table::unwrap_table_container(
        data,
        12,
        464,
        CipherKind::BinKey1,
        ChecksumKind::Sum32,
        0,
    );
    let _ = aika_formats::table::unwrap_table_container(
        data,
        0,
        72,
        CipherKind::BinKey1,
        ChecksumKind::Sum32,
        0,
    );
});
