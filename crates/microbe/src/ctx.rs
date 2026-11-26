//! The store state every run carries.
//!
//! One `Ctx` per run. It holds the WASI state the standard interfaces need, the policy the
//! brokers consult, the audit trail they write to, and the resource limiter -- so classifying an
//! outcome afterwards is a matter of reading recorded facts rather than parsing a trap message.

use wasmtime::component::ResourceTable;
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

use crate::limits::RunLimiter;
use crate::policy::{Audit, Policy};

pub struct Ctx {
    pub(crate) wasi: WasiCtx,
    pub(crate) table: ResourceTable,
    pub(crate) policy: Policy,
    pub(crate) audit: Audit,
    pub(crate) limiter: RunLimiter,
    /// The running image's digest, so `introspect` can answer with the identity everything else
    /// names it by rather than one of its own.
    pub(crate) image_digest: String,
    /// What a child would be run on. `None` where this flavour cannot spawn at all -- `compute`
    /// links no interfaces, so there is nothing there for a spawn to be reached through.
    pub(crate) runtime: Option<crate::Runtime>,
    /// What each capability was handed, under its own key, carried into the run so a call made
    /// while the guest is going can reach it -- `spawn` is the one that does.
    ///
    /// **Offering is not granting.** A run that does not hold `spawn` can bring none of the
    /// spores here into being; one that does can name only what is here, so what a tree of
    /// microbes may consist of is fixed before any of it runs.
    pub(crate) offers: crate::process::Offers,
}

impl Ctx {
    pub(crate) fn new(
        wasi: WasiCtx,
        policy: Policy,
        limiter: RunLimiter,
        image_digest: String,
    ) -> Self {
        Self {
            wasi,
            table: ResourceTable::new(),
            policy,
            audit: Audit::default(),
            limiter,
            image_digest,
            runtime: None,
            offers: crate::process::Offers::default(),
        }
    }

    pub fn audit(&self) -> &Audit {
        &self.audit
    }

    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    /// Section 7's tree for this run, with its meters.
    pub fn tree(&self) -> &crate::tree::Tree {
        self.limiter.tree()
    }

    /// What this run may spawn, and what to run it on.
    ///
    /// **Every path that builds a run calls this**, because a capability reachable from one way
    /// of starting a microbe and not another is the worst kind of inconsistency: the command and
    /// the library would disagree about what a grant means. There are three such paths -- the
    /// program path, the projected path and the typed path -- and leaving it out of one made
    /// `--grant spawn` answer `unknown-spore` for a spore the launch had offered.
    pub(crate) fn offering(&mut self, rt: &crate::Runtime, req: &crate::ProcessRequest) {
        self.runtime = Some(rt.clone());
        self.offers = req.offers.clone();
    }

    /// End the run as section 7 ends one: charge what it consumed of each budget, then terminate
    /// it, which releases every holding and settles every meter into the one above.
    ///
    /// **The theorems are asserted here and not in a test of their own**, so every run the suite
    /// makes is a case. A host that moves a meter wrongly then fails at the first run that does
    /// it rather than at whichever test someone thought to write -- which is the whole reason the
    /// invariants live in a crate the product uses instead of a document it is compared against.
    ///
    /// `terminating` is false for a **spawned child**, whose last instruction is not its end:
    /// the model ends a run at `close`, and a parent holding a handle to a child that has
    /// finished running still holds its slot. Releasing it here would make `live-runs` a bound
    /// on nothing, since no two children would ever be counted at once. A child nobody closes
    /// still dies with its parent, a run's end ending its whole subtree.
    pub(crate) fn settle(&mut self, fuel_used: Option<u64>, terminating: bool) {
        let tree = self.limiter.tree_mut();
        if let Some(used) = fuel_used
            && let Err(v) = tree.spend(microbe_core::quantity::FUEL, used)
        {
            debug_assert!(false, "charging {used} fuel against its own meter: {v:?}");
        }
        debug_assert!(
            microbe_core::theorem::all(&tree.config()).is_ok(),
            "section 7's theorems after a run: {:?}",
            microbe_core::theorem::all(&tree.config())
        );
        if !terminating {
            return;
        }
        tree.finish();
        debug_assert!(
            microbe_core::theorem::all(&tree.config()).is_ok(),
            "section 7's theorems after terminating a run: {:?}",
            microbe_core::theorem::all(&tree.config())
        );
    }
}

impl WasiView for Ctx {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView { ctx: &mut self.wasi, table: &mut self.table }
    }
}
