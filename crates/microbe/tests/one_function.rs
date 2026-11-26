//! One function, reached two ways, under one authority.
//!
//! This replaces a test that drove one image through three hand-written faces. That test
//! passed, and it was proving the wrong thing: the fixture it ran on carried fifty lines of
//! adapter so that a program, a filter and a typed function could all exist in one binary. The
//! adapter was the host's job, done in the guest, three times, and the three copies had already
//! drifted apart in behaviour.
//!
//! What is worth holding to is what survives that deletion. The `greet` fixture exports exactly
//! one function. The host can present it as a command -- stdin in, result out -- or call it by
//! name with real arguments, and **neither route is a different kind of microbe**: the same
//! grant decides both, the same audit comes back from both, and a withheld capability reaches
//! both the same way.

use microbe::caps;
use microbe::process::Offers;
use microbe::{Entry, Exit, Policy, ProcessRequest, Runtime, Stdin, Stdout, TypedRequest};
use wasmtime::component::Val;

fn runtime() -> Runtime {
    Runtime::new().expect("building the runtime")
}

fn image(rt: &Runtime) -> microbe::Image {
    rt.load_file(microbe_fixtures::fixture("greet")).unwrap()
}

/// The grant both routes run under: streams, arguments, and one named variable.
fn request() -> ProcessRequest {
    ProcessRequest {
        offers: Offers::default().with(caps::VARS, vec![("GREETING".into(), "hi".into())]),
        policy: Policy::tool().with_env_keys(["GREETING"]),
        stdin: Stdin::Bytes(b"world".to_vec()),
        stdout: Stdout::Capture,
        stderr: Stdout::Capture,
        ..Default::default()
    }
}

fn main_of(rt: &Runtime, image: &microbe::Image) -> Entry {
    microbe::entry::resolve(rt, image, None, None).expect("an entry")
}

#[tokio::test]
async fn the_image_exports_one_function_and_nothing_else() {
    let rt = runtime();
    let image = image(&rt);

    let exports = rt.exported_funcs(&image);
    assert_eq!(exports.len(), 1, "one function, no adapters: {exports:?}");
    assert_eq!(exports[0].name, "main");
    assert!(exports[0].interface.is_none(), "the conventional name, at the root");
}

#[tokio::test]
async fn resolution_finds_it_without_being_told() {
    let rt = runtime();
    let image = image(&rt);

    // Two layers could have found it -- the conventional name and the only-export rule -- and
    // either is the right answer. What matters is that nothing had to be said.
    assert_eq!(main_of(&rt, &image).to_string(), "main");
}

#[tokio::test]
async fn presented_as_a_command() {
    let rt = runtime();
    let image = image(&rt);
    let entry = main_of(&rt, &image);

    let out = rt.run_projected(&image, &entry, request()).await.unwrap();

    assert_eq!(out.exit, Exit::Ok, "stderr: {}", out.stderr_utf8());
    // Verbatim: a microbe that produced a string produced those bytes, not a quoted spelling.
    assert_eq!(out.stdout_utf8(), "hi, world!");
}

#[tokio::test]
async fn called_by_name_with_real_arguments() {
    let rt = runtime();
    let image = image(&rt);
    let entry = main_of(&rt, &image);

    let out = rt
        .run_typed(
            &image,
            TypedRequest { entry, args: vec![Val::String("moon".into())], run: request() },
        )
        .await
        .unwrap();

    assert_eq!(out.run.exit, Exit::Ok, "stderr: {}", out.run.stderr_utf8());
    assert_eq!(out.results, vec![Val::String("hi, moon!".into())]);
}

#[tokio::test]
async fn the_same_grant_decides_both_routes() {
    // One authority question, asked once. If the audits ever differed there would be two places
    // a capability is decided, which is what the shared preparation exists to prevent -- and
    // what makes "drive it however you like" safe to say.
    let rt = runtime();
    let image = image(&rt);
    let entry = main_of(&rt, &image);

    let caps = |audit: &[microbe::policy::AuditEntry]| {
        let mut v: Vec<_> = audit.iter().map(|e| (e.cap.clone(), e.verdict)).collect();
        v.sort_by_key(|(c, _)| format!("{c:?}"));
        v
    };

    let projected = rt.run_projected(&image, &entry, request()).await.unwrap();
    let named = rt
        .run_typed(
            &image,
            TypedRequest {
                entry: entry.clone(),
                args: vec![Val::String("x".into())],
                run: request(),
            },
        )
        .await
        .unwrap();

    assert_eq!(caps(&projected.audit), caps(&named.run.audit));
}

#[tokio::test]
async fn a_withheld_variable_reaches_both_routes_the_same_way() {
    // The capability is withheld, not the interface: both routes still run, and each sees the
    // variable unset rather than an error, because `wasi:cli/environment` has no way to say
    // "refused". The guest's own default is what shows through.
    let rt = runtime();
    let image = image(&rt);
    let entry = main_of(&rt, &image);
    let bare = || ProcessRequest { policy: Policy::tool(), ..request() };

    let projected = rt.run_projected(&image, &entry, bare()).await.unwrap();
    assert_eq!(projected.stdout_utf8(), "hello, world!");

    let named = rt
        .run_typed(
            &image,
            TypedRequest { entry, args: vec![Val::String("world".into())], run: bare() },
        )
        .await
        .unwrap();
    assert_eq!(named.results, vec![Val::String("hello, world!".into())]);
}
