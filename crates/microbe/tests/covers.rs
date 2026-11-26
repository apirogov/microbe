//! The one mapping from a capability to what it answers for.
//!
//! **This exists because there were two of them and they disagreed.** A `match` in `policy` fed
//! the build-time check that an image declares what it imports, while each capability's own
//! `interfaces` fed the audit -- and nothing compared them, so `stdio` gated
//! `wasi:cli/{stdin,stdout,stderr}` on one side and a `wasi:cli/stdio` that no component can
//! import on the other. Both were green: the build check never consulted the display list, and
//! the display was never matched against a binary.
//!
//! What that cost, had it gone the other way: a capability whose real id was missing from the
//! build check makes every image importing it fail to build with its manifest correct, and one
//! with an id too many lets an image declare less than it imports.

use microbe::capability::Registry;

fn declared(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| (*s).to_string()).collect()
}

/// **Every capability's ids are real import ids**, matched against what a binary actually
/// carries. A label here would be a build check that never fires.
#[test]
fn a_declared_capability_covers_the_interfaces_a_guest_really_imports() {
    let r = Registry::default();
    for (cap, import) in [
        ("stdio", "wasi:cli/stdout@0.2.12"),
        ("stdio", "wasi:cli/stdin@0.2.12"),
        ("stdio", "wasi:cli/stderr@0.2.12"),
        ("args", "wasi:cli/environment@0.2.12"),
        ("env", "wasi:cli/environment@0.2.12"),
        ("fs", "wasi:filesystem/preopens@0.2.12"),
        ("files", "wasi:filesystem/preopens@0.2.12"),
        ("files", "wasi:filesystem/types@0.2.12"),
        ("wall-clock", "wasi:clocks/wall-clock@0.2.12"),
        ("monotonic-clock", "wasi:clocks/monotonic-clock@0.2.12"),
        ("random", "wasi:random/random@0.2.12"),
        ("spawn", "microbe:abi/spawn@0.1.0"),
    ] {
        assert!(r.covers(import, &declared(&[cap])), "{cap} does not cover {import}");
    }
}

/// And it covers nothing else, or a manifest could declare one capability and import another.
#[test]
fn a_declared_capability_covers_nothing_beyond_its_own() {
    let r = Registry::default();
    for (cap, import) in [
        ("stdio", "wasi:filesystem/types@0.2.12"),
        ("wall-clock", "wasi:clocks/monotonic-clock@0.2.12"),
        ("random", "wasi:cli/environment@0.2.12"),
        ("spawn", "wasi:sockets/tcp@0.2.12"),
    ] {
        assert!(!r.covers(import, &declared(&[cap])), "{cap} covers {import} and should not");
    }
    assert!(!r.covers("wasi:sockets/tcp@0.2.12", &declared(&["stdio", "env", "fs"])));
}

/// **Versions are compared loosely**, because a guest's version comes from whatever toolchain
/// built it and a manifest that tracked it would go stale on a compiler upgrade.
#[test]
fn a_version_suffix_does_not_decide_whether_an_import_is_covered() {
    let r = Registry::default();
    assert!(r.covers("wasi:cli/stdout", &declared(&["stdio"])), "unversioned");
    assert!(r.covers("wasi:cli/stdout@0.2.0", &declared(&["stdio"])), "an older version");
    assert!(r.covers("wasi:cli/stdout@9.9.9", &declared(&["stdio"])), "one from the future");
}

/// What confers nothing is covered by every manifest, including one that declares nothing:
/// importing these is what `std` does, not what a microbe asks for.
#[test]
fn the_ambient_interfaces_need_no_declaration() {
    let r = Registry::default();
    for import in [
        "wasi:io/streams@0.2.12",
        "wasi:cli/exit@0.2.12",
        "wasi:cli/terminal-stdout@0.2.12",
        // Always answered and conferring nothing -- a microbe that asks what it holds would
        // otherwise be unbuildable unless every manifest declared a capability nobody grants.
        "microbe:abi/introspect@0.1.0",
    ] {
        assert!(r.covers(import, &[]), "{import} should need no declaration");
    }
}

/// A capability an embedder added is covered too, which is the half the second list never had.
#[test]
fn a_capability_an_embedder_added_is_covered_like_a_built_in() {
    struct Telemetry;
    impl microbe::capability::Capability for Telemetry {
        fn name(&self) -> &'static str {
            "telemetry"
        }
        fn about(&self) -> &'static str {
            "a capability this binary did not ship with"
        }
        fn interfaces(&self) -> &'static [&'static str] {
            &["acme:obs/telemetry"]
        }
        fn requests(
            &self,
            _cx: &microbe::capability::Declared<'_>,
        ) -> Vec<microbe::capability::Cap> {
            Vec::new()
        }
    }

    let r = Registry::default().with(Telemetry);
    assert!(r.covers("acme:obs/telemetry@1.0.0", &declared(&["telemetry"])));
    assert!(!r.covers("acme:obs/telemetry@1.0.0", &declared(&["stdio"])));
    // And a registry without it does not cover it, so the check really is asking the registry.
    assert!(!Registry::default().covers("acme:obs/telemetry@1.0.0", &declared(&["telemetry"])));
}
