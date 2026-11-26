//! Building the test fixtures: real components, compiled by the real toolchain.
//!
//! Shared by every test crate that needs an image to run, so there is one definition of where a
//! fixture comes from and what it is called.
//!
//! There are no mocks of the runtime here on purpose. A stand-in that differs in type from a
//! genuine `wasm32-wasip2` component would hide exactly the mismatches this crate exists to
//! catch, so every test drives a component that plain `cargo build` produced.

use std::path::PathBuf;
use std::process::Command;

/// Builds a fixture crate for `wasm32-wasip2` and returns the component path.
///
/// Cargo takes its own lock, so concurrent tests calling this serialize safely, and a cached
/// build costs a fraction of a second.
pub fn fixture(name: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let manifest = root.join("fixtures/Cargo.toml");
    let package = format!("microbe-fixture-{name}");

    let status = Command::new(env!("CARGO"))
        .args(["build", "--release", "--target", "wasm32-wasip2"])
        .arg("--manifest-path")
        .arg(&manifest)
        .args(["-p", &package])
        .status()
        .expect("running cargo for the fixture build");
    assert!(status.success(), "building fixture {name}");

    // A `bin` fixture keeps the package name; a `cdylib` one gets the crate name, with
    // underscores. Both are legitimate microbes, so accept either spelling.
    let dir = root.join("fixtures/target/wasm32-wasip2/release");
    let candidates = [
        dir.join(format!("{package}.wasm")),
        dir.join(format!("{}.wasm", package.replace('-', "_"))),
    ];
    candidates.into_iter().find(|p| p.is_file()).unwrap_or_else(|| {
        panic!("fixture {name} was built but no .wasm found in {}", dir.display())
    })
}
