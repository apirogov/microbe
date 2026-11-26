//! Compute-flavor acceptance tests: a typed function with no authority, whose signature the host
//! learns from the binary and whose answers do not vary between runs.

use microbe::value;
use microbe::{ComputeRequest, Entry, Limits, Pool, Runtime};
use wasmtime::component::Val;

const IFACE: &str = "microbe-fixture:wordcount/counter";

fn entry() -> Entry {
    Entry::new(Some(IFACE), "count")
}

fn runtime() -> Runtime {
    Runtime::new().expect("building the runtime")
}

#[test]
fn a_compute_image_imports_nothing_at_all() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("wordcount")).unwrap();
    assert!(image.imports().is_empty(), "imports: {:?}", image.imports());
}

#[test]
fn the_signature_is_read_out_of_the_binary() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("wordcount")).unwrap();

    // The version was omitted on purpose: naming an interface without one must still resolve.
    let sig = rt.signature(&image, &entry()).unwrap();

    assert_eq!(sig.params.len(), 1);
    assert_eq!(sig.params[0].0, "text");
    let rendered = sig.render("count");
    assert!(rendered.starts_with("count: func(text: string) -> result<record {"), "{rendered}");
    assert!(rendered.contains("words: u32"), "{rendered}");
}

#[tokio::test]
async fn wave_arguments_and_results_round_trip() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("wordcount")).unwrap();
    let sig = rt.signature(&image, &entry()).unwrap();

    let args = value::args_from_wave(&sig, &["\"one two three\""]).unwrap();
    let out = rt
        .call(&image, ComputeRequest { entry: entry(), args, limits: Limits::default() })
        .await
        .unwrap();

    let wave = value::results_to_wave(&out.results).unwrap();
    assert_eq!(wave, vec!["ok({words: 3, chars: 13, lines: 1})".to_string()]);
}

#[tokio::test]
async fn json_arguments_and_results_round_trip() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("wordcount")).unwrap();
    let sig = rt.signature(&image, &entry()).unwrap();

    let args = value::args_from_json(&sig, &serde_json::json!({"text": "one two three"})).unwrap();
    let out = rt
        .call(&image, ComputeRequest { entry: entry(), args, limits: Limits::default() })
        .await
        .unwrap();

    assert_eq!(
        value::results_to_json(&out.results).unwrap(),
        serde_json::json!({"ok": {"words": 3, "chars": 13, "lines": 1}})
    );
}

#[tokio::test]
async fn both_encodings_decode_to_the_same_call() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("wordcount")).unwrap();
    let sig = rt.signature(&image, &entry()).unwrap();

    let from_wave = value::args_from_wave(&sig, &["\"a b\""]).unwrap();
    let from_json = value::args_from_json(&sig, &serde_json::json!(["a b"])).unwrap();
    assert_eq!(from_wave, from_json, "the two surface encodings must mean the same thing");
}

#[tokio::test]
async fn a_typed_error_comes_back_as_a_value_not_a_failure() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("wordcount")).unwrap();
    let sig = rt.signature(&image, &entry()).unwrap();

    let args = value::args_from_json(&sig, &serde_json::json!({"text": ""})).unwrap();
    let out = rt
        .call(&image, ComputeRequest { entry: entry(), args, limits: Limits::default() })
        .await
        .expect("a typed err is a successful call");

    assert_eq!(
        value::results_to_json(&out.results).unwrap(),
        serde_json::json!({"err": {"empty-input": null}})
    );
}

#[tokio::test]
async fn two_identical_calls_agree_down_to_the_instruction_count() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("wordcount")).unwrap();
    let sig = rt.signature(&image, &entry()).unwrap();
    let args = value::args_from_wave(&sig, &["\"repeatable input here\""]).unwrap();

    let first = rt
        .call(
            &image,
            ComputeRequest { entry: entry(), args: args.clone(), limits: Limits::default() },
        )
        .await
        .unwrap();
    let second = rt
        .call(&image, ComputeRequest { entry: entry(), args, limits: Limits::default() })
        .await
        .unwrap();

    assert_eq!(first.results, second.results);
    // Fuel is the deterministic measure: equal counts mean the same instructions ran, which is
    // what makes a compute result safe to cache.
    assert_eq!(first.fuel_used, second.fuel_used);
    assert!(first.fuel_used.unwrap() > 0);
}

#[tokio::test]
async fn an_image_with_imports_is_refused_as_a_computation() {
    // The hello fixture is a perfectly good process-flavor microbe, and that is exactly why it
    // cannot be a computation: it reaches for WASI, so its answers could depend on the world.
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();

    let err = rt
        .call(
            &image,
            ComputeRequest {
                entry: Entry::new(None::<&str>, "run"),
                args: vec![],
                limits: Limits::default(),
            },
        )
        .await
        .expect_err("an image with imports must not run as a pure computation");

    let msg = format!("{err:#}");
    assert!(msg.contains("not a pure computation"), "{msg}");
    assert!(msg.contains("wasi:cli/stdout"), "{msg}");
}

#[tokio::test]
async fn a_wrong_argument_count_is_reported_against_the_declared_signature() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("wordcount")).unwrap();

    let err = rt
        .call(&image, ComputeRequest { entry: entry(), args: vec![], limits: Limits::default() })
        .await
        .expect_err("arity must be checked");

    let msg = format!("{err:#}");
    assert!(msg.contains("takes 1 argument(s), got 0"), "{msg}");
    assert!(msg.contains("count: func(text: string)"), "{msg}");
}

#[tokio::test]
async fn a_missing_entry_point_names_what_was_looked_for() {
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("wordcount")).unwrap();

    let err = rt
        .call(
            &image,
            ComputeRequest {
                entry: Entry::new(Some(IFACE), "nope"),
                args: vec![],
                limits: Limits::default(),
            },
        )
        .await
        .expect_err("a missing function must be an error");

    assert!(format!("{err:#}").contains("exports no function \"nope\""), "{err:#}");
}

#[test]
fn a_macro_derived_inline_interface_is_a_real_typed_interface() {
    // The guest wrote no `.wit` file: its WIT was inline, supplied by a macro. What matters is
    // that the component is indistinguishable from one built the long way -- the signature is in
    // the binary and the host can read it.
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("derived")).unwrap();

    let sig = rt.signature(&image, &Entry::new(Some("microbe:derived/api"), "shout")).unwrap();
    assert_eq!(
        sig.render("shout"),
        "shout: func(text: string, times: u32) -> result<list<string>, string>"
    );
}

#[tokio::test]
async fn allocating_on_the_way_out_costs_a_guest_its_purity() {
    // Growing a collection links std's runtime, which imports the whole of WASI even though
    // nothing in the guest can observe the world. So "imports nothing" is a rule ordinary Rust
    // cannot keep, and the compute flavor needs an inert allowlist instead of a count of zero.
    let rt = runtime();
    let image = rt.load_file(microbe_fixtures::fixture("derived")).unwrap();

    assert!(
        image.imports().iter().any(|i| i.starts_with("wasi:cli/stderr")),
        "imports: {:?}",
        image.imports()
    );
    let err = rt
        .call(
            &image,
            ComputeRequest {
                entry: Entry::new(Some("microbe:derived/api"), "measure"),
                args: vec![Val::String("one two".into())],
                limits: Limits::default(),
            },
        )
        .await
        .expect_err("today this is refused");
    assert!(format!("{err:#}").contains("not a pure computation"), "{err:#}");
}

#[tokio::test]
async fn a_fresh_instance_forgets_everything_including_under_the_pool() {
    // The fixture keeps a counter in a `static`, which lives in linear memory. It comes back as 1
    // every time, so the reset is real: a new instance gets the module's initial memory image,
    // not the previous tenant's bytes. Checked with the pooling allocator too, because that is
    // the configuration where a leak between calls would be a multi-tenant bug rather than a
    // performance surprise.
    let entry = Entry::new(Some("microbe-fixture:stateful/counter"), "bump");

    for pool in [None, Some(Pool::default())] {
        let rt = Runtime::builder().pool(pool).build().unwrap();
        let image = rt.load_file(microbe_fixtures::fixture("stateful")).unwrap();

        for round in 1..=3 {
            let out = rt
                .call(
                    &image,
                    ComputeRequest {
                        entry: entry.clone(),
                        args: vec![],
                        limits: Limits::default(),
                    },
                )
                .await
                .unwrap();
            assert_eq!(
                out.results,
                vec![Val::U32(1)],
                "round {round}: state survived what should have been a reset (pooled: {})",
                pool.is_some()
            );
        }
    }
}

#[test]
fn a_reused_instance_remembers_which_is_why_reuse_cannot_be_the_default() {
    // The contrast that makes the previous test mean something. Reuse is not a weaker reset, it
    // is no reset: the guest's heap carries over, and nothing the host can inspect says what is
    // in it. So keeping an instance has to be something a caller asks for, not an optimisation
    // applied behind its back.
    let rt = Runtime::new().unwrap();
    let image = rt.load_file(microbe_fixtures::fixture("stateful")).unwrap();

    let linker: wasmtime::component::Linker<()> = wasmtime::component::Linker::new(rt.engine());
    let pre = linker.instantiate_pre(image.component()).unwrap();

    let mut store = wasmtime::Store::new(rt.engine(), ());
    // A store built outside the library needs both of these or it traps on the first call: the
    // engine meters fuel, and an epoch deadline of zero is already expired.
    store.set_fuel(u64::MAX).unwrap();
    store.set_epoch_deadline(1 << 40);

    let instance = pre.instantiate(&mut store).unwrap();
    let iface = instance
        .get_export_index(&mut store, None, "microbe-fixture:stateful/counter@0.1.0")
        .unwrap();
    let index = instance.get_export_index(&mut store, Some(&iface), "bump").unwrap();
    let func = instance.get_func(&mut store, index).unwrap();

    let mut seen = Vec::new();
    for _ in 0..3 {
        let mut results = [Val::Bool(false)];
        func.call(&mut store, &[], &mut results).unwrap();
        seen.push(results[0].clone());
    }
    assert_eq!(seen, vec![Val::U32(1), Val::U32(2), Val::U32(3)]);
}
