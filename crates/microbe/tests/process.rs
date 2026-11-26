//! Process-flavor acceptance tests: the guest behaves like a program, and every way the host can
//! stop it is a distinct, reported outcome.

use std::time::Duration;

use microbe::capability::Cap;
use microbe::caps;
use microbe::policy::Verdict;
use microbe::process::Offers;
use microbe::{Exit, Limits, Policy, ProcessRequest, Runtime, Stdin, Stdout};

fn runtime() -> Runtime {
    Runtime::new().expect("building the runtime")
}

#[tokio::test]
async fn a_granted_run_sees_stdin_args_and_writes_both_streams() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: vec!["one".into(), "two".into()],
                stdin: Stdin::Bytes(b"world".to_vec()),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(out.exit, Exit::Ok, "stderr: {}", out.stderr_utf8());
    assert_eq!(out.stdout_utf8(), "hello: world");
    assert_eq!(out.stderr_utf8().trim(), "args: one,two");
    assert!(!out.stdout_truncated);
}

#[tokio::test]
async fn the_same_image_runs_with_no_authority_at_all() {
    // The point of the design: one binary, different grants. Nothing is wired, so nothing is
    // reachable -- and the run still completes rather than failing to load.
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: vec!["one".into()],
                stdin: Stdin::Bytes(b"world".to_vec()),
                policy: Policy::pure(),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(out.exit, Exit::Ok);
    assert!(out.stdout.is_empty(), "stdout leaked: {:?}", out.stdout_utf8());
    let denied: Vec<_> = out.audit.iter().filter(|e| e.verdict != Verdict::Allow).collect();
    assert!(denied.iter().any(|e| e.cap.is(caps::STDIO)), "audit: {:?}", out.audit);
    assert!(denied.iter().any(|e| e.cap.is(caps::ARGS)), "audit: {:?}", out.audit);
}

#[tokio::test]
async fn an_environment_variable_is_granted_by_name() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                offers: Offers::default().with(
                    caps::VARS,
                    vec![("GRANTED".into(), "yes".into()), ("SECRET".into(), "no".into())],
                ),
                policy: Policy::tool().with_env_keys(["GRANTED"]),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(out.exit, Exit::Ok);
    let verdicts: Vec<_> = out
        .audit
        .iter()
        .filter_map(|e| match &e.cap {
            c if c.is(caps::ENV) => Some((c.subject.as_deref().unwrap_or_default(), e.verdict)),
            _ => None,
        })
        .collect();
    assert_eq!(verdicts, vec![("GRANTED", Verdict::Allow), ("SECRET", Verdict::Deny)]);
}

/// Authority is per capability, not a profile. A microbe can be given its streams and refused its
/// arguments, which is the whole point of granting by name rather than by role.
#[tokio::test]
async fn one_capability_can_be_granted_while_another_is_refused() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: vec!["one".into(), "two".into()],
                stdin: Stdin::Bytes(b"world".to_vec()),
                stdout: Stdout::Capture,
                stderr: Stdout::Capture,
                policy: Policy::pure().with_stdio(),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(out.exit, Exit::Ok);
    // The streams it was granted carry its output ...
    assert_eq!(out.stdout_utf8(), "hello: world");
    // ... and the arguments it was not granted are simply not there, with the guest none the wiser.
    assert!(out.stderr_utf8().contains("args: \n"), "stderr: {:?}", out.stderr_utf8());

    let verdict = |c: &Cap| out.audit.iter().find(|e| &e.cap == c).map(|e| e.verdict);
    assert_eq!(verdict(&Cap::bare(caps::STDIO)), Some(Verdict::Allow));
    assert_eq!(verdict(&Cap::bare(caps::ARGS)), Some(Verdict::Deny));
}

/// A refusal says which capability it refused, in section 5's vocabulary, so an operator reading
/// an audit is told what was asked for and not merely that something was.
#[tokio::test]
async fn a_refusal_records_what_it_refused() {
    use microbe_core::token::Reason;

    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                offers: Offers::default().with(caps::VARS, vec![("SECRET".into(), "no".into())]),
                policy: Policy::pure(),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    let reason = |c: &Cap| out.audit.iter().find(|e| &e.cap == c).and_then(|e| e.reason.clone());
    // A capability held at all is the question for stdio, so the refusal names the capability.
    assert_eq!(reason(&Cap::bare(caps::STDIO)), Some(Reason::Capability("stdio".into())));
    // `env` is not held either, so the same answer -- naming the field would describe a comparison
    // against a restriction that is not there to compare against.
    assert_eq!(reason(&caps::Env::of("SECRET")), Some(Reason::Capability("env".into())));
    // An allowed check has nothing to report, and a refused one always does -- the two halves of
    // the same claim, which is why they are asserted together rather than over the whole audit.
    let allowed = rt
        .run_process(&image, ProcessRequest { policy: Policy::tool(), ..Default::default() })
        .await
        .unwrap();
    assert!(!allowed.audit.is_empty());
    for e in &allowed.audit {
        assert_eq!(
            e.reason.is_none(),
            e.verdict == Verdict::Allow,
            "{:?} carries the wrong reason",
            e.cap
        );
    }
}

/// **A granted variable's value actually reaches the guest, and an ungranted one is not there.**
///
/// The audit saying *allow* only proves the host decided to allow it. This is the half that is
/// observed from inside: a check that passed and a value that was never wired would satisfy every
/// other test here, and it would be exactly the bug worth catching.
#[tokio::test]
async fn a_granted_variable_arrives_and_an_ungranted_one_is_absent() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("env")).unwrap();

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                offers: Offers::default().with(
                    caps::VARS,
                    vec![("GRANTED".into(), "yes".into()), ("SECRET".into(), "no".into())],
                ),
                stdout: Stdout::Capture,
                policy: Policy::tool().with_env_keys(["GRANTED"]),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(out.exit, Exit::Ok);
    // The whole listing, so nothing can hide in it: one variable, with its value, and no other.
    assert_eq!(out.stdout_utf8(), "GRANTED=yes\ntotal: 1\n");
}

/// And with nothing granted the guest's environment is empty rather than the host's.
#[tokio::test]
async fn an_ungranted_environment_is_empty_not_inherited() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("env")).unwrap();

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                offers: Offers::default().with(caps::VARS, vec![("SECRET".into(), "no".into())]),
                stdout: Stdout::Capture,
                policy: Policy::pure().with_stdio(),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(out.stdout_utf8(), "total: 0\n");
}

/// The narrowing one, which is the interesting half: `env` IS granted, and a name outside the
/// grant is refused against the field rather than against the capability.
#[tokio::test]
async fn a_name_outside_a_granted_field_is_refused_against_that_field() {
    use microbe_core::token::Reason;

    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                offers: Offers::default().with(
                    caps::VARS,
                    vec![("GRANTED".into(), "yes".into()), ("SECRET".into(), "no".into())],
                ),
                policy: Policy::tool().with_env_keys(["GRANTED"]),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    let reason = |c: &Cap| out.audit.iter().find(|e| &e.cap == c).and_then(|e| e.reason.clone());
    assert_eq!(reason(&caps::Env::of("GRANTED")), None);
    assert_eq!(reason(&caps::Env::of("SECRET")), Some(Reason::Field("env".into(), "names".into())),);
}

// A stock Rust guest cannot report a numeric exit status: the `wasi:cli/exit` interface that
// Rust's std imports is `exit: func(status: result)`, so `std::process::exit(3)` collapses to
// plain failure on the way out. Carrying a real code needs the `exit-with-code` interface,
// which the host offers and the guest SDK will import. Until then this is the honest contract.
#[tokio::test]
async fn a_stock_rust_guest_can_only_report_success_or_failure() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();

    let out = rt
        .run_process(&image, ProcessRequest { args: vec!["exit=3".into()], ..Default::default() })
        .await
        .unwrap();

    assert_eq!(out.exit, Exit::Code(1));
    assert_eq!(out.exit.code(), 1);
}

#[tokio::test]
async fn captured_output_is_truncated_at_the_ceiling_without_killing_the_guest() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                stdin: Stdin::Bytes(vec![b'x'; 4096]),
                stdout: Stdout::Capture,
                limits: Limits { output: 16, ..Default::default() },
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(out.exit, Exit::Ok, "a verbose guest must not be killed for it");
    assert_eq!(out.stdout.len(), 16);
    assert!(out.stdout_truncated);
}

#[tokio::test]
async fn a_spinning_guest_is_stopped_by_the_wall_clock() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("spin")).unwrap();

    let started = std::time::Instant::now();
    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                limits: Limits {
                    wall: Duration::from_millis(200),
                    fuel: None,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(out.exit, Exit::Timeout);
    assert!(started.elapsed() < Duration::from_secs(2), "took {:?}", started.elapsed());
}

#[tokio::test]
async fn a_spinning_guest_is_stopped_by_its_fuel_budget() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("spin")).unwrap();

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                limits: Limits {
                    wall: Duration::from_secs(30),
                    fuel: Some(10_000_000),
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(out.exit, Exit::OutOfFuel);
    assert!(out.fuel_used.unwrap() >= 10_000_000);
}

#[tokio::test]
async fn a_memory_hog_is_stopped_at_its_ceiling() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("hog")).unwrap();

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                limits: Limits { memory: 32 << 20, ..Default::default() },
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(out.exit, Exit::MemoryLimit, "stdout: {}", out.stdout_utf8());
}

/// **The table ceiling is reached by an ordinary guest**, because a table's *initial* size goes
/// through the same growth hook its growth would: a stock Rust component needs a few hundred
/// function references and is refused below that. No guest has to be written to grow a table on
/// purpose for this ceiling to be the one that stops a run.
#[tokio::test]
async fn a_table_larger_than_its_ceiling_stops_the_run() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();

    let refused = rt
        .run_process(
            &image,
            ProcessRequest {
                limits: Limits { table_elements: 8, ..Default::default() },
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(refused.exit, Exit::TableLimit, "stdout: {}", refused.stdout_utf8());
    assert_eq!(refused.exit.code(), 74, "a host-imposed stop needs its own code");

    // The control. Without it this passes for a host that refuses every run, and the ceiling
    // would be proving nothing about tables.
    let allowed = rt
        .run_process(&image, ProcessRequest { stdout: Stdout::Capture, ..Default::default() })
        .await
        .unwrap();
    assert_eq!(allowed.exit, Exit::Ok, "the same image under the default ceiling");
}

/// **The instance ceiling is an admission check, not a budget.** A component's instance count is
/// fixed by how it was built, so the answer comes at instantiation: the run never starts, which
/// is a different outcome from a guest that started and trapped, and gets its own code.
#[tokio::test]
async fn an_image_needing_more_instances_than_its_ceiling_never_starts() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();

    let refused = rt
        .run_process(
            &image,
            ProcessRequest {
                limits: Limits { instances: 1, ..Default::default() },
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    match &refused.exit {
        Exit::Uninstantiable(why) => {
            assert!(why.contains("instance"), "the message has to name the quantity: {why}")
        }
        other => panic!("expected a refusal to instantiate, got {other:?}"),
    }
    assert_eq!(refused.exit.code(), 75);
    assert!(refused.stdout.is_empty(), "it produced output, so it did run");
}

/// How deep a guest may recurse before the host stops it, measured rather than asserted from the
/// setting: the fixture reports its depth as it descends, and the deeper ceiling has to reach
/// further. A ceiling that was configured but not enforced passes every check except this one.
///
/// It is the **runtime's** ceiling and not the run's, because wasmtime's `max_wasm_stack` is
/// engine configuration -- hence two runtimes rather than two `Limits`.
///
/// **This test also proves the host survives.** A guest ceiling that left no room for the host
/// code running on the same fiber used to abort the process outright, SIGABRT and no trap, which
/// in a test suite looks like the binary vanishing. 2 MiB is the size that did it.
#[tokio::test]
async fn the_depth_a_guest_may_reach_is_the_runtimes_to_set() {
    async fn deepest(stack: usize) -> (Exit, u64) {
        let rt = Runtime::builder().stack(stack).build().expect("building the runtime");
        let image = rt.load_file(microbe_fixtures::fixture("recurse")).unwrap();
        let out = rt
            .run_process(
                &image,
                ProcessRequest {
                    args: vec!["deep".to_string()],
                    policy: Policy::pure().with_args().with_stdio(),
                    stdout: Stdout::Capture,
                    stderr: Stdout::Capture,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let reached = out
            .stderr_utf8()
            .lines()
            .filter_map(|l| l.strip_prefix("depth ").and_then(|d| d.parse::<u64>().ok()))
            .next_back()
            .unwrap_or(0);
        (out.exit, reached)
    }

    let (shallow_exit, shallow) = deepest(512 << 10).await;
    let (deep_exit, deep) = deepest(2 << 20).await;

    for exit in [&shallow_exit, &deep_exit] {
        match exit {
            Exit::Trap(m) => assert!(m.contains("call stack exhausted"), "{m}"),
            other => panic!("expected the stack to run out, got {other:?}"),
        }
    }
    assert!(deep > shallow, "a bigger stack reached {deep}, no deeper than {shallow}");
}

#[tokio::test]
async fn a_guest_using_its_streams_explicitly_can_carry_a_real_exit_code() {
    // Reaching for `wasi:cli/exit`'s `exit-with-code` rather than `std::process::exit` is what
    // makes a numeric status survive. The interface is a capability like any other: the guest
    // imports it, the host provides it.
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("streams")).unwrap();

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: vec!["code=7".into()],
                stdin: Stdin::Bytes(b"hello brokered world".to_vec()),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(out.exit, Exit::Code(7), "stderr: {}", out.stderr_utf8());
    assert_eq!(out.stdout_utf8(), "HELLO BROKERED WORLD");
    assert_eq!(out.stderr_utf8().trim(), "shouted 20 bytes");
}

#[tokio::test]
async fn a_guest_denied_its_streams_reads_end_of_input_immediately() {
    // The honest shape of a denied WASI capability: not a refusal the guest can report, just a
    // stream with nothing in it and nowhere to write.
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("streams")).unwrap();

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                stdin: Stdin::Bytes(b"hello".to_vec()),
                policy: Policy::pure(),
                ..Default::default()
            },
        )
        .await
        .unwrap();

    assert_eq!(out.exit, Exit::Ok);
    assert!(out.stdout.is_empty(), "stdout leaked: {}", out.stdout_utf8());
}
