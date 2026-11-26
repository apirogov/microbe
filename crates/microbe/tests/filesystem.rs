//! Filesystem-flavour acceptance tests: a microbe reaches exactly the directories it was granted,
//! at exactly the mode it was granted, and nothing else exists as far as it is concerned.
//!
//! Every case drives a real component over a real temporary directory. What is asserted is what
//! the guest itself prints, because the audit only says what the host decided -- a mount that was
//! permitted and never wired would satisfy an audit-only test while the guest saw nothing.

use std::path::{Path, PathBuf};

use microbe::caps;
use microbe::policy::{Mode, Verdict};
use microbe::process::Offers;
use microbe::{Exit, Mount, Policy, ProcessRequest, Runtime, Stdout};

fn runtime() -> Runtime {
    Runtime::new().expect("building the runtime")
}

/// Two sibling directories with one file each, so "cannot see a sibling" is a real claim about a
/// directory that exists rather than about one that does not.
struct Tree {
    _root: tempfile::TempDir,
    work: PathBuf,
    other: PathBuf,
}

fn tree() -> Tree {
    let root = tempfile::TempDir::new().expect("temp dir");
    let work = root.path().join("work");
    let other = root.path().join("other");
    std::fs::create_dir(&work).unwrap();
    std::fs::create_dir(&other).unwrap();
    std::fs::write(work.join("in.txt"), "granted\n").unwrap();
    std::fs::write(other.join("secret.txt"), "not granted\n").unwrap();
    Tree { _root: root, work, other }
}

fn mount(host: &Path, guest: &str, mode: Mode) -> Mount {
    Mount { host_path: host.to_path_buf(), guest_path: guest.into(), mode }
}

async fn run(policy: Policy, mounts: Vec<Mount>, args: &[&str]) -> microbe::ProcessOutcome {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("dir")).unwrap();
    rt.run_process(
        &image,
        ProcessRequest {
            args: args.iter().map(|s| (*s).to_string()).collect(),
            offers: Offers::default().with(caps::MOUNTS, mounts),
            stdout: Stdout::Capture,
            policy,
            ..Default::default()
        },
    )
    .await
    .unwrap()
}

/// The story: a microbe is handed one directory and does its job in it.
#[tokio::test]
async fn a_granted_directory_can_be_read() {
    let t = tree();
    let out = run(
        Policy::tool().with_dirs([(t.work.to_string_lossy(), Mode::Read)]),
        vec![mount(&t.work, "/work", Mode::Read)],
        &["read", "/work/in.txt"],
    )
    .await;

    assert_eq!(out.exit, Exit::Ok);
    assert_eq!(out.stdout_utf8(), "ok: granted\n\n");
}

/// And the other half of the same story: the sibling it was not granted does not exist for it.
/// The directory is really there -- this is the sandbox refusing, not a missing file.
#[tokio::test]
async fn an_ungranted_sibling_directory_is_not_reachable() {
    let t = tree();
    assert!(t.other.join("secret.txt").is_file(), "the fixture tree is wrong");

    let out = run(
        Policy::tool().with_dirs([(t.work.to_string_lossy(), Mode::Read)]),
        vec![mount(&t.work, "/work", Mode::Read)],
        &["read", "/other/secret.txt"],
    )
    .await;

    assert_eq!(out.exit, Exit::Ok);
    assert!(out.stdout_utf8().starts_with("denied:"), "stdout: {:?}", out.stdout_utf8());
}

/// A mount offered but not granted is never opened, so the guest does not get it by being handed
/// it. This is the check doing work rather than the caller being careful.
#[tokio::test]
async fn a_mount_outside_the_grant_is_refused_and_never_opened() {
    let t = tree();
    let out = run(
        Policy::tool().with_dirs([(t.work.to_string_lossy(), Mode::Read)]),
        // Both offered; only one is granted.
        vec![mount(&t.work, "/work", Mode::Read), mount(&t.other, "/other", Mode::Read)],
        &["read", "/other/secret.txt"],
    )
    .await;

    assert!(out.stdout_utf8().starts_with("denied:"), "stdout: {:?}", out.stdout_utf8());

    let verdict = |p: &Path, m: Mode| {
        let want = caps::Fs::of(p.to_string_lossy().into_owned(), m);
        out.audit.iter().find(|e| e.cap == want).map(|e| e.verdict)
    };
    assert_eq!(verdict(&t.work, Mode::Read), Some(Verdict::Allow));
    assert_eq!(verdict(&t.other, Mode::Read), Some(Verdict::Deny));
}

/// Mode narrows independently of the path: the directory is granted, writing to it is not.
#[tokio::test]
async fn a_read_only_mount_refuses_a_write() {
    let t = tree();
    let out = run(
        Policy::tool().with_dirs([(t.work.to_string_lossy(), Mode::Read)]),
        vec![mount(&t.work, "/work", Mode::Read)],
        &["write", "/work/out.txt", "hello"],
    )
    .await;

    assert!(out.stdout_utf8().starts_with("denied:"), "stdout: {:?}", out.stdout_utf8());
    assert!(!t.work.join("out.txt").exists(), "the write landed anyway");
}

/// **The policy refuses the mode, not just the preopen.**
///
/// The case the others miss: every one of them offers a mount at the same mode it was granted, so
/// the write is refused by `wasmtime`'s preopen permissions and the policy decides nothing. Here
/// the caller asks for read-write where the grant allows read, so the mount must be refused
/// outright -- and the refusal must name the **write** field, since the path was perfectly fine
/// and the act was not. Found by mutation: dropping the write half of the demand left every other
/// test in this file green.
#[tokio::test]
async fn asking_to_write_where_only_reading_is_granted_is_refused_on_the_write_field() {
    use microbe_core::token::Reason;

    let t = tree();
    let out = run(
        Policy::tool().with_dirs([(t.work.to_string_lossy(), Mode::Read)]),
        vec![mount(&t.work, "/work", Mode::ReadWrite)],
        &["read", "/work/in.txt"],
    )
    .await;

    // Not wired at all, so even the read it could have had is gone: the run asked for more than it
    // holds, and `permits` compares the whole demand rather than narrowing it to fit.
    assert!(out.stdout_utf8().starts_with("denied:"), "stdout: {:?}", out.stdout_utf8());

    let entry = out.audit.iter().find(|e| e.cap.is(caps::FS)).expect("audited");
    assert_eq!(entry.verdict, Verdict::Deny);
    assert_eq!(entry.reason, Some(Reason::Field("fs".into(), "write".into())));
}

/// **Each directory at its own mode**, which is the whole reason the grant carries two path sets
/// rather than a mount set and a mode: one value for the capability could not say `/a` read-only
/// beside `/b` read-write.
#[tokio::test]
async fn two_directories_can_be_granted_at_different_modes() {
    let t = tree();
    let policy = Policy::tool().with_dirs([
        (t.work.to_string_lossy(), Mode::ReadWrite),
        (t.other.to_string_lossy(), Mode::Read),
    ]);
    let mounts =
        || vec![mount(&t.work, "/work", Mode::ReadWrite), mount(&t.other, "/other", Mode::Read)];

    // The writable one is written ...
    let wrote = run(policy.clone(), mounts(), &["write", "/work/out.txt", "hello"]).await;
    assert_eq!(wrote.stdout_utf8(), "ok: written\n", "{:?}", wrote.stdout_utf8());

    // ... the read-only one is read ...
    let read = run(policy.clone(), mounts(), &["read", "/other/secret.txt"]).await;
    assert_eq!(read.stdout_utf8(), "ok: not granted\n\n");

    // ... and writing the read-only one is refused while the other stays writable.
    let refused = run(policy, mounts(), &["write", "/other/x.txt", "nope"]).await;
    assert!(refused.stdout_utf8().starts_with("denied:"), "{:?}", refused.stdout_utf8());
    assert!(!t.other.join("x.txt").exists(), "the write landed anyway");
}

/// **A grant that lists only what may be read grants writing over everything.**
///
/// Inside a capability that is present, a field the restriction does not mention is *top*
/// (section 4). So the writable set is not optional: leaving it out is not "writes nothing", it
/// is "writes anywhere", and the builder writing both fields is what stands between the two.
#[tokio::test]
async fn the_writable_set_is_written_even_when_it_is_empty() {
    use microbe_core::grant::Restriction;
    use microbe_core::shape::Val;

    let t = tree();
    let read_only = Policy::tool().with_dirs([(t.work.to_string_lossy(), Mode::Read)]);
    let r: &Restriction = read_only.grant().restriction("fs").expect("fs is granted");

    assert_eq!(r.get("write"), Some(&Val::paths(Vec::<String>::new())), "restriction: {r:?}");
    assert!(r.get("read").is_some());
}

/// And read-write carries read with it, because a directory that may be written is in both sets.
#[tokio::test]
async fn a_read_write_mount_can_write_and_still_read() {
    let t = tree();
    let policy = Policy::tool().with_dirs([(t.work.to_string_lossy(), Mode::ReadWrite)]);
    let mounts = || vec![mount(&t.work, "/work", Mode::ReadWrite)];

    let wrote = run(policy.clone(), mounts(), &["write", "/work/out.txt", "hello"]).await;
    assert_eq!(wrote.stdout_utf8(), "ok: written\n", "stdout: {:?}", wrote.stdout_utf8());
    assert_eq!(std::fs::read_to_string(t.work.join("out.txt")).unwrap(), "hello");

    let read = run(policy, mounts(), &["read", "/work/in.txt"]).await;
    assert_eq!(read.stdout_utf8(), "ok: granted\n\n");
}

/// A run granted no filesystem at all reaches nothing, and the mount it was offered is refused
/// against the capability rather than against a field -- there is no restriction to compare to.
#[tokio::test]
async fn without_the_capability_no_directory_is_reachable() {
    use microbe_core::token::Reason;

    let t = tree();
    let out =
        run(Policy::tool(), vec![mount(&t.work, "/work", Mode::Read)], &["read", "/work/in.txt"])
            .await;

    assert!(out.stdout_utf8().starts_with("denied:"), "stdout: {:?}", out.stdout_utf8());
    let entry = out.audit.iter().find(|e| e.cap.is(caps::FS)).expect("audited");
    assert_eq!(entry.verdict, Verdict::Deny);
    assert_eq!(entry.reason, Some(Reason::Capability("fs".into())));
}
