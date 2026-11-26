//! What `#[microbe::main]` actually puts in a component.
//!
//! The macro's own unit tests read the WIT back out of its expansion, which proves the mapping
//! and nothing about the toolchain. These load the built component and ask the host what it
//! sees -- so a macro that emits WIT the compiler accepts but that means something else fails
//! here, where it matters.

use microbe::caps;
use microbe::process::Offers;
use microbe::shape::Feed;
use microbe::{Entry, Exit, Policy, ProcessRequest, Runtime, Stdin, Stdout};

fn runtime() -> Runtime {
    Runtime::new().expect("building the runtime")
}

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
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(f)
}

#[test]
fn a_derived_entry_is_one_export_called_main() {
    let rt = runtime();
    for fixture in ["greet", "banner"] {
        let image = rt.load_file(microbe_fixtures::fixture(fixture)).expect("loading");
        let exports = rt.exported_funcs(&image);
        assert_eq!(exports.len(), 1, "{fixture} exports {exports:?}");
        assert_eq!(exports[0].name, "main", "{fixture}");
        assert!(exports[0].interface.is_none(), "{fixture}: at the root, as a main is");
    }
}

#[test]
fn the_rust_signature_is_the_wit_signature() {
    let rt = runtime();
    let rendered = |fixture: &str| {
        let image = rt.load_file(microbe_fixtures::fixture(fixture)).expect("loading");
        let entry = Entry::parse("main").unwrap();
        rt.signature(&image, &entry).unwrap().render("main")
    };

    assert_eq!(rendered("greet"), "main: func(name: string) -> string");
    // `Result<Vec<String>, String>` and a snake_case parameter, both as the host reads them.
    assert_eq!(
        rendered("banner"),
        "main: func(text: string, width: u32) -> result<list<string>, string>"
    );
}

#[test]
fn a_derived_entry_lands_on_the_row_its_types_say() {
    let rt = runtime();
    let feed = |fixture: &str| {
        let image = rt.load_file(microbe_fixtures::fixture(fixture)).expect("loading");
        let sig = rt.signature(&image, &Entry::parse("main").unwrap()).unwrap();
        microbe::shape::project(&sig).expect("a shape").feed
    };

    assert_eq!(feed("greet"), Feed::Text, "one string parameter is the unix road");
    assert_eq!(feed("banner"), Feed::Json, "two parameters is the structured one");
}

#[test]
fn a_derived_entry_runs_both_ways() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("banner")).expect("loading");
    let entry = Entry::parse("main").unwrap();

    let out = block_on(rt.run_projected(&image, &entry, request(r#"{"text":"abcdef","width":2}"#)))
        .expect("running");
    assert_eq!(out.exit, Exit::Ok, "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), r#"["ab","cd","ef"]"#);

    // And its declared failure becomes a status, with nothing on stdout.
    let bad = block_on(rt.run_projected(&image, &entry, request(r#"{"text":"x","width":0}"#)))
        .expect("running");
    assert_eq!(bad.exit, Exit::Failed);
    assert!(bad.stdout.is_empty(), "{:?}", bad.stdout);
    assert!(String::from_utf8_lossy(&bad.stderr).contains("width must be at least 1"));
}

#[test]
fn the_environment_still_reaches_a_derived_entry() {
    // The macro changes how the signature is written, not what the run may touch.
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("greet")).expect("loading");
    let entry = Entry::parse("main").unwrap();

    let granted = block_on(rt.run_projected(&image, &entry, request("world"))).expect("running");
    assert_eq!(String::from_utf8_lossy(&granted.stdout), "hi, world!");

    let mut req = request("world");
    req.policy = Policy::tool();
    let withheld = block_on(rt.run_projected(&image, &entry, req)).expect("running");
    assert_eq!(String::from_utf8_lossy(&withheld.stdout), "hello, world!");
}
