//! One small world, shared by the transition and theorem tests.

use microbe_core::config::{Config, OPERATOR, RunId};
use microbe_core::grant::{CapDecl, Decls, Grant};
use microbe_core::quantity::{
    ELAPSED, FUEL, Kind, LIVE_RUNS, MEMORY, RUNS_SPAWNED, SPAWN, SPAWN_NAMES,
};
use microbe_core::shape::{Amount, Universe, Val};
use microbe_core::spore::Spore;
use microbe_core::transition as t;
use std::collections::{BTreeMap, BTreeSet};

pub const TOKENS: &str = "chat.tokens";
/// A ceiling `chat` declares **of its own** (D55): how many sessions it holds open at once, which
/// its code takes and releases while answering a call. The fixture carries one because a
/// capability's ceiling is a different path through `take` from the ambient `memory`, and with
/// only core ceilings declared nothing would walk it.
pub const SESSIONS: &str = "chat.sessions";

#[allow(dead_code)]
pub fn decls() -> Decls {
    let mut caps = BTreeMap::new();
    caps.insert(
        "fs".to_string(),
        CapDecl {
            // TWO narrowing fields on purpose: with one, a reason naming the wrong field is
            // indistinguishable from one naming the right field, and two such bugs shipped.
            // `mode` sorts BEFORE `mount`, so a finder that returns the first key is caught.
            fields: BTreeMap::from([
                ("mount".to_string(), Universe::Paths(BTreeSet::from(["/".to_string()]))),
                (
                    "mode".to_string(),
                    Universe::Names(BTreeSet::from(["read".to_string(), "write".to_string()])),
                ),
            ]),
            spends: BTreeMap::new(),
        },
    );
    caps.insert(
        "chat".to_string(),
        CapDecl {
            fields: BTreeMap::new(),
            spends: BTreeMap::from([
                (TOKENS.to_string(), Kind::Budget),
                (SESSIONS.to_string(), Kind::Ceiling),
            ]),
        },
    );
    // Spawn declares its two dimensions and one narrowing field: which of the spores a run was
    // offered it may bring into being. The universe here is open, since a fixture spawns
    // whatever a case names; a host's is the set that launch actually offered.
    caps.insert(
        SPAWN.to_string(),
        CapDecl {
            fields: BTreeMap::from([(
                SPAWN_NAMES.to_string(),
                Universe::Names(
                    // Every name any case spawns under. Derived from the cases rather than
                    // guessed: a name missing here fails the `names` demand first and masks
                    // whatever the case was actually about, which is how the first version of
                    // this list was found to be short.
                    [
                        "a",
                        "b",
                        "brief",
                        "c",
                        "child",
                        "d",
                        "declares",
                        "declares_spawn",
                        "g",
                        "kid",
                        "late",
                        "middle",
                        "narrow",
                        "narrow_spore",
                        "needs",
                        "needs_fs",
                        "ok",
                        "quiet",
                        "r",
                        "s",
                        "stated",
                        "wants_data",
                        "z",
                    ]
                    .iter()
                    .map(|s| (*s).to_string())
                    .collect(),
                ),
            )]),
            spends: BTreeMap::from([
                (RUNS_SPAWNED.to_string(), Kind::Budget),
                (LIVE_RUNS.to_string(), Kind::Ceiling),
            ]),
        },
    );
    let quants = BTreeMap::from([
        (FUEL.to_string(), Kind::Budget),
        (MEMORY.to_string(), Kind::Ceiling),
        (ELAPSED.to_string(), Kind::Deadline),
        (TOKENS.to_string(), Kind::Budget),
        (SESSIONS.to_string(), Kind::Ceiling),
        (RUNS_SPAWNED.to_string(), Kind::Budget),
        (LIVE_RUNS.to_string(), Kind::Ceiling),
    ]);
    Decls { caps, quants }
}

pub fn world() -> Config {
    // The installed set IS the declared set (section 7), so `decls()` fixes both: `spawn`, `fs` and
    // `chat` are installed because they are declared. A name outside it -- `ROGUE` below -- is what
    // a case uses to ask for something that is not there.
    Config::new(decls())
}

/// The same, but with `fs` **required** rather than optional -- the only route to a refusal on the
/// spore's declarations. `requires` and `optional` are disjoint (section 2), so it cannot be both.
#[allow(dead_code)]
pub fn spore_needing_fs(name: &str) -> Spore {
    Spore::named(name).requiring("fs").optionally("chat").optionally(SPAWN)
}

/// A spore that requires everything it is given a chance to use, and runs no script of its own.
pub fn spore(name: &str) -> Spore {
    Spore::named(name).optionally("fs").optionally("chat").optionally(SPAWN)
}

/// A capability name NOTHING installs and nothing declares.
///
/// T8 -- every grant names only installed capabilities -- is about a state admission must refuse
/// into existence, so a suite whose every request names an installed capability cannot tell whether
/// admission refuses it or whether the state is merely unreachable by accident. This name is how a
/// case or the walk asks for one that is not there.
pub const ROGUE: &str = "nope";

/// A spore that **declares** the rogue name, so the declarations check passes it and the authority
/// check is what refuses -- which is the edge T8 stands on. With an undeclared name the request
/// dies earlier, at D18, and never reaches the capability half at all.
#[allow(dead_code)]
pub fn spore_naming_rogue(name: &str) -> Spore {
    Spore::named(name).optionally("fs").optionally("chat").optionally(SPAWN).optionally(ROGUE)
}

#[allow(dead_code)]
pub fn mount(p: &str) -> BTreeMap<String, Val> {
    BTreeMap::from([("mount".to_string(), Val::paths([p.to_string()]))])
}

pub fn fin(n: u64) -> Amount {
    Amount::Finite(n)
}

/// Admit a root run straight from the operator, panicking on refusal -- test setup, not a case.
pub fn root(cfg: &mut Config, name: &str, g: Grant) -> RunId {
    t::admit(cfg, OPERATOR, &spore(name), &g).expect("root admission is the test's own setup")
}

/// Every run's id and its meters, for a readable assertion.
#[allow(dead_code)]
pub fn meters(cfg: &Config, run: RunId, q: &str) -> (u64, u64, u64, u64) {
    let m = cfg.meter(run, q).expect("meter exists");
    (m.bound, m.balance, m.held, m.in_use)
}

#[allow(dead_code)]
pub fn live(cfg: &Config) -> Vec<RunId> {
    cfg.runs.keys().copied().collect()
}
