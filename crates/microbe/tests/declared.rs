//! The manifest held to **by the library**, which is where it has to be held.
//!
//! These drive `microbe` directly, with no command anywhere, because that is the surface an
//! embedding program uses and the one the declaration has to mean something on. Until this
//! existed the rules lived in the command-line front end, so a program embedding the sandbox got a manifest
//! that declared and enforced nothing -- and the command looked like it worked.

use microbe::caps;
use microbe::declared::{Violation, environment};
use microbe::manifest::Manifest;
use microbe::policy::{self, Mode};
use microbe::process::Offers;
use microbe::{Exit, Policy, ProcessRequest, Runtime, Stdout};

fn runtime() -> Runtime {
    Runtime::new().expect("building the runtime")
}

const MANIFEST: &str = r#"
[microbe]
name    = "redact"
version = "0.1.0"

[requests.capabilities]
stdio = { required = true }
env = { required = true }

[requests.env]
REDACT = { required = true }
MASK = { default = "***" }
QUIET = {}
"#;

fn manifest() -> Manifest {
    Manifest::from_toml(MANIFEST).expect("the fixture manifest parses")
}

fn offered(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect()
}

// ---- the rules, as a function -------------------------------------------------------------

/// A name the manifest never declared is an error, not a silent grant: the alternative makes the
/// operator the declarer and the file stops meaning anything.
#[test]
fn an_undeclared_name_is_refused_and_says_what_was_declared() {
    let e = environment(Some(&manifest()), &offered(&[("REDACT", "x"), ("SNEAKY", "1")]))
        .expect_err("an undeclared name must be refused");
    assert_eq!(
        e,
        Violation::Undeclared {
            image: "redact".into(),
            name: "SNEAKY".into(),
            declared: vec!["MASK".into(), "QUIET".into(), "REDACT".into()],
        }
    );
    // The message names the offender and what it could have said instead.
    let said = e.to_string();
    assert!(said.contains("SNEAKY is not declared by redact"), "{said}");
    assert!(said.contains("MASK, QUIET, REDACT"), "{said}");
}

/// A required name with no value refuses the launch, so a tool never starts half configured.
#[test]
fn a_required_name_with_no_value_refuses_the_launch() {
    let e = environment(Some(&manifest()), &[]).expect_err("a missing required name must refuse");
    assert_eq!(e, Violation::MissingRequired { image: "redact".into(), name: "REDACT".into() });
}

/// A declared name with a default takes it; one with neither is simply absent, which is a thing
/// a guest can see and act on.
#[test]
fn a_default_is_supplied_and_an_unsupplied_name_is_absent() {
    let env = environment(Some(&manifest()), &offered(&[("REDACT", "x")])).unwrap();
    assert_eq!(env.offered, offered(&[("MASK", "***"), ("REDACT", "x")]));
    assert!(!env.offered.iter().any(|(k, _)| k == "QUIET"), "{:?}", env.offered);
}

/// The operator overrides a default rather than colliding with it.
#[test]
fn a_supplied_value_wins_over_the_manifests_default() {
    let env =
        environment(Some(&manifest()), &offered(&[("REDACT", "x"), ("MASK", "####")])).unwrap();
    assert_eq!(env.offered, offered(&[("MASK", "####"), ("REDACT", "x")]));
}

/// **The declared names are the universe**, which is what an unstated `names` field in a grant
/// ranges over. Taking it from the launch instead would make a bare `env` grant mean "whatever
/// this run happened to pass", which is the operator declaring again.
#[test]
fn the_universe_is_what_the_manifest_declares_not_what_the_launch_passed() {
    let env = environment(Some(&manifest()), &offered(&[("REDACT", "x")])).unwrap();
    assert_eq!(env.declared, ["MASK", "QUIET", "REDACT"], "only the one passed name was declared");
}

/// With no manifest the launch is the whole story, which is what running a bare component means:
/// there is no declaration to hold it to, and inventing one would refuse every ordinary component.
#[test]
fn without_a_manifest_the_launch_is_the_declaration() {
    let env = environment(None, &offered(&[("ANYTHING", "1")])).unwrap();
    assert_eq!(env.offered, offered(&[("ANYTHING", "1")]));
    assert_eq!(env.declared, ["ANYTHING"]);
}

// ---- the rules, through a real run ----------------------------------------------------------

async fn run(
    manifest: Option<Manifest>,
    env: Vec<(String, String)>,
    grant: &[&str],
) -> Result<String, String> {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("env")).unwrap();
    let policy = Policy::pure().with_stdio().with_env_keys(grant.iter().map(|s| s.to_string()));
    match rt
        .run_process(
            &image,
            ProcessRequest {
                offers: Offers::default().with(caps::VARS, env),
                manifest,
                policy,
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
    {
        Ok(out) => {
            assert_eq!(out.exit, Exit::Ok, "stderr: {}", out.stderr_utf8());
            Ok(out.stdout_utf8().into_owned())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// **A violation refuses the launch**, so the guest never runs -- not a run that fails partway.
#[tokio::test]
async fn an_undeclared_name_stops_the_run_before_it_starts() {
    let e = run(Some(manifest()), offered(&[("REDACT", "x"), ("SNEAKY", "1")]), &["REDACT"])
        .await
        .expect_err("the launch must be refused");
    assert!(e.contains("SNEAKY is not declared"), "{e}");
}

/// And a default resolved by the library reaches the guest, provided the grant names it -- a
/// value resolved and then refused would be a default that does nothing.
#[tokio::test]
async fn a_manifests_default_reaches_the_guest() {
    let seen =
        run(Some(manifest()), offered(&[("REDACT", "x")]), &["REDACT", "MASK"]).await.unwrap();
    assert_eq!(seen, "MASK=***\nREDACT=x\ntotal: 2\n");
}

/// The grant still narrows inside the declaration: declaring a name is not holding it.
#[tokio::test]
async fn a_declared_name_the_grant_does_not_name_does_not_reach_the_guest() {
    let seen = run(Some(manifest()), offered(&[("REDACT", "x")]), &["REDACT"]).await.unwrap();
    assert_eq!(seen, "REDACT=x\ntotal: 1\n", "the defaulted MASK was granted without being named");
}

/// **The declared set is what a grant that narrows nothing hands over.**
///
/// This is the test the universe exists for, and without it the change that made the manifest
/// the universe was inert: every other grant here states its names, and a stated field never
/// consults the universe at all. Found by mutation -- putting the launch back as the universe
/// passed every test in this file.
#[tokio::test]
async fn a_grant_that_narrows_nothing_hands_over_what_the_manifest_declared() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("env")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                // Only REDACT is passed, and MASK's value comes from the manifest. If the
                // universe were the launch's, MASK would not be in it and would be refused.
                offers: Offers::default().with(caps::VARS, offered(&[("REDACT", "x")])),
                manifest: Some(manifest()),
                policy: Policy::pure().with_stdio().with_all_declared_env(),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(out.exit, Exit::Ok, "stderr: {}", out.stderr_utf8());
    assert_eq!(out.stdout_utf8(), "MASK=***\nREDACT=x\ntotal: 2\n");
}

/// And it is as wide as the declaration and no wider: a name the manifest never declared is
/// still refused, because the universe is the bound on what "everything" means.
#[tokio::test]
async fn a_grant_that_narrows_nothing_is_still_bounded_by_the_declaration() {
    let e = {
        let rt = runtime();
        let image = rt.load_file(microbe_fixtures::fixture("env")).unwrap();
        rt.run_process(
            &image,
            ProcessRequest {
                offers: Offers::default()
                    .with(caps::VARS, offered(&[("REDACT", "x"), ("SNEAKY", "1")])),
                manifest: Some(manifest()),
                policy: Policy::pure().with_stdio().with_all_declared_env(),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect_err("an undeclared name is refused however wide the grant")
    };
    assert!(e.to_string().contains("SNEAKY is not declared"), "{e}");
}

/// A mount is unaffected by any of this -- the declaration governs names, not directories, and a
/// change to one should not quietly move the other.
///
/// Its manifest is its own, declaring all four capabilities this grant names, because a manifest
/// bounds *which capabilities* as well as which names: `MANIFEST` above asks for `stdio` and
/// `env` alone, and handing that image a directory would be refused before any of this was
/// reached. That refusal is its own case below.
#[tokio::test]
async fn the_declaration_does_not_touch_the_filesystem_grant() {
    const WITH_FS: &str = r#"
[microbe]
name    = "reader"
version = "0.1.0"

[requests.capabilities]
stdio = { required = true }
args = {}
env = {}
fs = {}

[requests.env]
REDACT = { required = true }
"#;
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("in.txt"), "granted\n").unwrap();

    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("dir")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: vec!["read".into(), "/work/in.txt".into()],

                manifest: Some(Manifest::from_toml(WITH_FS).expect("parses")),
                policy: Policy::tool()
                    .with_dirs([(dir.path().to_string_lossy(), Mode::Read)])
                    .with_env_keys(["REDACT"]),
                offers: Offers::default()
                    .with(
                        caps::MOUNTS,
                        vec![microbe::Mount {
                            host_path: dir.path().to_path_buf(),
                            guest_path: "/work".into(),
                            mode: Mode::Read,
                        }],
                    )
                    .with(caps::VARS, offered(&[("REDACT", "x")])),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(out.stdout_utf8(), "ok: granted\n\n");
}

// ---- the capability declaration, which is the other half of a manifest ------------------------

/// **A capability the image cannot run without refuses the launch when it is withheld.**
///
/// The point of saying it at all: a microbe granted none of what it exists to do is not a lesser
/// run, it is a program with nothing to reach. `redact` declares `stdio` required because a
/// filter with no input has nothing to filter, and withholding it is refused here rather than
/// discovered when the first read comes back empty.
#[tokio::test]
async fn withholding_a_required_capability_refuses_the_launch() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("env")).unwrap();
    let e = rt
        .run_process(
            &image,
            ProcessRequest {
                offers: Offers::default().with(caps::VARS, offered(&[("REDACT", "x")])),
                manifest: Some(manifest()),
                // Everything the manifest asks for except `stdio`, which it marks required.
                policy: Policy::pure().with_env_keys(["REDACT"]),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect_err("a required capability nobody granted must refuse the launch");
    assert!(e.to_string().contains("stdio is required by this image"), "{e}");
    assert!(e.to_string().contains("does not grant it"), "{e}");
}

/// And the other way: **a grant naming a capability the image never asks for is refused**, not
/// wired up to a run with no code to use it. The same answer `--env` gives for an undeclared
/// name, and the same one a file nobody passed in gets.
#[tokio::test]
async fn granting_a_capability_the_manifest_never_declares_refuses_the_launch() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("env")).unwrap();
    let e = rt
        .run_process(
            &image,
            ProcessRequest {
                offers: Offers::default().with(caps::VARS, offered(&[("REDACT", "x")])),
                manifest: Some(manifest()),
                // `redact` asks for `stdio` and `env`. It never mentions a clock.
                policy: Policy::pure()
                    .with_stdio()
                    .with_env_keys(["REDACT"])
                    .granting(policy::WALL_CLOCK),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect_err("a capability the manifest never declared must refuse the launch");
    assert!(e.to_string().contains("wall-clock is granted"), "{e}");
    assert!(e.to_string().contains("never asks for it"), "{e}");
}

/// **With no manifest the launch is the whole declaration**, which is what running a bare
/// component means: neither check can fire, because there is nothing to check against. Without
/// this the two cases above would also pass on a host that refused every ungranted capability.
#[tokio::test]
async fn without_a_manifest_neither_capability_check_fires() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("env")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                offers: Offers::default().with(caps::VARS, offered(&[("REDACT", "x")])),
                manifest: None,
                // A clock nothing declared, which the case above refuses under a manifest.
                policy: Policy::pure()
                    .with_stdio()
                    .with_env_keys(["REDACT"])
                    .granting(policy::WALL_CLOCK),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect("with no manifest there is no declaration to violate");
    assert_eq!(out.exit, Exit::Ok, "stderr: {}", out.stderr_utf8());
}
