//! cargo-fuzz target for patch-rs (darkcomb #121, #136).
//!
//! Each input is one raw patch file, the same bytes the C AFL fuzzer feeds
//! GNU patch on stdin, so the corpus is shared with `targets/patch/corpus/`
//! in the private corpus repo and #119's loader reads these inputs as they are.
//!
//! The target calls patch-rs in process: it parses the input, then locates and
//! applies every hunk against the originals the C fuzzer stages
//! (`containers/gnu-patch-seeds/orig` in darkcomb), in memory. A Rust panic
//! is a crash. Built and run with nightly Rust only; patch-rs itself stays on
//! stable.
//!
//! Differential oracle (darkcomb #136): after the in-memory pass, the same
//! input runs through GNU patch 2.8.1 and through patch-rs with the C
//! fuzzer's `--dry-run -p0` staging. A new disagreement aborts, which
//! libFuzzer saves as a crash; known divergences do not. See `oracle.rs`.

#![no_main]

use libfuzzer_sys::fuzz_target;
use patch::apply::{apply_hunk, locate_hunk, spew_rest, split_file};
use patch::diff::parse_patch;

mod oracle;

/// The originals staged beside the C fuzzer's stdin, embedded at build time.
const ORIGINALS: [&[u8]; 3] = [
    include_bytes!("seeds/note.txt"),
    include_bytes!("seeds/tale.txt"),
    include_bytes!("seeds/verse.txt"),
];

/// Highest fuzz factor tried per hunk, as GNU patch's default `-F` allows.
const MAX_FUZZ: i64 = 2;

fn apply_to(hunks: &[patch::diff::Hunk], original: &[u8]) {
    let lines = split_file(original);
    let mut output = Vec::new();
    let mut frozen = 0i64;
    let mut in_offset = 0i64;
    for hunk in hunks {
        let mut found = None;
        for fuzz in 0..=MAX_FUZZ {
            if let Some(at) = locate_hunk(hunk, &lines, fuzz, &mut in_offset, frozen, false) {
                found = Some(at);
                break;
            }
        }
        if let Some(at) = found {
            let _ = apply_hunk(hunk, &lines, at, &mut output, &mut frozen, None);
        }
    }
    spew_rest(&lines, &mut output, &mut frozen);
    std::hint::black_box(&output);
}

fuzz_target!(|data: &[u8]| {
    if let Ok(parsed) = parse_patch(data) {
        for file in &parsed.files {
            if file.hunks.is_empty() {
                continue;
            }
            for original in ORIGINALS {
                apply_to(&file.hunks, original);
            }
            // The patch text itself as an original reaches other locate paths.
            apply_to(&file.hunks, data);
        }
    }
    oracle::check(data);
});
