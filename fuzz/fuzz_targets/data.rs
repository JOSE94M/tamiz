#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    tamiz::fuzz_parse("json", data);
    tamiz::fuzz_parse("csv", data);
});
