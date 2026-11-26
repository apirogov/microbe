//! Microbes composed with live pipes between them.
//!
//! The claim under test is not "two microbes can run in order" -- capturing one's output and
//! handing the bytes to the next already did that. It is that **nothing is materialised**: the
//! producer and the consumer run at the same time and bytes cross while both are going, so a
//! pipeline carries more than the host would ever hold and more than the run's output ceiling
//! would ever allow.
//!
//! That is why the volume test below is the important one. A pipeline of two short strings
//! passes whether or not anything streams.

use microbe::pipeline::Stage;
use microbe::{Entry, Exit, Limits, Policy, ProcessRequest, Runtime, Stdin, Stdout};

fn runtime() -> Runtime {
    Runtime::new().expect("building the runtime")
}

fn block_on<F: Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("reactor")
        .block_on(f)
}

/// A stage that captures its own stderr and is granted its streams.
fn stage(rt: &Runtime, fixture: &str, entry: &str, stdin: Stdin, stdout: Stdout) -> Stage {
    let image = rt.load_file(microbe_fixtures::fixture(fixture)).expect("loading");
    Stage::new(
        image,
        Entry::parse(entry).unwrap(),
        ProcessRequest { stdin, stdout, stderr: Stdout::Capture, ..Default::default() },
    )
}

#[test]
fn one_microbe_feeds_the_next() {
    let rt = runtime();
    let stages = vec![
        stage(
            &rt,
            "filter",
            "microbe:abi/tool#run",
            Stdin::Bytes(b"quiet".to_vec()),
            Stdout::Discard,
        ),
        stage(&rt, "filter", "microbe:abi/tool#run", Stdin::Empty, Stdout::Capture),
    ];

    let out = block_on(rt.run_pipeline(stages)).expect("running");

    assert_eq!(out.len(), 2);
    assert_eq!(out[0].exit, Exit::Ok, "stage 0: {}", out[0].stderr_utf8());
    assert_eq!(out[1].exit, Exit::Ok, "stage 1: {}", out[1].stderr_utf8());
    // Upper-cased twice, which only the second stage could have done to the first's output.
    assert_eq!(out[1].stdout_utf8(), "QUIET");
    assert!(out[1].stderr_utf8().contains("shouted 5 bytes"), "{}", out[1].stderr_utf8());
}

#[test]
fn a_pipeline_carries_more_than_the_output_ceiling_would_hold() {
    // **The test the old arrangement could not pass.** Capturing between stages put the whole
    // intermediate result in a `CappedPipe`, so anything past `Limits::output` was silently
    // dropped. Here four megabytes cross a pipe whose buffer is 64 KiB, with both ceilings set
    // far below the volume, and arrive whole.
    let rt = runtime();
    let big = vec![b'a'; 4 << 20];
    let tight = Limits { output: 8 << 20, ..Default::default() };

    let mut first =
        stage(&rt, "filter", "microbe:abi/tool#run", Stdin::Bytes(big.clone()), Stdout::Discard);
    // A ceiling smaller than the data, on the stage that produces it. Nothing may be buffered
    // against it, because nothing is buffered at all.
    first.run.limits = Limits { output: 64 << 10, ..Default::default() };
    let mut second = stage(&rt, "filter", "microbe:abi/tool#run", Stdin::Empty, Stdout::Capture);
    second.run.limits = tight;

    let out = block_on(rt.run_pipeline(vec![first, second])).expect("running");

    assert_eq!(out[0].exit, Exit::Ok, "stage 0: {}", out[0].stderr_utf8());
    assert_eq!(out[1].exit, Exit::Ok, "stage 1: {}", out[1].stderr_utf8());
    assert_eq!(out[1].stdout.len(), big.len(), "the pipeline lost bytes");
    assert!(!out[1].stdout_truncated, "it hit a ceiling it should never have touched");
    assert!(out[1].stdout.iter().all(|b| *b == b'A'), "and every byte went through the guest");
}

#[test]
fn a_projected_result_feeds_the_next_stage_too() {
    // The producer here returns its answer rather than writing it, so the host does the
    // writing -- and has to close the pipe afterwards, or the consumer blocks forever on a
    // producer that already finished.
    let rt = runtime();
    let stages = vec![
        stage(&rt, "greet", "main", Stdin::Bytes(b"world".to_vec()), Stdout::Discard),
        stage(&rt, "filter", "microbe:abi/tool#run", Stdin::Empty, Stdout::Capture),
    ];

    let out = block_on(rt.run_pipeline(stages)).expect("running");

    assert_eq!(out[0].exit, Exit::Ok, "stage 0: {}", out[0].stderr_utf8());
    assert_eq!(out[1].exit, Exit::Ok, "stage 1: {}", out[1].stderr_utf8());
    assert_eq!(out[1].stdout_utf8(), "HELLO, WORLD!");
}

#[test]
fn a_consuming_stage_that_materialises_still_sees_the_end_of_the_pipe() {
    // The other direction: a text-shaped consumer must read the live pipe to EOF to build its
    // one `string` parameter, which it can only do once the producer has closed.
    let rt = runtime();
    let stages = vec![
        stage(
            &rt,
            "filter",
            "microbe:abi/tool#run",
            Stdin::Bytes(b"world".to_vec()),
            Stdout::Discard,
        ),
        stage(&rt, "greet", "main", Stdin::Empty, Stdout::Capture),
    ];

    let out = block_on(rt.run_pipeline(stages)).expect("running");

    assert_eq!(out[0].exit, Exit::Ok, "stage 0: {}", out[0].stderr_utf8());
    assert_eq!(out[1].exit, Exit::Ok, "stage 1: {}", out[1].stderr_utf8());
    assert_eq!(out[1].stdout_utf8(), "hello, WORLD!");
}

#[test]
fn every_stage_is_granted_and_audited_on_its_own() {
    // A pipeline is an arrangement of runs, not a new kind of authority. The second stage here
    // is denied its streams and must come back empty, while the first is unaffected.
    let rt = runtime();
    let mut stages = vec![
        stage(
            &rt,
            "filter",
            "microbe:abi/tool#run",
            Stdin::Bytes(b"quiet".to_vec()),
            Stdout::Discard,
        ),
        stage(&rt, "filter", "microbe:abi/tool#run", Stdin::Empty, Stdout::Capture),
    ];
    stages[1].run.policy = Policy::pure();

    let out = block_on(rt.run_pipeline(stages)).expect("running");

    assert_eq!(out[0].exit, Exit::Ok);
    assert_eq!(out[1].exit, Exit::Ok, "a denied stream is an empty one, not a failure");
    assert!(out[1].stdout.is_empty(), "it wrote through a grant it did not have");
    assert!(
        out[1].audit.iter().any(|e| e.cap.is(microbe::caps::STDIO)
            && e.verdict != microbe::policy::Verdict::Allow),
        "the refusal is on its own audit: {:?}",
        out[1].audit
    );
}

#[test]
fn one_stage_is_just_a_run() {
    let rt = runtime();
    let only = vec![stage(&rt, "greet", "main", Stdin::Bytes(b"world".to_vec()), Stdout::Capture)];

    let out = block_on(rt.run_pipeline(only)).expect("running");

    assert_eq!(out.len(), 1);
    assert_eq!(out[0].stdout_utf8(), "hello, world!");
}

#[test]
fn an_empty_pipeline_is_refused_rather_than_quietly_doing_nothing() {
    let rt = runtime();
    let err = block_on(rt.run_pipeline(Vec::new())).expect_err("refused");
    assert!(format!("{err:#}").contains("at least one stage"), "{err:#}");
}
