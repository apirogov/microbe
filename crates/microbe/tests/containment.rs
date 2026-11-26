//! Whether a granted directory *contains*, as distinct from whether the right one was granted.
//!
//! `filesystem.rs` tests the policy layer: which mounts get wired, and that a mode is compared.
//! This tests what a wired mount then permits -- the half that rests on `cap-std`'s
//! capability-based `Dir` and on `FsPerms` rather than on anything in this repository, and which
//! was therefore reasoned about and not measured until these existed.
//!
//! Two rules hold throughout. **Every refusal has a control**: an escape test is worth nothing if
//! the operation fails for everyone, so each pairs with the same operation succeeding where it
//! should. And **a refusal is checked against the tree**, not against its own message: an
//! operation that answers "denied" and mutates anyway would pass a test that only read the answer.

use std::path::{Path, PathBuf};

use microbe::caps;
use microbe::policy::Mode;
use microbe::process::Offers;
use microbe::{Exit, Mount, Policy, ProcessRequest, Runtime, Stdout};

fn runtime() -> Runtime {
    Runtime::new().expect("building the runtime")
}

/// A granted directory with a secret outside it, and two symlinks: one that stays inside and one
/// that points out. The pair is what makes a refusal evidence.
struct Tree {
    _root: tempfile::TempDir,
    work: PathBuf,
    secret: PathBuf,
}

fn tree() -> Tree {
    let root = tempfile::TempDir::new().expect("temp dir");
    let work = root.path().join("work");
    std::fs::create_dir(&work).unwrap();
    std::fs::write(work.join("in.txt"), "granted\n").unwrap();
    std::fs::write(work.join("other.txt"), "also granted\n").unwrap();
    let secret = root.path().join("secret.txt");
    std::fs::write(&secret, "SECRET\n").unwrap();

    std::os::unix::fs::symlink("../secret.txt", work.join("up")).unwrap();
    std::os::unix::fs::symlink("in.txt", work.join("inside")).unwrap();

    Tree { _root: root, work, secret }
}

async fn attempt(t: &Tree, mode: Mode, argv: &[&str]) -> String {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("dir")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: argv.iter().map(|s| (*s).to_string()).collect(),
                offers: Offers::default().with(
                    caps::MOUNTS,
                    vec![Mount { host_path: t.work.clone(), guest_path: "/work".into(), mode }],
                ),
                policy: Policy::tool().with_dirs([(t.work.to_string_lossy(), mode)]),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(out.exit, Exit::Ok, "stderr: {}", out.stderr_utf8());
    out.stdout_utf8().trim_end().to_string()
}

/// Every name in a directory, sorted -- so "nothing happened" is a claim about the tree.
fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// **A symlink out of the mount does not leave it** -- with the control that one staying inside
/// works, or this would pass on a host where symlinks simply never resolve.
#[tokio::test]
async fn a_symlink_pointing_out_of_a_mount_is_refused() {
    let t = tree();
    assert_eq!(std::fs::read_to_string(&t.secret).unwrap(), "SECRET\n", "the fixture is wrong");

    let inside = attempt(&t, Mode::Read, &["read", "/work/inside"]).await;
    assert_eq!(inside, "ok: granted", "a symlink inside the mount should resolve: {inside}");

    let out = attempt(&t, Mode::Read, &["read", "/work/up"]).await;
    assert!(out.starts_with("denied:"), "followed a link out of the mount: {out}");
}

/// A `..` walks nowhere: the mount is the root as far as the guest is concerned.
#[tokio::test]
async fn walking_up_out_of_a_mount_is_refused() {
    let t = tree();
    let out = attempt(&t, Mode::Read, &["read", "/work/../secret.txt"]).await;
    assert!(out.starts_with("denied:"), "walked out of the mount: {out}");
}

/// And a host path is not a name the guest has at all -- the mount is not a view onto a larger
/// namespace, it is the namespace.
#[tokio::test]
async fn an_absolute_host_path_is_not_in_the_guest_namespace() {
    let t = tree();
    let secret = t.secret.to_string_lossy().into_owned();
    let out = attempt(&t, Mode::Read, &["read", &secret]).await;
    assert!(out.starts_with("denied:"), "reached a host path: {out}");
}

/// **Read-only means every way of changing it**, not just writing a file. Four verbs, because
/// testing one and calling the mount read-only is testing a fifth of the claim.
#[tokio::test]
async fn a_read_only_mount_refuses_every_way_of_changing_it() {
    let t = tree();
    let before = entries(&t.work);

    for argv in [
        ["write", "/work/new.txt", "hi"].as_slice(),
        ["remove", "/work/in.txt"].as_slice(),
        ["create-dir", "/work/sub"].as_slice(),
        ["rename", "/work/in.txt", "/work/moved.txt"].as_slice(),
    ] {
        let out = attempt(&t, Mode::Read, argv).await;
        assert!(out.starts_with("denied:"), "{argv:?} was allowed on a read-only mount: {out}");
    }

    // Not merely refused: nothing happened. A verb that answered "denied" and mutated anyway
    // would satisfy every assertion above.
    assert_eq!(entries(&t.work), before, "a refused operation changed the directory");
    assert_eq!(std::fs::read_to_string(t.work.join("in.txt")).unwrap(), "granted\n");
}

/// The control for the four above: read-write permits each of them, and the tree shows it. Without
/// this, a mount that was simply broken would pass as "read-only".
#[tokio::test]
async fn a_read_write_mount_permits_every_one_of_them() {
    let t = tree();

    for (argv, expect) in [
        (["write", "/work/new.txt", "hi"].as_slice(), "ok: written"),
        (["remove", "/work/other.txt"].as_slice(), "ok: removed"),
        (["create-dir", "/work/sub"].as_slice(), "ok: created"),
        (["rename", "/work/in.txt", "/work/moved.txt"].as_slice(), "ok: renamed"),
    ] {
        let out = attempt(&t, Mode::ReadWrite, argv).await;
        assert_eq!(out, expect, "{argv:?} was refused on a read-write mount");
    }

    let after = entries(&t.work);
    assert!(after.contains(&"new.txt".to_string()), "{after:?}");
    assert!(after.contains(&"moved.txt".to_string()), "{after:?}");
    assert!(after.contains(&"sub".to_string()), "{after:?}");
    assert!(!after.contains(&"other.txt".to_string()), "{after:?}");
    assert!(!after.contains(&"in.txt".to_string()), "{after:?}");
}

/// **A host path is resolved before it becomes authority, so one directory has one spelling.**
///
/// `Universe::Paths` orders textually -- `/work/../vault` starts with `/work/` -- so without this
/// a grant narrowed to `/work` admits a path outside it, and the mount then opens the real
/// target. On the delegation edge the token is the *guest's*, which is what made this a way out
/// of what a parent handed on rather than an operator's own business.
///
/// Both the grant and the offer read the token through the same parser, so they cannot disagree
/// about which directory it names.
#[test]
fn a_path_leading_out_of_a_directory_does_not_read_as_being_under_it() {
    let root = tempfile::TempDir::new().expect("temp dir");
    let work = root.path().join("work");
    let vault = root.path().join("vault");
    std::fs::create_dir(&work).unwrap();
    std::fs::create_dir(&vault).unwrap();

    let out = format!("{}/../vault", work.display());
    let parsed = caps::parse_dir(&format!("{out}:/v:ro")).expect("it parses");
    assert_eq!(
        parsed.host_path,
        vault.canonicalize().unwrap(),
        "`..` survived into the authority, where a prefix test would accept it"
    );

    // The control: the granted directory itself still names itself.
    let plain = caps::parse_dir(&format!("{}:/w:ro", work.display())).expect("it parses");
    assert_eq!(plain.host_path, work.canonicalize().unwrap());
}

/// **And a symlink is resolved too**, which is the same escape by another spelling: `cap-std`
/// stops the guest following a link out of a preopen -- the cases above prove it -- and does not
/// stop the host opening a symlinked path as a new preopen.
#[test]
fn a_symlink_does_not_read_as_being_under_the_directory_holding_it() {
    let root = tempfile::TempDir::new().expect("temp dir");
    let work = root.path().join("work");
    let vault = root.path().join("vault");
    std::fs::create_dir(&work).unwrap();
    std::fs::create_dir(&vault).unwrap();
    std::os::unix::fs::symlink(&vault, work.join("door")).unwrap();

    let parsed = caps::parse_dir(&format!("{}/door:/v:ro", work.display())).expect("it parses");
    assert_eq!(
        parsed.host_path,
        vault.canonicalize().unwrap(),
        "the link stood for itself, so a grant over its parent would have covered its target"
    );
}

/// A relative host path is refused where it is written, not at admission.
///
/// It used to reach `Universe::holds`, which is `/`, and fail there as "the grant narrows fs's
/// read outside what this launch offers" -- a message about the offer, for something the offer
/// had nothing to do with.
#[test]
fn a_relative_host_path_is_refused_with_a_message_about_the_path() {
    let err = caps::parse_dir("./work:/w:ro").expect_err("a relative path is not one directory");
    let said = format!("{err:#}");
    assert!(said.contains("must be absolute"), "{said}");
}
