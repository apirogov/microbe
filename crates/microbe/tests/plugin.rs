//! A capability an embedder installed, **answering a guest's call**.
//!
//! `embedder.rs` shows an added capability being decided like a built-in. This shows the other
//! half, which was impossible until the linker started asking the registry: a capability that
//! *provides* an interface rather than gating one that already exists.
//!
//! The distinction matters because almost every capability worth adding is of this kind. Gating
//! only works for authority WASI already defines -- files, clocks, randomness. Anything an
//! embedder actually wants to broker, a model endpoint among them, has to answer calls, and
//! before this it had nowhere to put its interface: `linker()` named three by hand and asked
//! nothing.
//!
//! `acme:greet/greeter` is not in microbe's `wit/` and no part of this crate knows it exists.

use microbe::capability::{Cap, Capability, Decided, Declared, Wiring};
use microbe::{Policy, ProcessRequest, Runtime, Stdout};

wasmtime::component::bindgen!({
    path: "tests/wit",
    world: "plugged",
    imports: { default: trappable },
});

use acme::greet::greeter::Host as Greeter;

/// The capability: it answers `acme:greet/greeter`, which it also owns the WIT for.
struct Greeting;

impl Capability for Greeting {
    fn name(&self) -> &'static str {
        "greeting"
    }
    fn about(&self) -> &'static str {
        "says hello, which no part of microbe knows how to do"
    }
    fn interfaces(&self) -> &'static [&'static str] {
        &["acme:greet/greeter"]
    }
    fn requests(&self, _cx: &Declared<'_>) -> Vec<Cap> {
        vec![Cap::bare("greeting")]
    }
    fn wire(&self, _decided: &[Decided], _cx: &mut Wiring<'_>) -> wasmtime::Result<()> {
        Ok(())
    }

    /// The half that did not exist: putting an interface of one's own into the linker.
    fn link(
        &self,
        linker: &mut wasmtime::component::Linker<microbe::ctx::Ctx>,
    ) -> wasmtime::Result<()> {
        acme::greet::greeter::add_to_linker::<_, HasCtx>(linker, |ctx| ctx)
    }
}

struct HasCtx;
impl wasmtime::component::HasData for HasCtx {
    type Data<'a> = &'a mut microbe::ctx::Ctx;
}

impl Greeter for microbe::ctx::Ctx {
    fn greet(&mut self, name: String) -> wasmtime::Result<String> {
        Ok(format!("hello {name}, from a capability microbe never heard of"))
    }
}

/// **A guest calls an interface this crate does not know, and a plugin answers it.**
#[tokio::test]
async fn a_plugin_capability_answers_a_call_the_host_never_heard_of() {
    let rt = Runtime::builder().with_capability(Greeting).build().expect("building the runtime");
    let image = rt.load_file(microbe_fixtures::fixture("plugged")).unwrap();

    let out = rt
        .run_process(
            &image,
            ProcessRequest {
                args: vec!["operator".to_string()],
                policy: Policy::pure().with_stdio().with_args(),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect("the launch itself is not refused");

    let said = out.stdout_utf8().into_owned();
    assert!(said.contains("hello operator, from a capability"), "{said}");
}

/// And a host that was not given it **refuses the image before it runs**, rather than trapping
/// part-way through: the import is unwired, so instantiation fails. That is the posture section
/// 8's linker states -- an image reaching for something this host does not broker is refused up
/// front -- and it is what makes the capability the reason the image runs at all.
#[tokio::test]
async fn a_host_without_the_plugin_refuses_the_image() {
    let rt = Runtime::new().expect("building the runtime");
    let image = rt.load_file(microbe_fixtures::fixture("plugged")).unwrap();

    let refused = rt
        .run_process(
            &image,
            ProcessRequest {
                policy: Policy::pure().with_stdio().with_args(),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await;

    let Err(why) = refused else {
        panic!("a host that does not broker `greeting` ran an image that imports it");
    };
    let why = format!("{why:#}");
    assert!(why.contains("acme:greet/greeter"), "refused, but not for the missing import: {why}");
}
