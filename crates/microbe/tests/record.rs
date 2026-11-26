//! The run record as a document: what it holds, and whether it describes the run that made it.
//!
//! The load-bearing test here is the **authority round trip**. A record that loses a capability
//! describes a run held to less than the original, and one that invents a capability describes a
//! run held to more -- and neither shows up as an error, only as a document that quietly is not
//! of that run. So the round trip is checked by *behaviour*: the rebuilt policy must answer every
//! request exactly as the original did.
//!
//! This property is what a `microbe replay` command used to guard by rerunning the guest, and it
//! outlived the command: both defects that were ever caught that way were records failing to
//! describe their run, which is a question about the document and needs nothing executed.

use microbe::capability::Cap;
use microbe::caps;
use microbe::policy::{self, Mode, Verdict};
use microbe::process::Offers;
use microbe::record::{GrantRef, RunRecord};
use microbe::{FileMount, Policy, ProcessRequest, Runtime, Stdout};

fn runtime() -> Runtime {
    Runtime::new().expect("building the runtime")
}

/// Everything a policy can say, so a round trip has something to lose.
///
/// The file is a parameter because a *launched* policy may only grant files the launch offers,
/// and an offered file has to exist to be linked into the directory the host synthesises. The
/// cases that merely inspect a policy never launch it and take the fixed path.
fn rich_granting_dirs(file: &str, ro: &str, rw: &str) -> Policy {
    Policy::pure()
        .with_stdio()
        .with_args()
        .granting(policy::WALL_CLOCK)
        .with_env_keys(["GRANTED", "ALSO"])
        .with_dirs([(ro.to_string(), Mode::Read), (rw.to_string(), Mode::ReadWrite)])
        .with_files([file])
}

/// The same policy over two directories that need not exist, for the tests that only ever read
/// the grant. A test that **runs** passes real ones: `fs`'s universe is the mounts a launch has
/// (D60), so the directories a policy grants are the directories it has to offer, and offering
/// one is a promise to preopen it.
fn rich_granting(file: &str) -> Policy {
    rich_granting_dirs(file, "/tmp/ro", "/tmp/rw")
}

fn rich() -> Policy {
    rich_granting("/tmp/given.toml")
}

/// Every request worth asking of it, including the ones that must be refused -- a round trip that
/// only widened would pass a check made of allowed cases alone.
fn questions() -> Vec<Cap> {
    vec![
        Cap::bare(caps::STDIO),
        Cap::bare(caps::ARGS),
        Cap::bare(caps::WALL_CLOCK),
        Cap::bare(caps::MONOTONIC_CLOCK),
        Cap::bare(caps::RANDOM),
        caps::Env::of("GRANTED"),
        caps::Env::of("ALSO"),
        caps::Env::of("SECRET"),
        caps::Fs::of("/tmp/ro", Mode::Read),
        caps::Fs::of("/tmp/ro", Mode::ReadWrite),
        caps::Fs::of("/tmp/rw", Mode::ReadWrite),
        caps::Fs::of("/tmp/elsewhere", Mode::Read),
        caps::Files::of("/tmp/given.toml"),
        // The file grant is a set of names, so neither a longer name nor the directory the file
        // sits in comes with it. A round trip that turned the set into a prefix would widen here.
        caps::Files::of("/tmp/given.toml.bak"),
        caps::Files::of("/tmp/other.toml"),
        caps::Fs::of("/tmp/given.toml", Mode::Read),
    ]
}

fn verdicts(p: &Policy) -> Vec<(String, Verdict)> {
    let decls = policy::decls(["GRANTED".to_string(), "ALSO".to_string(), "SECRET".to_string()]);
    questions().iter().map(|c| (format!("{c:?}"), p.check(&decls, c).0)).collect()
}

/// **A rebuilt grant answers every question the same way.** The one claim a record rests on.
#[test]
fn a_grant_survives_the_round_trip_through_a_record() {
    let original = rich();
    let rebuilt = GrantRef::of(original.grant()).to_policy();

    let before = verdicts(&original);
    let after = verdicts(&rebuilt);
    assert_eq!(before, after, "the rebuilt grant answers differently");

    // And the fixture is not trivially all-allow, or the equality above would prove nothing.
    assert!(before.iter().any(|(_, v)| *v == Verdict::Deny), "nothing was refused: {before:?}");
    assert!(before.iter().any(|(_, v)| *v == Verdict::Allow), "nothing was allowed: {before:?}");
}

/// Through JSON as well, since that is the form it actually travels in.
#[test]
fn a_grant_survives_the_round_trip_through_json() {
    let original = rich();
    let as_json = serde_json::to_string(&GrantRef::of(original.grant())).unwrap();
    let back: GrantRef = serde_json::from_str(&as_json).unwrap();
    assert_eq!(verdicts(&original), verdicts(&back.to_policy()));
}

/// A writable directory is readable, and the record keeps it that way rather than storing one
/// set and inferring the other.
#[test]
fn a_writable_directory_comes_back_writable_and_readable() {
    let g = GrantRef::of(rich().grant());
    let field = |f: &str| match g.held.get(caps::FS).and_then(|r| r.get(f)) {
        Some(microbe::record::ValRef::Paths(p)) => p.clone(),
        other => panic!("fs.{f} is {other:?}"),
    };
    assert!(field(caps::FS_READ).contains(&"/tmp/rw".to_string()), "{g:?}");
    assert!(field(caps::FS_WRITE).contains(&"/tmp/rw".to_string()), "{g:?}");
    assert!(!field(caps::FS_WRITE).contains(&"/tmp/ro".to_string()), "{g:?}");
}

/// **Nothing the grant holds can fall out of the record**, whatever capability put it there.
///
/// The shape this replaced had a field per built-in narrowing and a list for the rest, so a
/// capability an embedder added that narrowed along anything else was recorded as nothing at
/// all. Measured on a host brokering one: the whole section read `{}`.
#[test]
fn a_capability_this_binary_never_shipped_is_still_recorded() {
    let grant = microbe_core::grant::Grant::new().with_cap(
        "region",
        microbe_core::grant::Restriction::from([(
            "names".to_string(),
            microbe_core::shape::Val::Names(["eu-west".to_string()].into_iter().collect()),
        )]),
    );
    let g = GrantRef::of(&grant);
    assert_eq!(
        g.held.get("region").and_then(|r| r.get("names")),
        Some(&microbe::record::ValRef::Names(vec!["eu-west".into()])),
        "a capability outside the built-in catalogue vanished: {g:?}"
    );
    // And it survives the round trip, so a reader rebuilds the authority that really ran.
    assert_eq!(GrantRef::of(g.to_policy().grant()), g);
}

async fn record_of(policy: Policy) -> RunRecord {
    record_of_offering(policy, Vec::new(), Vec::new()).await
}

async fn record_of_offering(policy: Policy, files: Vec<FileMount>, dirs: Vec<String>) -> RunRecord {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("ambient")).unwrap();
    // The launch offers the names `rich` narrows `env` to. Without a manifest the launch is the
    // whole declaration, so a grant naming something it never offered narrows within a universe
    // that has no such name in it -- which admission refuses (D18) and which used to pass
    // unnoticed, the grant simply never applying to anything.
    let env = vec![("GRANTED".to_string(), "1".to_string()), ("ALSO".to_string(), "2".to_string())];
    // The same for the directories: `fs`'s universe is the mounts the launch has (D60), so a
    // launch granting a directory it never offered narrows within an empty universe. The grant
    // and the offer are read by the same parser, which is what makes them agree.
    let mounts: Vec<_> =
        dirs.iter().map(|d| caps::parse_dir(d).expect("a well-formed mount spec")).collect();
    let req = ProcessRequest {
        policy,
        offers: Offers::default()
            .with(caps::VARS, env)
            .with(caps::MOUNTS, mounts)
            .with(caps::OFFERED_FILES, files),
        stdout: Stdout::Capture,
        ..Default::default()
    };
    let out = rt.run_process(&image, req.clone()).await.unwrap();
    RunRecord::of(
        rt.registry(),
        format!("sha256:{}", image.digest_hex()),
        "wasi:cli/run#run".into(),
        None,
        &req,
        &out,
    )
}

/// What stood in for one capability, under the capability's own name.
///
/// The record keys both halves the same way, so `substitutes["random"]` and `grant.held`'s
/// `"random"` are the same capability seen from the two sides.
fn stood_in(rec: &RunRecord, cap: &str, field: &str) -> Option<serde_json::Value> {
    rec.substitutes.get(cap)?.get(field).cloned()
}

/// **The record says what the run was given, and draws no conclusion from it.**
///
/// There used to be a `reproducible` flag here, computed from the grant. It read as a claim the
/// host was in no position to make: a run granted no clock and no generator can still read a
/// directory whose files change, an input the record does not hold, or a spore whose image was
/// replaced since. Derived from the grant is not the same as checkable against the world, and a
/// document that asserts the second while computing the first misleads exactly the reader who
/// trusts it. The grant is the fact; what follows from it is the reader's.
#[tokio::test]
async fn the_record_states_the_grant_rather_than_a_verdict_about_it() {
    let live = record_of(Policy::pure().with_stdio().granting(policy::RANDOM)).await;
    assert!(live.grant.held.contains_key("random"), "{live:?}");

    // And what stood in for what was withheld, which is launch configuration and not a claim:
    // the host really did hand this generator that seed.
    assert_eq!(stood_in(&live, "random", "seed"), None, "it was granted, so nothing stood in");
    let withheld = record_of(Policy::pure().with_stdio()).await;
    assert_eq!(stood_in(&withheld, "random", "seed"), Some(serde_json::json!(0)));
}

/// A substitute is recorded only where there was something to stand in for -- a granted clock
/// has no constant, and saying it had one would be a record of a thing that did not happen.
#[tokio::test]
async fn a_substitute_is_recorded_only_for_a_capability_that_was_withheld() {
    let withheld = record_of(Policy::pure().with_stdio()).await;
    assert_eq!(stood_in(&withheld, "wall-clock", "at"), Some(serde_json::json!(0)));
    assert_eq!(stood_in(&withheld, "random", "seed"), Some(serde_json::json!(0)));

    let granted = record_of(Policy::pure().with_stdio().granting(policy::WALL_CLOCK)).await;
    assert_eq!(stood_in(&granted, "wall-clock", "at"), None, "{:?}", granted.substitutes);
    assert!(
        !granted.substitutes.contains_key("wall-clock"),
        "a granted capability has no entry at all, not an empty one: {:?}",
        granted.substitutes
    );
    assert_eq!(
        stood_in(&granted, "random", "seed"),
        Some(serde_json::json!(0)),
        "the generator was still withheld"
    );
}

/// The whole document survives JSON, which is the only form anything ever sees it in.
#[tokio::test]
async fn the_record_round_trips_through_json_unchanged() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    let given = dir.path().join("given.toml");
    std::fs::write(&given, "k = v\n").expect("the offered file has to exist to be linked");
    let path = given.to_string_lossy().into_owned();
    let (ro, rw) = (dir.path().join("ro"), dir.path().join("rw"));
    std::fs::create_dir(&ro).and_then(|()| std::fs::create_dir(&rw)).expect("the two mounts");
    let (ro, rw) = (ro.to_string_lossy().into_owned(), rw.to_string_lossy().into_owned());

    let rec = record_of_offering(
        rich_granting_dirs(&path, &ro, &rw),
        vec![FileMount { host_path: given.clone(), guest_path: "/given.toml".into() }],
        vec![format!("{ro}:ro"), format!("{rw}:rw")],
    )
    .await;
    let text = serde_json::to_string_pretty(&rec).unwrap();
    let back: RunRecord = serde_json::from_str(&text).expect("a record reads back");
    assert_eq!(rec, back);
}

/// Output is recorded as a digest, not as bytes: a record stays small, and output a person might
/// not want copied does not travel in a file they pass around.
#[tokio::test]
async fn output_is_recorded_as_a_digest() {
    let rec = record_of(Policy::pure().with_stdio()).await;
    let d = rec.outcome.stdout_sha256.expect("the guest wrote to stdout");
    assert_eq!(d.len(), 64, "not a sha256: {d}");
    assert!(d.chars().all(|c| c.is_ascii_hexdigit()), "not hex: {d}");
}
