//! A streaming filter: `func(input-stream, output-stream, output-stream) -> result<_, u8>`.
//!
//! Not a kind of microbe -- a shape. It is reached by resolving an entry like any other, and
//! what makes it stream is that its signature declares three handles instead of a `string`. The
//! facts here are the ones only a real call can establish: that the handles arrive usable, that
//! a status comes back as a value rather than through `wasi:cli/exit`, and that a withheld
//! `stdio` still produces a well-formed call rather than a refusal the signature cannot express.

use microbe::caps;
use microbe::policy::Verdict;
use microbe::process::Offers;
use microbe::{Entry, Exit, Image, Policy, ProcessOutcome, ProcessRequest, Runtime, Stdin};

fn runtime() -> Runtime {
    Runtime::new().expect("building the runtime")
}

/// Driving the tool export by name, which is all there is to it now that there is no flavor.
async fn tool_run(
    rt: &Runtime,
    image: &Image,
    req: ProcessRequest,
) -> wasmtime::Result<ProcessOutcome> {
    rt.run_projected(image, &Entry::parse("microbe:abi/tool#run").unwrap(), req).await
}

#[tokio::test]
async fn a_three_handle_signature_is_what_makes_it_stream() {
    // The signature decides, and nothing else is consulted. The control is a program, whose
    // `func() -> result<_, _>` must land on a different row of the same table.
    let rt = runtime();
    let filter = rt.load_file(microbe_fixtures::fixture("filter")).unwrap();
    let program = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();

    let shape = |image: &Image, entry: &str| {
        let sig = rt.signature(image, &Entry::parse(entry).unwrap()).unwrap();
        microbe::shape::project(&sig).expect("a shape").feed
    };

    assert_eq!(shape(&filter, "microbe:abi/tool#run"), microbe::shape::Feed::Streams);
    assert_eq!(shape(&program, "wasi:cli/run#run"), microbe::shape::Feed::Nothing);
}

#[tokio::test]
async fn a_filter_reads_the_handle_it_was_passed_and_writes_the_one_it_was_given() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("filter")).unwrap();

    let out = tool_run(
        &rt,
        &image,
        ProcessRequest { stdin: Stdin::Bytes(b"quiet".to_vec()), ..Default::default() },
    )
    .await
    .unwrap();

    assert_eq!(out.exit, Exit::Ok, "stderr: {}", out.stderr_utf8());
    assert_eq!(out.stdout_utf8(), "QUIET");
    // The guest's own count, which it could only have got by reading the stream to its end.
    assert_eq!(out.stderr_utf8().trim(), "shouted 5 bytes");
}

#[tokio::test]
async fn a_filter_is_not_held_to_what_fits_in_memory() {
    // The reason the streams are handles and not a `list<u8>`: this is more input than the
    // guest's default heap, pulled and pushed a chunk at a time.
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("filter")).unwrap();
    let big = vec![b'a'; 4 << 20];

    let out = tool_run(
        &rt,
        &image,
        ProcessRequest { stdin: Stdin::Bytes(big.clone()), ..Default::default() },
    )
    .await
    .unwrap();

    assert_eq!(out.exit, Exit::Ok, "stderr: {}", out.stderr_utf8());
    assert_eq!(out.stdout.len(), big.len());
    assert!(out.stdout.iter().all(|b| *b == b'A'), "every byte came through upper-cased");
    assert!(!out.stdout_truncated);
}

#[tokio::test]
async fn a_filter_denied_its_streams_reads_end_of_input_and_writes_nowhere() {
    // The signature cannot fail, so a withheld `stdio` has to arrive as the empty state rather
    // than as a refusal: input already at its end, output accepted and dropped. The run still
    // completes, which is the point -- nothing about the call shape depends on the grant.
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("filter")).unwrap();

    let out = tool_run(
        &rt,
        &image,
        ProcessRequest {
            stdin: Stdin::Bytes(b"loud".to_vec()),
            policy: Policy::pure(),
            ..Default::default()
        },
    )
    .await
    .unwrap();

    assert_eq!(out.exit, Exit::Ok, "stderr: {}", out.stderr_utf8());
    assert!(out.stdout.is_empty(), "stdout leaked: {:?}", out.stdout_utf8());
    assert!(out.stderr.is_empty(), "stderr leaked: {:?}", out.stderr_utf8());
    let denied: Vec<_> = out.audit.iter().filter(|e| e.verdict != Verdict::Allow).collect();
    assert!(denied.iter().any(|e| e.cap.is(caps::STDIO)), "audit: {:?}", out.audit);

    // And the INPUT was withheld too, which the above cannot see: a guest handed real bytes
    // with nowhere to put them looks exactly like one handed none. `status` reports what it
    // read through its exit value, which no output stream carries, so a denied stdin that was
    // nonetheless handed over shows up here and only here.
    let status = rt.load_file(microbe_fixtures::fixture("status")).unwrap();
    let out = tool_run(
        &rt,
        &status,
        ProcessRequest {
            stdin: Stdin::Bytes(b"7".to_vec()),
            policy: Policy::pure(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(out.exit, Exit::Ok, "it read input it was not granted");

    // The same question for the OTHER route, which a streaming signature also owns. An
    // instance stdin bound to the source the handles read would be the cursor race the
    // ownership rule removes, and under a withheld grant it would additionally be input
    // reaching the guest through the door the grant closed. Capture mode cannot see either --
    // the bytes land in a buffer nobody reads -- so `chatter` says it through its exit value,
    // ending with 251 if `std::io::stdin` yields anything at all.
    let chatter = rt.load_file(microbe_fixtures::fixture("chatter")).unwrap();
    let out = tool_run(
        &rt,
        &chatter,
        ProcessRequest {
            stdin: Stdin::Bytes(b"7".to_vec()),
            policy: Policy::pure(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert_eq!(out.exit, Exit::Ok, "the instance's stdin was bound to the source the handles read");

    // And the control, without which the above proves only that nothing was granted: the same
    // image under a grant that gives it everything must still find its other route empty,
    // because what withholds it there is the signature and not the policy.
    let granted = tool_run(
        &rt,
        &chatter,
        ProcessRequest { stdin: Stdin::Bytes(b"7".to_vec()), ..Default::default() },
    )
    .await
    .unwrap();
    assert_eq!(granted.exit, Exit::Ok, "a granted run's instance stdin saw the handles' input");
    assert!(granted.stdout_utf8().contains("handle read:"), "{}", granted.stdout_utf8());
}

#[tokio::test]
async fn the_signature_owns_the_streams_and_std_gets_what_is_left() {
    // **The rule that replaced `dup(2)`.** These two routes used to be views of one cursor,
    // which worked but meant a guest could reach the same bytes twice and a `println!` could
    // interleave with the answer. Now the signature wins: the handles own stdin and stdout, so
    // `std::io::stdin()` sees end-of-input and `println!` is routed to stderr -- visible, but
    // never mistaken for output.
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("chatter")).unwrap();

    let out = tool_run(
        &rt,
        &image,
        ProcessRequest { stdin: Stdin::Bytes(b"HEAD-and-the-tail".to_vec()), ..Default::default() },
    )
    .await
    .unwrap();

    let (stdout, stderr) = (out.stdout_utf8(), out.stderr_utf8());
    // The handle got the input, all of it, and its writes are the only thing on stdout.
    assert!(stdout.contains(r#"handle read: "HEAD-""#), "the handle took five: {stdout:?}");
    assert!(
        !stdout.contains("std::io::stdin read"),
        "a println reached stdout and could corrupt a result: {stdout:?}"
    );
    // The guest's own print is not lost -- it went to stderr, where it cannot be mistaken for
    // the answer.
    assert!(stderr.contains("std::io::stdin read:"), "the println vanished: {stderr:?}");
    assert!(
        stderr.contains(r#"std::io::stdin read: """#),
        "std should see end-of-input, not a second helping: {stderr:?}"
    );
    assert!(stderr.contains("handle-stderr"), "the handle did not land: {stderr:?}");
    assert!(stderr.contains("eprintln"), "eprintln did not land: {stderr:?}");
}

#[tokio::test]
async fn a_filter_that_panics_says_why() {
    // The sharpest case for joining the output routes, because the guest author chose no route:
    // Rust's panic handler writes to `wasi:cli/stderr`. Leaving that unwired makes a filter that
    // panicked indistinguishable from one that failed in silence.
    let rt = runtime();
    let chatter = rt.load_file(microbe_fixtures::fixture("chatter")).unwrap();

    let out = tool_run(
        &rt,
        &chatter,
        ProcessRequest { stdin: Stdin::Bytes(b"panic".to_vec()), ..Default::default() },
    )
    .await
    .unwrap();

    assert!(matches!(out.exit, Exit::Trap(_)), "a panic is a trap, got {:?}", out.exit);
    assert!(
        out.stderr_utf8().contains("chatter panicked as instructed"),
        "the panic message was thrown away: {:?}",
        out.stderr_utf8()
    );

    // CONTROL, and the risk the wiring introduces: the instance's stderr must be wired inside
    // the gate and not beside it, or a panic message is a way out of a denied grant. (This run
    // never reaches the panic -- its input end is empty, so it reads no instruction -- which is
    // itself the withheld state working.)
    let denied = tool_run(
        &rt,
        &chatter,
        ProcessRequest {
            stdin: Stdin::Bytes(b"panic".to_vec()),
            policy: Policy::pure(),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(denied.stderr.is_empty(), "stderr leaked under a denied grant");
}

#[tokio::test]
async fn a_filter_is_granted_and_audited_exactly_as_a_program_is() {
    // Both rungs go through one preparation, so the audit a filter produces is the audit a
    // program produces. If that ever stopped being true there would be two places authority is
    // decided, which is the thing the shared path exists to prevent.
    let rt = runtime();
    let filter = rt.load_file(microbe_fixtures::fixture("filter")).unwrap();
    let program = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();
    let request = || ProcessRequest {
        offers: Offers::default().with(caps::VARS, vec![("GREETING".into(), "hi".into())]),
        policy: Policy::tool().with_env_keys(["GREETING"]).granting("wall-clock"),
        ..Default::default()
    };

    let from_filter = tool_run(&rt, &filter, request()).await.unwrap();
    let from_program = rt.run_process(&program, request()).await.unwrap();

    let caps = |o: &microbe::process::ProcessOutcome| {
        let mut v: Vec<_> = o.audit.iter().map(|e| (e.cap.clone(), e.verdict)).collect();
        v.sort_by_key(|(c, _)| format!("{c:?}"));
        v
    };
    assert_eq!(caps(&from_filter), caps(&from_program));
}

#[tokio::test]
async fn a_filters_status_comes_back_as_a_value_not_through_an_exit_call() {
    // Rung 1 needs `wasi:cli/exit` to carry a number at all; rung 2 returns one. The `status`
    // fixture ends with whatever number it was given, so the whole mapping is reachable --
    // including `err(0)`, which is a declared failure that named no code and must not be read
    // back as success. Zero is said with `ok`, and the empty input is the case that says it.
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("status")).unwrap();
    let ends_with = async |input: &str| {
        tool_run(
            &rt,
            &image,
            ProcessRequest { stdin: Stdin::Bytes(input.into()), ..Default::default() },
        )
        .await
        .unwrap()
        .exit
    };

    assert_eq!(ends_with("").await, Exit::Ok, "`ok` is the only way to say zero");
    assert_eq!(ends_with("0").await, Exit::Failed, "`err(0)` is a failure, not a success");
    assert_eq!(ends_with("0").await.code(), 1);
    assert_eq!(ends_with("7").await, Exit::Code(7));
    assert_eq!(ends_with("7").await.code(), 7);
    assert_eq!(ends_with("255").await, Exit::Code(255));
}

#[tokio::test]
async fn driving_a_program_as_a_filter_is_refused_before_it_runs() {
    // Not a guess and not a trap: the image does not export the interface, so there is nothing
    // to call and the caller is told which rung it picked wrongly.
    let rt = runtime();
    let program = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();

    let err = tool_run(&rt, &program, ProcessRequest::default()).await.unwrap_err();

    let text = format!("{err:#}");
    assert!(text.contains("microbe:abi/tool"), "unhelpful refusal: {text}");
}
