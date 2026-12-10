#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    tamiz::fuzz_parse("xlsx", data);
    tamiz::fuzz_parse("xls", data);
    tamiz::fuzz_parse("ods", data);
});
