//! A capability an embedder added, reaching a real run.
//!
//! **This is the half that was missing.** `Registry::with` has worked all along, and so has the
//! preparation that takes a registry -- but nothing could hand one to a run: the only caller
//! passed the built-in catalogue and there was no API that accepted another. So section 8a's
//! claim, that an added capability is indistinguishable from a built-in, was true of everything
//! except the moment someone tries to use one.
//!
//! What "indistinguishable" has to mean, and what these cases hold it to: the same check, the
//! same audit line, the same refusal when it is withheld, and the same record.

use microbe::capability::{Cap, Capability, Declared, Key, Registry};
use microbe::process::Offers;
use microbe::record::RunRecord;
use microbe::{Policy, ProcessRequest, Runtime, Stdout};

/// A capability this binary did not ship with. It gates nothing a guest can import, which is
/// beside the point -- what is under test is whether the host decides it like any other.
struct Telemetry;

/// Where this launch reports to. An embedder's own key, declared in the embedder's own file:
/// the host has no field named after it and never learns the type.
const ENDPOINT: Key<String> = Key::new("telemetry");

impl Capability for Telemetry {
    fn name(&self) -> &'static str {
        "telemetry"
    }
    fn about(&self) -> &'static str {
        "a capability this binary did not ship with"
    }
    fn interfaces(&self) -> &'static [&'static str] {
        &["acme:obs/telemetry"]
    }
    /// Asked once per run, like `stdio` is.
    fn requests(&self, _cx: &Declared<'_>) -> Vec<Cap> {
        vec![Cap::bare("telemetry")]
    }
    /// Says how its own offer reads, which is the only way it could appear: a grant describes
    /// itself in section 4's vocabulary, and an offer has no vocabulary at all.
    fn input(&self, run: &ProcessRequest) -> Option<serde_json::Value> {
        run.offers.get(ENDPOINT).map(|e| serde_json::json!({ "endpoint": e }))
    }
}

/// A capability holding something that must not travel in a document people pass around.
///
/// It is granted, checked and audited like any other, and implements no `input` -- which is the
/// default, and is how a capability declines to put its offer in a record.
struct Vault;

const TOKEN: Key<String> = Key::new("vault");

impl Capability for Vault {
    fn name(&self) -> &'static str {
        "vault"
    }
    fn about(&self) -> &'static str {
        "a credential, which the record is not the place for"
    }
    fn interfaces(&self) -> &'static [&'static str] {
        &["acme:sec/vault"]
    }
    fn requests(&self, _cx: &Declared<'_>) -> Vec<Cap> {
        vec![Cap::bare("vault")]
    }
    /// **A capability may refuse the launch**, which is what `declare` returning a `Result` is
    /// for. `env` is the built-in that needs it -- a name the manifest does not list refuses
    /// before anything is wired -- and this is the same door, open to anyone.
    fn declare(&self, cx: &Declared<'_>) -> wasmtime::Result<microbe_core::grant::CapDecl> {
        if cx.run.offers.get(TOKEN).is_some_and(|t| t.is_empty()) {
            wasmtime::error::bail!("vault: an empty credential is not one");
        }
        Ok(microbe_core::grant::CapDecl::default())
    }
}

fn host() -> Runtime {
    Runtime::builder()
        .with_capability(Telemetry)
        .with_capability(Vault)
        .build()
        .expect("building the runtime")
}

async fn run(rt: &Runtime, policy: Policy) -> microbe::ProcessOutcome {
    let image = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();
    rt.run_process(&image, ProcessRequest { policy, stdout: Stdout::Capture, ..Default::default() })
        .await
        .expect("the launch itself is not refused")
}

/// **Granted, it is allowed and audited exactly as a built-in is.**
#[tokio::test]
async fn an_embedder_capability_is_checked_and_audited_like_a_built_in() {
    let rt = host();
    // `granting` reads the built-in catalogue, so a capability this host added is granted
    // through the registry that brokers it -- see `Policy::granting_with`.
    let granted = Policy::pure()
        .with_stdio()
        .granting_in(rt.registry(), "telemetry", &[])
        .expect("this host brokers it");
    let out = run(&rt, granted).await;

    let entry = out
        .audit
        .iter()
        .find(|e| e.cap.name == "telemetry")
        .expect("the host never decided the embedder's capability at all");
    assert_eq!(entry.verdict, microbe::Verdict::Allow, "granted and refused");
}

/// **Withheld, it is refused by the same check** -- an embedder cannot arrive at a weaker one,
/// because there is only one.
#[tokio::test]
async fn an_embedder_capability_is_refused_when_it_is_not_granted() {
    let rt = host();
    let out = run(&rt, Policy::pure().with_stdio()).await;

    let entry = out.audit.iter().find(|e| e.cap.name == "telemetry").expect("never decided");
    assert_eq!(entry.verdict, microbe::Verdict::Deny, "withheld and allowed");
}

/// **A host that was not given it does not broker it**, so the grant is the embedder's doing
/// and not something every run gets. Without this the two cases above would pass on a registry
/// that quietly held every capability anyone ever wrote.
#[tokio::test]
async fn a_host_without_it_does_not_broker_it() {
    let rt = Runtime::new().expect("building the runtime");
    assert!(
        !rt.registry().names().contains(&"telemetry"),
        "the default catalogue holds a capability nobody added"
    );

    let out = run(&rt, Policy::pure().with_stdio()).await;
    assert!(
        !out.audit.iter().any(|e| e.cap.name == "telemetry"),
        "a host that does not broker it decided it anyway"
    );
}

/// And the registry is the host's, so two hosts in one process broker different sets.
#[test]
fn two_hosts_can_broker_different_catalogues() {
    let plain = Runtime::new().unwrap();
    let observed = host();
    assert!(!plain.registry().names().contains(&"telemetry"));
    assert!(observed.registry().names().contains(&"telemetry"));
    assert_eq!(
        observed.registry().names().len(),
        plain.registry().names().len() + 2,
        "adding two capabilities changed the catalogue by something other than two"
    );
    let _ = Registry::default();
}

/// Runs the fixture with these offers and writes the run down.
async fn record(rt: &Runtime, policy: Policy, offers: Offers) -> RunRecord {
    let image = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();
    let req = ProcessRequest { policy, offers, stdout: Stdout::Capture, ..Default::default() };
    let out = rt.run_process(&image, req.clone()).await.expect("the launch is not refused");
    RunRecord::of(
        rt.registry(),
        format!("sha256:{}", image.digest_hex()),
        "wasi:cli/run#run".into(),
        None,
        &req,
        &out,
    )
}

/// **What an embedder's capability was handed appears in the record, under its own name.**
///
/// The shape this replaced had a field per built-in -- `env`, `mounts`, `files`, `spores` -- so
/// a capability nobody here shipped had nowhere to be written down at all, however much it was
/// handed. The grant half had the same hole and was fixed by *deriving* it; this half cannot
/// be derived, because an `Arc<dyn Any>` says nothing about itself. So the capability says.
#[tokio::test]
async fn an_embedder_capability_records_what_it_was_handed() {
    let rt = host();
    let policy = Policy::pure()
        .with_stdio()
        .granting_in(rt.registry(), "telemetry", &[])
        .expect("this host brokers it");
    let rec =
        record(&rt, policy, Offers::default().with(ENDPOINT, "https://obs.acme".into())).await;

    assert_eq!(
        rec.inputs.get("telemetry"),
        Some(&serde_json::json!({ "endpoint": "https://obs.acme" })),
        "an embedder's offer fell out of the record: {rec:?}"
    );
    // Keyed the same as the grant, so one capability reads the same from both sides.
    assert!(rec.grant.held.contains_key("telemetry"), "{rec:?}");
}

/// **A capability that records nothing is absent from the record and still present in the
/// audit**, which is the whole reason the answer is the capability's to give.
///
/// A credential is handed over and must not travel in a document people pass around. Saying so
/// is one method returning `None` -- the default -- and it costs nothing an auditor needs: the
/// audit still shows the capability was granted and used.
#[tokio::test]
async fn a_capability_can_hold_something_the_record_does_not_carry() {
    let rt = host();
    let policy = Policy::pure()
        .with_stdio()
        .granting_in(rt.registry(), "vault", &[])
        .expect("this host brokers it");
    let rec =
        record(&rt, policy, Offers::default().with(TOKEN, "sk-live-not-a-real-key".into())).await;

    let whole = serde_json::to_string(&rec).expect("the record serialises");
    assert!(!whole.contains("sk-live"), "the credential travelled in the record: {whole}");
    assert!(!rec.inputs.contains_key("vault"), "{rec:?}");

    // And it is not hidden: the grant holds it and the audit says it was allowed.
    assert!(rec.grant.held.contains_key("vault"), "{rec:?}");
    let decided = rec.audit.iter().find(|e| e.cap == "vault").expect("never decided: {rec:?}");
    assert_eq!(decided.verdict, "allow", "{rec:?}");
}

/// **An embedder's capability can refuse the launch**, through the same door `env` uses.
///
/// `declare` returns a `Result` because one built-in needs it: a manifest says which
/// environment names exist, and supplying one it does not list has to refuse before anything is
/// wired. That used to be the host resolving an environment up front so `env` could be handed
/// the answer -- a rule about one capability, run by everyone, ahead of everyone. It is now the
/// capability's own, which means it is available to any capability.
#[tokio::test]
async fn an_embedder_capability_can_refuse_the_launch_before_anything_runs() {
    let rt = host();
    let policy = Policy::pure()
        .with_stdio()
        .granting_in(rt.registry(), "vault", &[])
        .expect("this host brokers it");

    let image = rt.load_file(microbe_fixtures::fixture("hello")).unwrap();
    let err = rt
        .run_process(
            &image,
            ProcessRequest {
                policy,
                offers: Offers::default().with(TOKEN, String::new()),
                stdout: Stdout::Capture,
                ..Default::default()
            },
        )
        .await
        .expect_err("the capability refused and the launch went ahead");

    let said = format!("{err:#}");
    assert!(said.contains("an empty credential is not one"), "{said}");
}
