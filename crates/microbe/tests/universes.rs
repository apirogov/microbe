//! D60: a narrowing field's universe is read out of the launch, never written into the host.
//!
//! The rule is what makes *absence is top* safe in one sentence rather than a convention per
//! capability. A grant naming a capability and narrowing nothing reaches that field's top, so if
//! top is a constant in this binary the operator is handed something they never chose -- and the
//! only thing left to stop them is the capability author's discipline. `fs` is where that went
//! wrong: its universe was the filesystem root, so a restriction silent on `write` meant write
//! over the whole machine, held back by a comment saying both fields must always be written out.
//!
//! **A launch that was handed nothing is the control.** Every universe a declaration builds out of
//! the launch is empty there, so its top is its bottom, and a grant that narrows nothing reaches
//! nothing. A universe built from a constant is the one thing that survives an empty launch, which
//! is what the test below is looking for.

use microbe::Registry;
use microbe::capability::Declared;
use microbe::process::ProcessRequest;

/// Every field of every capability this host brokers declares an **empty** universe when the
/// launch offered nothing.
///
/// A capability that fails this has written its own top, and the grant text `--grant <it>` now
/// confers that top to anyone who writes it -- against a launch that handed over nothing at all.
#[test]
fn an_empty_launch_declares_empty_universes() {
    let run = ProcessRequest::default();
    let cx = Declared { run: &run };
    let registry = Registry::default();

    let mut checked = 0;
    for name in registry.names() {
        let cap = registry.get(name).expect("a name the registry just listed");
        let decl = cap.declare(&cx).expect("declaring against an empty launch");
        for (field, universe) in &decl.fields {
            assert_eq!(
                universe.top(),
                universe.bottom(),
                "{name}.{field}: top is not bottom against a launch that offered nothing, so \
                 this universe is a constant in the host and not a thing the operator chose \
                 (D60). What `--grant {name}` confers is then written here rather than passed in."
            );
            checked += 1;
        }
    }
    assert!(checked > 0, "no capability declared a field, so this proved nothing");
}

/// The same capabilities declare a **non-empty** universe once the launch hands something over,
/// which is what keeps the test above from passing on a declaration that returns nothing at all.
#[test]
fn a_launch_that_offers_something_declares_a_universe_holding_it() {
    let dir = tempfile::tempdir().expect("a temporary directory");
    let host = dir.path().to_string_lossy().into_owned();

    let mut run = ProcessRequest::default();
    microbe::Registry::default()
        .get("fs")
        .expect("fs is brokered")
        .offer(&[format!("{host}:rw")], &mut run.offers)
        .expect("offering the directory");

    let cx = Declared { run: &run };
    let decl = Registry::default().get("fs").expect("fs is brokered").declare(&cx).expect("fs");
    for (field, universe) in &decl.fields {
        assert_ne!(universe.top(), universe.bottom(), "fs.{field} after a mount was offered");
    }
}
