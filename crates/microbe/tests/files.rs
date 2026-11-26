//! `files`: handing a run one named file, with no directory to resolve a path in.
//!
//! Narrower than `fs` and a capability of its own, because a run told it holds `fs` would
//! reasonably expect to open a path and this has no namespace to open one in. **WASI p2 has no
//! pre-opened file** -- `get-directories` is the only preopen it offers -- so the host makes a
//! directory holding exactly the granted file. These tests are about whether that synthesis
//! hands over the file and nothing else.

use std::path::{Path, PathBuf};

use microbe::caps;
use microbe::policy::{self, Verdict};
use microbe::process::Offers;
use microbe::{Exit, FileMount, Policy, ProcessRequest, Runtime, Stdout};

fn runtime() -> Runtime {
    Runtime::new().expect("building the runtime")
}

/// A private directory holding the file to hand over and a secret beside it. The secret is the
/// point: granting the file must not grant its neighbours, which granting the directory would.
struct Private {
    _root: tempfile::TempDir,
    config: PathBuf,
    secret: PathBuf,
}

fn private() -> Private {
    let root = tempfile::TempDir::new().expect("temp dir");
    let config = root.path().join("app.toml");
    let secret = root.path().join("secret.txt");
    std::fs::write(&config, "key = value\n").unwrap();
    std::fs::write(&secret, "SECRET\n").unwrap();
    Private { _root: root, config, secret }
}

async fn run(
    policy: Policy,
    files: Vec<FileMount>,
    argv: &[&str],
) -> (String, Vec<microbe::policy::AuditEntry>) {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("dir")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: argv.iter().map(|s| (*s).to_string()).collect(),
                offers: Offers::default().with(caps::OFFERED_FILES, files),
                policy,
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(out.exit, Exit::Ok, "stderr: {}", out.stderr_utf8());
    (out.stdout_utf8().trim_end().to_string(), out.audit.clone())
}

fn mount(p: &Path) -> FileMount {
    FileMount { host_path: p.to_path_buf(), guest_path: "/app.toml".into() }
}

/// The same, where a case offers two files and they must not land on one guest path.
fn mount_at(p: &Path, guest: &str) -> FileMount {
    FileMount { host_path: p.to_path_buf(), guest_path: guest.into() }
}

/// The file arrives and reads.
#[tokio::test]
async fn a_granted_file_is_readable() {
    let p = private();
    let policy = Policy::tool().with_files([p.config.to_string_lossy()]);
    let (seen, _) = run(policy, vec![mount(&p.config)], &["read", "/app.toml"]).await;
    assert_eq!(seen, "ok: key = value");
}

/// **And nothing beside it.** The real directory holds a secret; the guest's holds one entry.
/// This is the whole reason the capability exists rather than granting the parent directory.
#[tokio::test]
async fn nothing_beside_the_file_comes_with_it() {
    let p = private();
    assert!(p.secret.is_file(), "the fixture is wrong");
    let policy = Policy::tool().with_files([p.config.to_string_lossy()]);

    let (listed, _) = run(policy.clone(), vec![mount(&p.config)], &["list", "/"]).await;
    assert_eq!(listed, "ok: app.toml", "the guest sees more than its file");

    // By the name it has on the host, and by the name it would have if the directory came too.
    let secret = p.secret.to_string_lossy().into_owned();
    let (by_host, _) = run(policy.clone(), vec![mount(&p.config)], &["read", &secret]).await;
    assert!(by_host.starts_with("denied:"), "{by_host}");
    let (beside, _) = run(policy, vec![mount(&p.config)], &["read", "/secret.txt"]).await;
    assert!(beside.starts_with("denied:"), "{beside}");
}

/// A file offered but not granted is never linked in, so the grant does the work rather than the
/// caller being careful about what it offers.
///
/// **Both files are passed in and one is granted**, so the denial is watched happening rather
/// than inferred from nothing arriving. Passing in only the config while granting only the secret
/// would leave the run with no files for two reasons at once, and would now be refused outright:
/// a grant naming a file this launch never offers covers nothing and says so.
#[tokio::test]
async fn a_file_outside_the_grant_is_refused_and_never_handed_over() {
    let p = private();
    // Granting the secret, offering both: the offer is not the authority.
    let policy = Policy::tool().with_files([p.secret.to_string_lossy()]);
    let (seen, audit) = run(
        policy,
        vec![mount(&p.config), mount_at(&p.secret, "/secret.txt")],
        &["read", "/app.toml"],
    )
    .await;
    assert!(seen.starts_with("denied:"), "an ungranted file was handed over: {seen}");

    let denied = audit
        .iter()
        .find(|e| e.cap.is(caps::FILES) && e.verdict == Verdict::Deny)
        .expect("the config was offered and refused");
    assert!(
        format!("{:?}", denied.cap).contains("app.toml"),
        "the refusal names the file that was turned away: {:?}",
        denied.cap
    );
}

/// **A grant for a file nobody passed in is refused, not quietly ignored.** It can only ever
/// cover nothing, which makes it a mistake worth hearing about -- the same answer `--env` has
/// always given for a variable the image never declared.
#[tokio::test]
async fn granting_a_file_the_launch_never_offers_refuses_the_launch() {
    let p = private();
    let policy = Policy::tool().with_files([p.secret.to_string_lossy()]);

    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("dir")).unwrap();
    let err = rt
        .run_process(
            &image,
            ProcessRequest {
                args: vec!["read".into(), "/app.toml".into()],
                // the config is passed in; the secret, which the grant names, is not
                offers: Offers::default().with(caps::OFFERED_FILES, vec![mount(&p.config)]),
                policy,
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect_err("a grant naming a file nobody passed in is refused");

    let said = format!("{err:#}");
    assert!(said.contains("secret.txt"), "the refusal names the granted file: {said}");
    assert!(said.contains("app.toml"), "and what the launch does offer: {said}");
}

/// Without the capability at all, nothing is handed over and the refusal names the capability
/// rather than a field -- there is no restriction for a field to have failed against.
#[tokio::test]
async fn without_the_capability_no_file_is_handed_over() {
    use microbe_core::token::Reason;

    let p = private();
    let (seen, audit) = run(Policy::tool(), vec![mount(&p.config)], &["read", "/app.toml"]).await;
    assert!(seen.starts_with("denied:"), "{seen}");
    let entry = audit.iter().find(|e| e.cap.is(caps::FILES)).expect("audited");
    assert_eq!(entry.reason, Some(Reason::Capability("files".into())));
}

/// **A file is named, not reached into.** Granting `/x/app.toml` must not grant anything that
/// merely starts with it -- which a path-prefix set would, and which is why this field is a name
/// set.
#[tokio::test]
async fn a_granted_file_is_not_a_prefix() {
    let p = private();
    let longer = p.config.to_string_lossy().into_owned() + ".bak";
    std::fs::write(&longer, "backup\n").unwrap();

    // Both are passed in, and only the shorter is granted: the longer one is offered, asked
    // for, and turned away, rather than simply never having existed.
    let policy = Policy::tool().with_files([p.config.to_string_lossy()]);
    let (seen, _) = run(
        policy,
        vec![
            mount_at(&p.config, "/real.toml"),
            FileMount { host_path: PathBuf::from(&longer), guest_path: "/app.toml".into() },
        ],
        &["read", "/app.toml"],
    )
    .await;
    assert!(seen.starts_with("denied:"), "a path starting with the granted one came along: {seen}");
}

/// **Read-only, always.** A hardlink shares an inode, and a guest that replaced the file rather
/// than rewriting it would leave the original untouched while believing it had written -- so the
/// capability does not offer writing at all, and `--dir` is where writing lives.
#[tokio::test]
async fn a_granted_file_cannot_be_written() {
    let p = private();
    let policy = Policy::tool().with_files([p.config.to_string_lossy()]);
    let (seen, _) = run(policy, vec![mount(&p.config)], &["write", "/app.toml", "nope"]).await;
    assert!(seen.starts_with("denied:"), "{seen}");
    assert_eq!(std::fs::read_to_string(&p.config).unwrap(), "key = value\n", "the write landed");
}

/// Two files sharing a guest directory arrive in one of them, rather than colliding at the same
/// preopen and losing one.
#[tokio::test]
async fn two_files_in_one_guest_directory_both_arrive() {
    let p = private();
    let policy =
        Policy::tool().with_files([p.config.to_string_lossy(), p.secret.to_string_lossy()]);
    let files = vec![
        FileMount { host_path: p.config.clone(), guest_path: "/etc/app.toml".into() },
        FileMount { host_path: p.secret.clone(), guest_path: "/etc/other.txt".into() },
    ];

    let (listed, _) = run(policy.clone(), files.clone(), &["list", "/etc"]).await;
    assert_eq!(listed, "ok: app.toml\nother.txt");
    let (read, _) = run(policy, files, &["read", "/etc/other.txt"]).await;
    assert_eq!(read, "ok: SECRET");
}

/// `files` is its own capability, so a run holding it is told that and not told it holds `fs`.
#[tokio::test]
async fn holding_files_is_not_holding_the_filesystem() {
    let p = private();
    let policy = Policy::tool().with_files([p.config.to_string_lossy()]);
    let granted: Vec<&String> = policy.grant().cap_names().collect();
    assert!(granted.iter().any(|c| *c == policy::FILES), "{granted:?}");
    assert!(!granted.iter().any(|c| *c == policy::FS), "{granted:?}");
}

/// **Two files may not share a guest path, and the launch is refused before anything is written.**
///
/// The host synthesises a directory per guest parent and hardlinks each granted file into it, so
/// two offers with the same basename land on one path. The second `hard_link` fails with
/// `AlreadyExists`; the fallback read *any* failure as a cross-device link and copied -- through
/// a path that was a hardlink of the **first** granted file. A capability documented read-only
/// wrote to the host, at wire time, before the guest existed. Repeating one `--file` truncated it
/// to nothing, source and destination being one inode.
///
/// The assertion that matters is the last one: the refusal is worth little if the file was
/// already overwritten on the way to it.
#[tokio::test]
async fn two_files_at_one_guest_path_are_refused_and_neither_is_touched() {
    let p = private();
    let before = std::fs::read_to_string(&p.config).unwrap();

    let policy =
        Policy::tool().with_files([p.config.to_string_lossy(), p.secret.to_string_lossy()]);
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("dir")).unwrap();
    let err = rt
        .run_process(
            &image,
            ProcessRequest {
                args: vec!["read".into(), "/app.toml".into()],
                offers: Offers::default().with(
                    caps::OFFERED_FILES,
                    vec![mount_at(&p.config, "/x.toml"), mount_at(&p.secret, "/x.toml")],
                ),
                policy,
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect_err("two files at one guest path is refused");

    let said = format!("{err:#}");
    assert!(said.contains("/x.toml"), "the refusal names the guest path: {said}");
    assert_eq!(
        std::fs::read_to_string(&p.config).unwrap(),
        before,
        "a granted file was written to while the launch was being refused"
    );
}

/// The same, where one file is offered twice -- the ordinary slip of repeating a flag, which
/// truncated the file to zero bytes.
#[tokio::test]
async fn one_file_offered_twice_is_refused_and_survives() {
    let p = private();
    let before = std::fs::read_to_string(&p.config).unwrap();
    assert!(!before.is_empty(), "the fixture is wrong");

    let policy = Policy::tool().with_files([p.config.to_string_lossy()]);
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("dir")).unwrap();
    let err = rt
        .run_process(
            &image,
            ProcessRequest {
                args: vec!["read".into(), "/app.toml".into()],
                offers: Offers::default()
                    .with(caps::OFFERED_FILES, vec![mount(&p.config), mount(&p.config)]),
                policy,
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect_err("one file offered twice is refused");

    assert!(format!("{err:#}").contains("/app.toml"), "{err:#}");
    assert_eq!(std::fs::read_to_string(&p.config).unwrap(), before, "the file was truncated");
}
