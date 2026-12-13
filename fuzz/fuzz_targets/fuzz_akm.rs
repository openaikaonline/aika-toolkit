#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = aika_formats::map::parse_akm(data);
    let _ = aika_formats::map::parse_hgt(data);
    let _ = aika_formats::map::parse_att(data);
    let _ = aika_formats::map::parse_clr(data);
});
