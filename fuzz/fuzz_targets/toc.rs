//! The TOC parser on arbitrary bytes: `cargo +nightly fuzz run toc` (from the repository root).
//! It must return errors, never panic.
#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let _ = vicerpf_core::rpf::parse_plain(data);
});
