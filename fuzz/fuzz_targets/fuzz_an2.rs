#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = aika_formats::an2::parse_an2(data);
    let _ = aika_formats::an2::parse_an2_chunk_summary(data);
});
