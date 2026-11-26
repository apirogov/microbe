//! Recurses until something stops it, reporting how deep it got.
//!
//! Two shapes, because they run out of two different things. `wide` frames carry an array, which
//! lives in the guest's own shadow stack inside linear memory. `deep` frames carry only scalars,
//! which live in registers and on the native stack the host bounds.
//!
//! The depth is written to stderr as it goes rather than returned, because the run does not
//! return: whatever got out before the trap is the measurement.

use std::hint::black_box;

fn wide(depth: u64) -> u64 {
    let mut frame = [0u64; 64];
    frame[0] = depth;
    let frame = black_box(frame);
    report(depth);
    frame[0].wrapping_add(wide(depth + 1))
}

fn deep(depth: u64, b: u64, c: u64, d: u64, e: u64, f: u64, g: u64, h: u64) -> u64 {
    report(depth);
    let r = deep(
        black_box(depth + 1),
        black_box(b),
        black_box(c),
        black_box(d),
        black_box(e),
        black_box(f),
        black_box(g),
        black_box(h),
    );
    r.wrapping_add(depth).wrapping_add(b).wrapping_add(c).wrapping_add(d)
}

fn report(depth: u64) {
    if depth.is_multiple_of(1000) {
        eprintln!("depth {depth}");
    }
}

fn main() {
    let which = std::env::args().nth(1).unwrap_or_else(|| "wide".into());
    let out = match which.as_str() {
        "deep" => deep(0, 1, 2, 3, 4, 5, 6, 7),
        _ => wide(0),
    };
    println!("{out}");
}
