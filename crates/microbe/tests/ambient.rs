//! Capabilities that narrow along nothing, and what they answer when withheld.
//!
//! A clock answers whatever you do -- there is no absence to wire it to, the way an ungranted
//! environment is an empty list. So the empty state is a value that conveys nothing: a clock
//! frozen at the epoch, a fixed stream of bytes. One rule for every capability, which is what
//! makes these tests readable as a pair: withheld says nothing, granted says the world.

use microbe::caps;
use microbe::policy::{MONOTONIC_CLOCK, RANDOM, WALL_CLOCK};
use microbe::process::Offers;
use microbe::{Exit, Mount, Policy, ProcessRequest, Runtime, Stdout};

fn runtime() -> Runtime {
    Runtime::new().expect("building the runtime")
}

async fn probe(policy: Policy) -> Vec<String> {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("ambient")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest { policy, stdout: Stdout::Capture, ..Default::default() },
        )
        .await
        .unwrap();
    assert_eq!(out.exit, Exit::Ok, "stderr: {}", out.stderr_utf8());
    out.stdout_utf8().lines().map(str::to_string).collect()
}

/// The value after `label: `, so a test reads what the guest measured rather than what it decided.
fn field(lines: &[String], label: &str) -> String {
    lines
        .iter()
        .find_map(|l| l.strip_prefix(&format!("{label}: ")))
        .unwrap_or_else(|| panic!("no {label} line in {lines:?}"))
        .to_string()
}

/// Streams to report with, and nothing else.
fn mute() -> Policy {
    Policy::pure().with_stdio()
}

/// **Withheld, they say nothing.** Zero is not a plausible instant and a frozen monotonic clock
/// measures no elapsed time across two million additions.
#[tokio::test]
async fn a_withheld_clock_answers_with_nothing() {
    let seen = probe(mute()).await;
    assert_eq!(field(&seen, "wall"), "0", "{seen:?}");
    assert_eq!(field(&seen, "monotonic"), "0", "{seen:?}");
}

/// And a withheld generator is the same bytes every run, which also makes the run reproducible --
/// the determinism the compute flavour gets by having no imports, reached by the same door.
#[tokio::test]
async fn a_withheld_generator_is_the_same_every_run() {
    let first = probe(mute()).await;
    let second = probe(mute()).await;
    assert_eq!(field(&first, "random"), field(&second, "random"), "{first:?}");
}

/// **Granted, they say the world.** The control for the two above: without it, "withheld answers
/// nothing" would pass just as well on a host that had broken the clock for everyone.
#[tokio::test]
async fn granted_clocks_and_randomness_report_the_real_thing() {
    let policy = mute().granting(WALL_CLOCK).granting(MONOTONIC_CLOCK).granting(RANDOM);
    let first = probe(policy.clone()).await;
    let second = probe(policy).await;

    // Some plausible instant this century, rather than the epoch.
    let wall: u64 = field(&first, "wall").parse().unwrap();
    assert!(wall > 1_700_000_000, "the wall clock reads {wall}");
    assert!(field(&first, "monotonic").parse::<u128>().unwrap() > 0, "{first:?}");
    assert_ne!(field(&first, "random"), field(&second, "random"), "the generator repeated");
}

/// **The constants are the operator's**, not a value whoever wrote the host happened to pick.
/// A withheld clock reports the instant they chose, and a withheld generator their seed.
#[tokio::test]
async fn the_operator_chooses_what_a_withheld_capability_answers_with() {
    use microbe::caps;
    use microbe::process::Offers;

    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("ambient")).unwrap();
    // Each stand-in under the capability it stands in for, which is the only place either name
    // appears: no struct of the host's carries them.
    let run = async |at: u64, seed: u64| {
        let out = rt
            .run_process(
                &image,
                ProcessRequest {
                    policy: mute(),
                    offers: Offers::default().with(caps::CLOCK_AT, at).with(caps::SEED, seed),
                    stdout: Stdout::Capture,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        out.stdout_utf8().lines().map(str::to_string).collect::<Vec<_>>()
    };

    // A real instant rather than the epoch, which is the point: 1970 breaks anything that
    // validates a date.
    let chosen = run(1_709_251_200, 42).await;
    assert_eq!(field(&chosen, "wall"), "1709251200", "{chosen:?}");

    // A different seed is a different stream, and the same seed is the same one.
    let other = run(1_709_251_200, 7).await;
    assert_ne!(field(&chosen, "random"), field(&other, "random"));
    let again = run(1_709_251_200, 42).await;
    assert_eq!(field(&chosen, "random"), field(&again, "random"));

    // Unoffered is the epoch and a seed of nothing -- *nobody chose this* rather than something
    // plausible, and the capability's own default rather than a field defaulted elsewhere.
    let unchosen = rt
        .run_process(
            &image,
            ProcessRequest { policy: mute(), stdout: Stdout::Capture, ..Default::default() },
        )
        .await
        .unwrap();
    let lines: Vec<String> = unchosen.stdout_utf8().lines().map(str::to_string).collect();
    assert_eq!(field(&lines, "wall"), "0", "{lines:?}");
}

/// The boundary that was never in question, kept here because this is where someone would look.
#[tokio::test]
async fn the_network_and_the_filesystem_stay_closed() {
    let seen = probe(mute()).await;
    assert_eq!(field(&seen, "socket"), "PermissionDenied", "{seen:?}");
    assert_eq!(field(&seen, "cwd"), "NotFound", "{seen:?}");
}

/// **No capability implies another.**
///
/// `std::fs` imports the wall clock for file timestamps, which looked like it would force a
/// filesystem grant to carry a clock grant with it. It does not, because withholding a clock
/// hands over a frozen one rather than removing the interface: a run granted a directory and no
/// clock reads real files whose timestamps happen to be constant.
#[tokio::test]
async fn a_directory_grant_carries_no_clock_with_it() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    std::fs::write(dir.path().join("in.txt"), "granted\n").unwrap();

    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("dir")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: vec!["read".into(), "/work/in.txt".into()],
                offers: Offers::default().with(
                    caps::MOUNTS,
                    vec![Mount {
                        host_path: dir.path().to_path_buf(),
                        guest_path: "/work".into(),
                        mode: microbe::policy::Mode::Read,
                    }],
                ),
                // The filesystem, and deliberately neither clock.
                policy: mute()
                    .with_args()
                    .with_dirs([(dir.path().to_string_lossy(), microbe::policy::Mode::Read)]),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(out.exit, Exit::Ok, "stderr: {}", out.stderr_utf8());
    assert_eq!(out.stdout_utf8(), "ok: granted\n\n");
}
