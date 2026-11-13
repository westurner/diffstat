#![no_main]

use diffstat::{Format, format, parse};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let patch = String::from_utf8_lossy(data);
    let files = parse(&patch);
    let table = format(&files, Format::Table);
    let stat = format(&files, Format::Stat);

    assert!(table.ends_with('\n'));
    assert!(stat.ends_with('\n'));
});