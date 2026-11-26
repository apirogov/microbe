//! `microbe:abi/introspect`: a run asking what it holds.
//!
//! The claim worth testing is not that the list is non-empty -- it is that **the list and the
//! refusals cannot disagree**. A second list, kept beside the policy and updated by hand, would
//! pass a test that only checked the list was plausible, and would then tell a guest it holds
//! something the next call refuses. So the test compares the two.

use microbe::caps;
use microbe::policy::{self, Mode};
use microbe::process::Offers;
use microbe::{Exit, Policy, ProcessRequest, Runtime, Stdout, Verdict};

fn runtime() -> Runtime {
    Runtime::new().expect("building the runtime")
}

struct Asked {
    /// What the guest was told it holds.
    granted: Vec<String>,
    digest: String,
    lines: Vec<String>,
    audit: Vec<microbe::policy::AuditEntry>,
}

async fn ask(policy: Policy, env: Vec<(String, String)>, mounts: Vec<microbe::Mount>) -> Asked {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("asks")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                policy,
                offers: Offers::default().with(caps::VARS, env).with(caps::MOUNTS, mounts),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(out.exit, Exit::Ok, "stderr: {}", out.stderr_utf8());

    let lines: Vec<String> = out.stdout_utf8().lines().map(str::to_string).collect();
    let field = |label: &str| {
        lines
            .iter()
            .find_map(|l| l.strip_prefix(&format!("{label}: ")))
            .unwrap_or_else(|| panic!("no {label} line in {lines:?}"))
            .to_string()
    };
    let granted = field("granted");
    Asked {
        granted: if granted.is_empty() {
            Vec::new()
        } else {
            granted.split(',').map(str::to_string).collect()
        },
        digest: field("digest"),
        lines,
        audit: out.audit.clone(),
    }
}

/// A run is told what it holds, by the names a grant uses.
#[tokio::test]
async fn a_run_can_ask_what_it_holds() {
    let asked = ask(Policy::pure().with_stdio(), vec![], vec![]).await;
    assert_eq!(asked.granted, ["stdio"], "{:?}", asked.lines);
}

/// **What it is told and what it is refused cannot disagree.**
///
/// For every capability the audit refused *at the capability level* -- not granted at all -- the
/// list must not name it; and for every capability the audit allowed, the list must. One policy
/// answers both, which is why this holds rather than being maintained.
#[tokio::test]
async fn the_list_agrees_with_every_refusal() {
    use microbe_core::token::Reason;

    let dir = tempfile::TempDir::new().expect("temp dir");
    let policy = Policy::pure()
        .with_stdio()
        .granting(policy::WALL_CLOCK)
        .with_env_keys(["GRANTED"])
        .with_dirs([(dir.path().to_string_lossy(), Mode::Read)]);

    let asked = ask(
        policy,
        vec![("GRANTED".into(), "yes".into()), ("SECRET".into(), "no".into())],
        vec![microbe::Mount {
            host_path: dir.path().to_path_buf(),
            guest_path: "/work".into(),
            mode: Mode::Read,
        }],
    )
    .await;

    for e in &asked.audit {
        let name = e.cap.name.to_string();
        match (e.verdict, &e.reason) {
            // Refused because the capability is not held at all: it must not be in the list.
            (Verdict::Deny, Some(Reason::Capability(_))) => assert!(
                !asked.granted.contains(&name),
                "told it holds {name}, then refused it for not holding it: {:?}",
                asked.granted
            ),
            // Allowed: it is held, so the list must say so.
            (Verdict::Allow, _) => assert!(
                asked.granted.contains(&name),
                "allowed {name} without telling it: {:?}",
                asked.granted
            ),
            // Refused on a field: the capability IS held, and the list rightly names it.
            _ => {}
        }
    }

    // And the fixture exercises both branches, or the loop above proves nothing.
    assert!(asked.audit.iter().any(|e| e.verdict == Verdict::Allow));
    assert!(asked.audit.iter().any(|e| e.verdict == Verdict::Deny));
    assert!(asked.granted.len() > 2, "too thin a grant to be a test: {:?}", asked.granted);
}

/// Sorted, so two runs holding the same authority answer identically.
#[tokio::test]
async fn the_list_is_sorted() {
    let asked =
        ask(Policy::pure().granting(policy::RANDOM).with_stdio().with_args(), vec![], vec![]).await;
    let mut sorted = asked.granted.clone();
    sorted.sort();
    assert_eq!(asked.granted, sorted, "{:?}", asked.granted);
}

/// **Asking is not a capability**, so it is answered under a policy that grants nothing at all --
/// and it never appears in the list, having conferred nothing.
#[tokio::test]
async fn asking_is_not_itself_a_capability() {
    // Streams only, so the answer can be read at all; the point is that `introspect` was never
    // granted and answered anyway.
    let asked = ask(Policy::pure().with_stdio(), vec![], vec![]).await;
    assert!(!asked.granted.iter().any(|c| c.contains("introspect")), "{:?}", asked.granted);
    assert!(!asked.digest.is_empty());
}

/// The digest it reports is the identity everything else names the image by, not one of its own.
#[tokio::test]
async fn the_digest_it_reports_is_the_image_identity() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("asks")).unwrap();
    let asked = ask(Policy::pure().with_stdio(), vec![], vec![]).await;
    assert!(
        image.digest_hex().starts_with(&asked.digest),
        "{} vs {}",
        image.digest_hex(),
        asked.digest
    );
}

/// **A run can ask what it is held to**, which is how a microbe that knows its own floor stops on
/// its first instruction rather than dying halfway -- the thing that makes a manifest's silence
/// about quantities workable (D36).
#[tokio::test]
async fn a_run_can_ask_what_it_is_held_to() {
    use std::time::Duration;

    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("asks")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                policy: Policy::pure().with_stdio(),
                stdout: Stdout::Capture,
                limits: microbe::Limits {
                    memory: 32 * 1024 * 1024,
                    wall: Duration::from_secs(3),
                    fuel: Some(5_000_000),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(out.exit, Exit::Ok, "stderr: {}", out.stderr_utf8());

    let seen = out.stdout_utf8();
    // The limits it was actually given, in the units the interface declares.
    assert!(seen.contains("allows memory: 33554432"), "{seen}");
    assert!(seen.contains("allows fuel: 5000000"), "{seen}");
    // Milliseconds the run MAY TAKE -- a duration, never an instant, so no reading of it says
    // what day it is.
    assert!(seen.contains("allows elapsed: 3000"), "{seen}");
}

/// Unmetered fuel is reported as unbounded rather than as a number that was never a limit.
#[tokio::test]
async fn an_unmetered_quantity_is_reported_as_unbounded() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("asks")).unwrap();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                policy: Policy::pure().with_stdio(),
                stdout: Stdout::Capture,
                limits: microbe::Limits { fuel: None, ..Default::default() },
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(out.stdout_utf8().contains("allows fuel: unbounded"), "{}", out.stdout_utf8());
}

/// **A bound tells no time**, which is why exposing it costs the clock capability nothing: two
/// reads of a constant agree. A *balance* would be a monotonic clock, and is not built.
#[tokio::test]
async fn a_bound_is_a_constant_and_so_measures_no_interval() {
    let first = ask(Policy::pure().with_stdio(), vec![], vec![]).await;
    let second = ask(Policy::pure().with_stdio(), vec![], vec![]).await;
    let allows = |a: &Asked| {
        a.lines.iter().filter(|l| l.starts_with("allows ")).cloned().collect::<Vec<_>>()
    };
    assert!(!allows(&first).is_empty(), "{:?}", first.lines);
    assert_eq!(allows(&first), allows(&second), "a bound changed between runs");
}

/// The worked example the capability exists for: the guest does something different because it
/// asked, rather than printing a withheld clock's constant as though it were the time.
#[tokio::test]
async fn a_run_degrades_on_purpose_when_it_was_told_it_has_no_clock() {
    let without = ask(Policy::pure().with_stdio(), vec![], vec![]).await;
    assert!(
        without
            .lines
            .iter()
            .any(|l| l == "at: unknown -- no wall-clock, so this report is not timestamped"),
        "{:?}",
        without.lines
    );

    let with = ask(Policy::pure().with_stdio().granting(policy::WALL_CLOCK), vec![], vec![]).await;
    let at = with.lines.iter().find_map(|l| l.strip_prefix("at: ")).expect("an at line");
    assert!(at.parse::<u64>().unwrap() > 1_700_000_000, "not a plausible instant: {at}");
}
