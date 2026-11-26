//! Which function a bare `microbe run` drives.
//!
//! A microbe is one typed function, so running one is a matter of saying *which*. Four things
//! can say it, and they are tried in order of how specific they are:
//!
//! 1. **The caller**, with `--entry`. Nothing overrides a name said out loud.
//! 2. **The manifest's `entry`**, the image's own default -- a container's `ENTRYPOINT`. It is
//!    written when the image is packed rather than when it is compiled, so it can name a
//!    function the binary does not export; it is checked against the real exports here, because
//!    [the binary is the source of truth and the manifest is checked against
//!    it](crate::image).
//! 3. **The conventional name**: an export called `main`, or `wasi:cli/run`'s `run`, which is
//!    what the platform calls `main` for a command. Ours wins where an image has both.
//! 4. **The only export there is**, where an image exports exactly one function.
//!
//! Falling off the end is a refusal that lists what the image does export. Never the first of
//! several: a silent pick among equals is how the wrong function gets run for a week before
//! anyone notices.
//!
//! What it does *not* consult is which interfaces the image exports. `wasi:cli/run` is reached
//! here because `run` is the conventional name, not because a program is a kind of thing; what
//! happens once it is reached is decided by its signature, in [`crate::shape`].

use wasmtime::Result;
use wasmtime::error::bail;

use crate::compute::Entry;
use crate::engine::Runtime;
use crate::image::Image;
use crate::reflect::ExportedFunc;

/// The conventional name for an entry point, ours first.
const CONVENTIONAL: [(Option<&str>, &str); 2] = [(None, "main"), (Some("wasi:cli/run"), "run")];

/// Picks the entry point to drive, by the four layers above.
///
/// `asked` is the caller's `--entry`, if there was one. The returned entry is always one the
/// image really exports.
pub fn resolve(
    rt: &Runtime,
    image: &Image,
    manifest: Option<&crate::manifest::Manifest>,
    asked: Option<&str>,
) -> Result<Entry> {
    let offered = rt.exported_funcs(image);

    if let Some(spec) = asked {
        return held_to(&offered, spec, "--entry");
    }
    if let Some(spec) = manifest.and_then(|m| m.microbe.entry.as_deref()) {
        return held_to(&offered, spec, "this image's manifest");
    }
    for (interface, func) in CONVENTIONAL {
        if let Some(f) = offered.iter().find(|f| named(f, interface, func)) {
            return Ok(Entry::new(f.interface.clone(), f.name.clone()));
        }
    }
    match offered.as_slice() {
        [only] => Ok(Entry::new(only.interface.clone(), only.name.clone())),
        [] => bail!("this image exports no function, so there is nothing to run"),
        _ => bail!(
            "this image exports {} functions and names no default, so which one to run has to \
             be said. Pass `--entry`, or give the image a manifest with an `entry`, or export \
             one called `main`. It exports:\n{}",
            offered.len(),
            listing(&offered)
        ),
    }
}

/// An entry a caller or a manifest named, checked against what the image really exports.
fn held_to(offered: &[ExportedFunc], spec: &str, whose: &str) -> Result<Entry> {
    let entry = Entry::parse(spec)?;
    if offered.iter().any(|f| matches(f, &entry)) {
        return Ok(entry);
    }
    bail!(
        "{whose} names {spec}, which this image does not export. It exports:\n{}",
        listing(offered)
    )
}

/// Whether an export is the one an entry names, treating `@version` as optional.
fn matches(f: &ExportedFunc, entry: &Entry) -> bool {
    named(f, entry.interface(), entry.func())
}

fn named(f: &ExportedFunc, interface: Option<&str>, func: &str) -> bool {
    f.name == func
        && match (f.interface.as_deref(), interface) {
            (None, None) => true,
            (Some(theirs), Some(ours)) => crate::reflect::version_tolerant_eq(theirs, ours),
            _ => false,
        }
}

/// What an image exports, one per line, as a refusal has to say it.
fn listing(offered: &[ExportedFunc]) -> String {
    offered
        .iter()
        .map(|f| {
            let name = match &f.interface {
                Some(i) => format!("{i}#{}", f.name),
                None => f.name.clone(),
            };
            format!("  {}", f.signature.render(&name))
        })
        .collect::<Vec<_>>()
        .join("\n")
}
