//! Section 6: a quantity's **kind**, which fixes how it accumulates across a run and its
//! descendants, and the core set of three.

/// Three kinds, and every quantity has exactly one.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    /// Consumption, cumulatively over a subtree. Reserved and settled; the unspent remainder
    /// returns on termination.
    Budget,
    /// What is held at one instant, summed over the live subtree. Taken and released; the whole
    /// hold returns.
    Ceiling,
    /// A point in time. Nothing accumulates -- elapsed real time passes whether a run spends or
    /// not -- so nothing is charged against it and nothing can be held out of it.
    Deadline,
}

impl Kind {
    /// A stated bound is held out of its parent for the child's lifetime, for these two only.
    pub fn reservable(self) -> bool {
        matches!(self, Kind::Budget | Kind::Ceiling)
    }
}

/// What a run consumes by **existing**: every run carries these and no capability declares them.
/// The set is closed (D23).
pub const FUEL: &str = "fuel";
pub const ELAPSED: &str = "elapsed";
pub const MEMORY: &str = "memory";

/// The three section 6 fixes (D23): what a run consumes by existing, belonging to no capability.
pub const CORE: [&str; 3] = [FUEL, ELAPSED, MEMORY];

/// The spawn capability's two declared dimensions (section 5). Qualified by their capability like
/// any other, and decided inside `admit` rather than in a call's own steps.
pub const SPAWN: &str = "spawn";

/// `spawn`'s one narrowing field: which of the offered spores a run may bring into being.
///
/// Named here beside the capability it belongs to, so the host and the transitions spell it the
/// same way. What the offered set bounds is what exists; what this bounds is which of them *this*
/// run may name, which the offered set cannot say because it is the same for the whole tree.
pub const SPAWN_NAMES: &str = "names";
pub const RUNS_SPAWNED: &str = "spawn.runs-spawned";
pub const LIVE_RUNS: &str = "spawn.live-runs";
