//! Per-run resource ceilings.
//!
//! Every limit is enforced by the runtime rather than trusted to the guest. The reason a run
//! stopped must be knowable afterwards, so denials are recorded as they happen instead of being
//! reconstructed from a trap message: [`RunLimiter`] flags the growth it refused, and the
//! process/compute flavors read that flag to classify the outcome.

use std::time::Duration;

use crate::tree::Tree;

/// Ceilings for one run. `Limits::default` is the conservative profile: enough to do real work,
/// small enough that a runaway guest cannot hurt the host.
#[derive(Debug, Clone)]
pub struct Limits {
    /// Maximum linear memory, in bytes.
    pub memory: usize,
    /// Maximum wall-clock time for the whole run.
    pub wall: Duration,
    /// Deterministic instruction budget. `None` leaves fuel unmetered and relies on `wall`.
    pub fuel: Option<u64>,
    /// Maximum component instances in one store (a component may instantiate inner modules).
    ///
    /// An admission check rather than a budget: a component's instance count is fixed by how it
    /// was built, so this is answered at instantiation and never during the run. Exceeding it
    /// ends the run as [`crate::Exit::Uninstantiable`].
    pub instances: usize,
    /// Maximum elements in any one table. Tables hold function references, so an unbounded one
    /// is a way to consume host memory without ever calling `memory.grow`.
    pub table_elements: usize,
    /// Byte cap on each captured output stream.
    pub output: usize,
    /// How many runs this one may spawn, **cumulatively over its whole subtree**. `None` is
    /// unbounded, which is D8's normal case: nothing bounds the tree unless somebody says so.
    ///
    /// A budget rather than a ceiling, so it does not come back when a child ends -- a chain of
    /// depth *k* costs *k* spawns however few are alive at once.
    pub spawns: Option<u64>,
    /// How many runs may be alive at once beneath this one, this one included. `None` is
    /// unbounded.
    ///
    /// A ceiling, so a slot comes back when a run ends. Because a parent outlives its children,
    /// every level of a chain is live at once and this bounds depth as well as breadth.
    pub live_runs: Option<u64>,
}

// There is no stack ceiling here. wasmtime's `max_wasm_stack` is engine configuration, so the
// depth a guest may reach belongs to the runtime and not to one run of it:
// `Runtime::builder().stack(..)`. A field here would have been a number nothing read.

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory: 64 << 20,
            wall: Duration::from_secs(5),
            fuel: None,
            instances: 64,
            table_elements: 100_000,
            output: 16 << 20,
            // Unbounded, which is D8: a limit nobody asked for is a limit that surprises
            // somebody. An operator that wants a tree bounded bounds it.
            spawns: None,
            live_runs: None,
        }
    }
}

/// The store's [`wasmtime::ResourceLimiter`]. Refusals are remembered, not just returned.
///
/// **It carries the run tree**, because it is the one host object wasmtime calls on every
/// growth: the memory ceiling is a meter in [`Tree`], and a meter can only be moved where the
/// movement is observed. Everything else that needs the tree reaches it through here.
#[derive(Debug)]
pub struct RunLimiter {
    limits: Limits,
    tree: Tree,
    memory_denied: bool,
    table_denied: bool,
}

impl RunLimiter {
    pub(crate) fn new(limits: Limits, tree: Tree) -> Self {
        Self { limits, tree, memory_denied: false, table_denied: false }
    }

    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    pub(crate) fn tree_mut(&mut self) -> &mut Tree {
        &mut self.tree
    }

    /// What this run is held to. Read by `introspect`, so a microbe can ask rather than find out
    /// by dying.
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// True if this run asked for more linear memory than its ceiling allowed.
    pub fn memory_denied(&self) -> bool {
        self.memory_denied
    }

    /// True if this run asked to grow a table past its ceiling.
    pub fn table_denied(&self) -> bool {
        self.table_denied
    }
}

impl wasmtime::ResourceLimiter for RunLimiter {
    /// **The meter decides.** `desired` is the total the guest wants, so the growth is what it
    /// asks for beyond what it holds, and the ceiling is the bound the meter was opened at --
    /// there is no second comparison against `Limits::memory` here, because a bound with two
    /// readings is a bound that can disagree with itself.
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let growth = desired.saturating_sub(current) as u64;
        let allowed = self.tree.take_memory(growth).is_ok();
        self.memory_denied |= !allowed;
        Ok(allowed)
    }

    fn table_growing(
        &mut self,
        _current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let allowed = desired <= self.limits.table_elements;
        self.table_denied |= !allowed;
        Ok(allowed)
    }

    fn instances(&self) -> usize {
        self.limits.instances
    }
}

#[cfg(test)]
mod tests {
    use wasmtime::ResourceLimiter;

    use super::*;

    /// A limiter over a real tree, which is the only kind there is: the memory ceiling is a
    /// meter, so a limiter with no tree would have nothing to answer a growth from.
    fn limiter(limits: Limits) -> RunLimiter {
        let tree = crate::tree::Tree::rooted(
            crate::policy::decls(std::iter::empty()),
            &microbe_core::grant::Grant::new(),
            &limits,
            "a test",
            None,
        )
        .expect("an empty grant narrows nothing, so there is nothing to refuse");
        RunLimiter::new(limits, tree)
    }

    // These pin the limiter's own arithmetic, including the boundary -- at the ceiling is
    // allowed, one past it is not -- which an end-to-end run cannot aim at precisely. That a
    // real component actually reaches these ceilings is `tests/process.rs`'s job.
    #[test]
    fn a_table_growing_past_its_ceiling_is_refused_and_remembered() {
        let mut limiter = limiter(Limits { table_elements: 10, ..Limits::default() });

        assert!(limiter.table_growing(0, 10, None).unwrap(), "at the ceiling is allowed");
        assert!(!limiter.table_denied());

        assert!(!limiter.table_growing(10, 11, None).unwrap(), "past it is refused");
        assert!(limiter.table_denied(), "the refusal has to be knowable afterwards");
    }

    /// The ceiling is the meter's bound and nothing else: this walks the same boundary as the
    /// table case above, but every answer comes from `take` against section 7's `memory` meter.
    #[test]
    fn memory_growing_past_its_ceiling_is_refused_and_remembered() {
        let mut limiter = limiter(Limits { memory: 1024, ..Limits::default() });

        assert!(limiter.memory_growing(0, 1024, None).unwrap(), "at the ceiling is allowed");
        assert!(!limiter.memory_denied());

        assert!(!limiter.memory_growing(1024, 2048, None).unwrap(), "past it is refused");
        assert!(limiter.memory_denied(), "the refusal has to be knowable afterwards");
    }

    /// **A refused growth takes nothing**, so the guest may ask again for something that fits.
    /// `take` is a guard and not a partial move, and this is what that buys a running guest:
    /// a denied `memory.grow` does not quietly consume the headroom it was denied.
    #[test]
    fn a_refused_growth_leaves_the_ceiling_where_it_was() {
        let mut limiter = limiter(Limits { memory: 1024, ..Limits::default() });

        assert!(limiter.memory_growing(0, 512, None).unwrap());
        assert!(!limiter.memory_growing(512, 4096, None).unwrap(), "well past the ceiling");
        assert!(
            limiter.memory_growing(512, 1024, None).unwrap(),
            "the refused growth took nothing, so the rest of the ceiling is still there"
        );
    }
}
