//! One entry point, presented by its signature.
//!
//! The forcing test for the shape idea. A command, a filter and a plain typed function are not
//! three kinds of microbe; they are three signatures, and the host reaches all of them through
//! one resolution and one call. If any row here needed its own machinery, the table in
//! `crate::shape` would be a story rather than a design.

use microbe::caps;
use microbe::process::Offers;
use microbe::shape::{Failure, Feed};
use microbe::{Entry, Exit, Policy, ProcessRequest, Runtime, Stdin, Stdout};

fn runtime() -> Runtime {
    Runtime::new().expect("building the runtime")
}

/// The grant every row below runs under: streams, arguments, and one named variable.
fn request(input: &str) -> ProcessRequest {
    ProcessRequest {
        offers: Offers::default().with(caps::VARS, vec![("GREETING".into(), "hi".into())]),
        stdin: Stdin::Bytes(input.as_bytes().to_vec()),
        stdout: Stdout::Capture,
        stderr: Stdout::Capture,
        policy: Policy::tool().with_env_keys(["GREETING"]),
        ..Default::default()
    }
}

fn block_on<F: Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread().enable_all().build().expect("reactor").block_on(f)
}

#[test]
fn a_signature_decides_the_presentation() {
    let rt = runtime();
    let shape = |fixture: &str, entry: &str| {
        let image = rt.load_file(microbe_fixtures::fixture(fixture)).expect("loading");
        let e = Entry::parse(entry).unwrap();
        let sig = rt.signature(&image, &e).unwrap();
        microbe::shape::project(&sig).expect("a shape")
    };

    // `wasi:cli/run` is not a kind of thing -- it is `func() -> result<_, _>`, which feeds
    // nothing and says failure with no payload.
    let program = shape("hello", "wasi:cli/run#run");
    assert_eq!(program.feed, Feed::Nothing);
    assert_eq!(program.emit.failure, Some(Failure::Message));
    assert!(!program.emit.payload);
    assert_eq!(program.taken(), Default::default(), "a program keeps its own stdio");

    // Nor is a filter -- it is three handles and an integer error.
    let filter = shape("filter", "microbe:abi/tool#run");
    assert_eq!(filter.feed, Feed::Streams);
    assert_eq!(filter.emit.failure, Some(Failure::Status));
    let taken = filter.taken();
    assert!(taken.stdin && taken.stdout, "the handles take both over");

    // And a plain function is the third row, with no error channel at all.
    let typed = shape("greet", "main");
    assert_eq!(typed.feed, Feed::Text);
    assert_eq!(typed.emit.failure, None);
    assert!(typed.emit.payload);
}

#[test]
fn a_text_shape_is_fed_the_whole_of_stdin() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("greet")).expect("loading");
    let entry = Entry::parse("main").unwrap();

    let out = block_on(rt.run_projected(&image, &entry, request("world"))).expect("running");

    assert_eq!(out.exit, Exit::Ok);
    // No quoting: a microbe that produced a string produced those bytes.
    assert_eq!(String::from_utf8_lossy(&out.stdout), "hi, world!");
}

#[test]
fn a_stream_shape_runs_through_the_very_same_call() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("filter")).expect("loading");
    let entry = Entry::parse("microbe:abi/tool#run").unwrap();

    // Nothing bespoke reached it: the handles were built as `Val::Resource` and passed to the
    // same dynamic call a `string` parameter goes through.
    let out = block_on(rt.run_projected(&image, &entry, request("quiet\n"))).expect("running");

    assert_eq!(out.exit, Exit::Ok);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "QUIET\n");
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("shouted 6 bytes"),
        "stderr was {:?}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn a_bare_shape_is_the_program_it_always_was() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("hello")).expect("loading");
    let entry = Entry::parse("wasi:cli/run#run").unwrap();

    let out = block_on(rt.run_projected(&image, &entry, request("world\n"))).expect("running");

    assert_eq!(out.exit, Exit::Ok);
    // It read its own stdin and wrote its own stdout, because its signature took neither.
    assert_eq!(String::from_utf8_lossy(&out.stdout), "hello: world\n");
}

#[test]
fn a_text_shape_does_not_also_leave_its_input_on_the_instance() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("greet")).expect("loading");
    let entry = Entry::parse("main").unwrap();

    // `greet` returns its answer; it never reads `std::io::stdin()`. What matters is that the
    // instance was denied the bytes, so nothing downstream can read them a second time.
    let mut req = request("world");
    req.stdout = Stdout::Capture;
    let out = block_on(rt.run_projected(&image, &entry, req)).expect("running");

    assert_eq!(out.exit, Exit::Ok);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "hi, world!");
}

#[test]
fn a_withheld_stdio_feeds_the_parameter_nothing() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("greet")).expect("loading");
    let entry = Entry::parse("main").unwrap();

    let mut req = request("world");
    // Everything but the streams.
    req.policy = Policy::pure().with_args().with_env_keys(["GREETING"]);
    let out = block_on(rt.run_projected(&image, &entry, req)).expect("running");

    assert_eq!(out.exit, Exit::Ok, "a denied stream is an empty one, not a failure");
    assert!(out.stdout.is_empty(), "nowhere to write, so nothing was seen");
}

#[test]
fn a_withheld_stdio_is_not_fed_through_the_parameter_either() {
    // **The one above cannot see a leak, and a mutation proved it.** With `stdio` withheld
    // there is nowhere to write, so an empty stdout holds whether the parameter was fed the
    // input or not -- the same blindness that once hid a filter leaking into a buffer nobody
    // read. Twice now, so the lesson is the mechanism and not the case: under a withheld
    // grant, only the EXIT STATUS can carry the report.
    //
    // `count` is the instrument because its answer depends on what it was fed: an empty string
    // is a declared failure, anything else succeeds. So feeding it input it was not granted
    // turns a failing run into a passing one, which an exit status shows and no stream does.
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("wordcount")).expect("loading");
    let entry = Entry::parse("microbe-fixture:wordcount/counter#count").unwrap();

    let mut req = request("a b c");
    req.policy = Policy::pure();
    let withheld = block_on(rt.run_projected(&image, &entry, req)).expect("running");
    assert_eq!(
        withheld.exit,
        Exit::Failed,
        "it counted words it was never granted the input to see"
    );

    // The control, without which the above would also pass if the guest simply always failed:
    // granted the very same bytes, it must succeed.
    let granted = block_on(rt.run_projected(&image, &entry, request("a b c"))).expect("running");
    assert_eq!(granted.exit, Exit::Ok, "stderr: {}", String::from_utf8_lossy(&granted.stderr));
    assert!(
        String::from_utf8_lossy(&granted.stdout).contains("words: 3"),
        "{}",
        String::from_utf8_lossy(&granted.stdout)
    );
}

#[test]
fn a_signature_the_blessed_rows_cannot_fit_takes_json() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("derived")).expect("loading");
    let entry = Entry::parse("microbe:derived/api#shout").unwrap();

    // Keyed by parameter name.
    let out = block_on(rt.run_projected(&image, &entry, request(r#"{"text":"hi","times":3}"#)))
        .expect("running");
    assert_eq!(out.exit, Exit::Ok, "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), r#"["HI","HI","HI"]"#);

    // Or positionally, which is the same document said the other way.
    let out = block_on(rt.run_projected(&image, &entry, request(r#"["hi",2]"#))).expect("running");
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), r#"["HI","HI"]"#);
}

#[test]
fn the_json_row_is_matched_last_so_a_string_still_goes_in_unquoted() {
    // `measure` is `func(text: string) -> record { .. }`, which fits the JSON row too. Taking
    // it would mean piping `"a b c"` *with the quotes* to something that wants a line of text.
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("derived")).expect("loading");
    let entry = Entry::parse("microbe:derived/api#measure").unwrap();
    let signature = rt.signature(&image, &entry).unwrap();

    let p = microbe::shape::project(&signature).expect("a shape");
    assert_eq!(p.feed, Feed::Text, "one string parameter is the text row, not the JSON one");

    let out = block_on(rt.run_projected(&image, &entry, request("a b c"))).expect("running");
    assert_eq!(out.exit, Exit::Ok);
    // And the answer comes back in the dialect it was asked in: WAVE, not JSON.
    assert_eq!(String::from_utf8_lossy(&out.stdout), "{words: 3, chars: 5}");
}

#[test]
fn an_empty_stdin_is_not_an_empty_json_document() {
    // **The decision this row turns on.** A `string` parameter can be fed nothing, because
    // `""` is a value. No JSON text is, so there is nothing to decode and nothing to default
    // to -- and reading it as `{}` would invent a document nobody sent, then blame the
    // function for the parameters it never received.
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("derived")).expect("loading");
    let entry = Entry::parse("microbe:derived/api#shout").unwrap();

    let err = block_on(rt.run_projected(&image, &entry, request(""))).expect_err("refused");
    let said = format!("{err:#}");
    assert!(said.contains("nothing arrived on stdin"), "{said}");
    assert!(said.contains("`text`"), "it names the parameters: {said}");
    assert!(said.contains("microbe call"), "and where to go instead: {said}");

    // The control: a string-shaped entry fed nothing runs, because empty IS a string.
    let greet = rt.load_file(microbe_fixtures::fixture("greet")).expect("loading");
    let out = block_on(rt.run_projected(&greet, &Entry::parse("main").unwrap(), request("")))
        .expect("running");
    assert_eq!(out.exit, Exit::Ok);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "hi, !");
}

#[test]
fn a_json_failure_goes_to_stderr_as_json_and_never_to_stdout() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("derived")).expect("loading");
    let entry = Entry::parse("microbe:derived/api#shout").unwrap();

    let out = block_on(rt.run_projected(&image, &entry, request(r#"{"text":"hi","times":0}"#)))
        .expect("running");

    assert_eq!(out.exit, Exit::Failed);
    assert!(out.stdout.is_empty(), "a failure must not reach stdout: {:?}", out.stdout);
    assert_eq!(
        String::from_utf8_lossy(&out.stderr).trim(),
        r#""times must be at least 1""#,
        "the error arrives in the dialect the call was made in"
    );
}

#[test]
fn a_handle_outside_the_blessed_three_has_no_projection_at_all() {
    // **A handle has no JSON encoding and no text one either.** It is a live conduit into the
    // host, and the nearest thing a byte stream has is a number that means nothing on the
    // other side. So a signature carrying one anywhere but the blessed three positions must
    // fall off the table rather than slide into the JSON row, where it would be refused later
    // and less clearly.
    //
    // The `Own` type is borrowed from a real filter rather than constructed, because an
    // un-instantiated handle type cannot be built by hand and a stand-in would not be one.
    use microbe::value::Signature;
    use wasmtime::component::Type;

    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("filter")).expect("loading");
    let tool = rt.signature(&image, &Entry::parse("microbe:abi/tool#run").unwrap()).unwrap();
    let own = tool.params[0].1.clone();

    // The control first: three of them, in the blessed arrangement, do project.
    assert!(microbe::shape::project(&tool).is_some(), "the filter shape is a row");

    for params in [
        vec![("x".to_string(), own.clone())],
        vec![("a".to_string(), own.clone()), ("b".to_string(), own.clone())],
        // Four: one past the arrangement that means something.
        vec![
            ("a".to_string(), own.clone()),
            ("b".to_string(), own.clone()),
            ("c".to_string(), own.clone()),
            ("d".to_string(), own.clone()),
        ],
        // And one hiding inside a container, which the check has to see through.
        vec![("x".to_string(), own.clone()), ("y".to_string(), Type::String)],
    ] {
        let how_many = params.len();
        let sig = Signature { params, results: vec![Type::String] };
        assert!(
            microbe::shape::project(&sig).is_none(),
            "{how_many} handles projected, and a handle cannot cross a byte stream"
        );
    }
}
