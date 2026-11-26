//! `microbe:abi/introspect`: what a run holds, answered to the run itself.
//!
//! **The one capability that needs no grant**, because it confers nothing -- knowing you were not
//! given a clock is not a clock. Without it a microbe has exactly one way to discover its
//! authority, which is to try and read the failure, so a well-written one cannot degrade on
//! purpose. The host's own documentation has claimed a guest can do that for some time; this is
//! what makes it true.
//!
//! Answered from the same [`crate::Policy`] every other check goes through, so what this returns
//! and what a call is refused for cannot disagree. That is the whole of the implementation, and
//! it is the reason there is no second list to keep in step.

use crate::ctx::Ctx;

wasmtime::component::bindgen!({
    path: "wit",
    world: "introspection",
});

use self::microbe::abi::introspect::Host;

impl Host for Ctx {
    fn granted(&mut self) -> Vec<String> {
        let mut names: Vec<String> = self.policy().grant().cap_names().cloned().collect();
        // Sorted, so two runs holding the same authority answer identically -- a guest comparing
        // the list against something it remembers should not see a difference that is not one.
        names.sort();
        names
    }

    fn image_digest(&mut self) -> String {
        self.image_digest.clone()
    }

    /// What the run is held to, read off the same limits the enforcement uses.
    ///
    /// **Bounds and not balances.** The model asks for both; this is the half with a caller. A
    /// microbe that knows its own floor needs the bound -- *I was given 32MiB and I need 64, so I
    /// stop* -- which is the thing that makes a manifest's silence about quantities workable
    /// (D36). A balance answers *how much to invest in a delegated call* (D24), and there is
    /// nothing to delegate to until the run tree exists, so it waits for the caller that wants
    /// it rather than being guessed at now.
    fn allowances(&mut self) -> Vec<self::microbe::abi::introspect::Allowance> {
        use self::microbe::abi::introspect::Allowance;
        let l = self.limiter.limits();
        vec![
            // Sorted by name, as `granted` is, so two runs held to the same limits answer alike.
            Allowance { quantity: "elapsed".into(), bound: Some(l.wall.as_millis() as u64) },
            Allowance { quantity: "fuel".into(), bound: l.fuel },
            Allowance { quantity: "memory".into(), bound: Some(l.memory as u64) },
        ]
    }
}

/// Names the store state the generated code reaches `introspect` through. The run's own `Ctx`
/// answers it, since the answer is the policy that `Ctx` already carries.
pub struct Introspect;

impl wasmtime::component::HasData for Introspect {
    type Data<'a> = &'a mut Ctx;
}

/// Wire `introspect` into a linker. Unconditional: a capability that confers nothing is not one
/// an operator needs to withhold, and withholding it would only force the guess it replaces.
pub fn add_to_linker(linker: &mut wasmtime::component::Linker<Ctx>) -> wasmtime::Result<()> {
    self::microbe::abi::introspect::add_to_linker::<Ctx, Introspect>(linker, |c| c)
}
