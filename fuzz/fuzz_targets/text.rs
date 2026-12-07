#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    tamiz::fuzz_parse("txt", data);
    tamiz::fuzz_parse("md", data);
});
