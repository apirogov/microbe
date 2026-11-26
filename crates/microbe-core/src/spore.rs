//! The one thing standing in for a real guest.
//!
//! A spore is its manifest plus a **scripted list of intended effects**. The model interprets the
//! script; there is no wasm, no process and no thread. That is the whole mock, and it is honest
//! about what it cannot show: A1 (sole channel) and A3 (fidelity) are trivially satisfied here
//! because this file is what supplies the effects, which is exactly why R11 and R12 record them
//! as a realization's to establish and not the model's.

use crate::config::SporeId;
use crate::config::Values;
use crate::grant::{CapName, FieldName, Grant, QuantName};
use crate::shape::Val;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default)]
pub struct Spore {
    pub digest: SporeId,
    /// Capabilities the spore cannot run without, each with any minimum the author declares.
    pub requires: BTreeMap<CapName, BTreeMap<FieldName, Val>>,
    /// Those it can run without and will use if granted, each with any minimum the author
    /// declares. A floor on an optional capability is a real thing to say -- *if you give me a
    /// cache at all, give me at least this much, because a smaller one is worse than none* -- and
    /// it binds only when the capability is granted. Disjoint from `requires`.
    pub optional: BTreeMap<CapName, BTreeMap<FieldName, Val>>,
    /// The input names the manifest declares, which confer no authority (D9). They are part of the
    /// run's own surface, not of its grant, and nothing here is compared against them.
    pub inputs: BTreeSet<String>,
    pub script: Vec<Step>,
}

/// One intended effect. A read of the run's own surface is not one and needs no step: it moves no
/// state, so there is nothing for a transition to do with it.
#[derive(Clone, Debug)]
pub enum Step {
    /// A capability call, carrying its arguments and the most it may spend on each budget
    /// dimension. What comes back is the implementation's; a fixed script cannot choose it.
    Call {
        capability: CapName,
        operation: String,
        arguments: Values,
        figures: BTreeMap<QuantName, u64>,
    },
    /// `open` on the spawn capability: spawn a run and take a handle to it (D30).
    Spawn {
        spore: SporeId,
        grant: Grant,
    },
    /// Guest instructions, which pass through no call -- how `fuel` is charged. A **budget** only:
    /// whatever interprets a script rejects a quantity whose kind does not match the step, which
    /// is section 6's split between `spend` and `take`/`release` and is not checked here.
    Burn {
        quantity: QuantName,
        amount: u64,
    },
    /// A ceiling growing and freeing -- how `memory` moves.
    Grow {
        quantity: QuantName,
        amount: u64,
    },
    Shrink {
        quantity: QuantName,
        amount: u64,
    },
}

impl Spore {
    pub fn named(digest: &str) -> Self {
        Spore { digest: digest.into(), ..Default::default() }
    }

    pub fn requiring(mut self, c: &str) -> Self {
        assert!(!self.optional.contains_key(c), "requires and optional are disjoint (section 2)");
        self.requires.insert(c.into(), BTreeMap::new());
        self
    }

    pub fn optionally(mut self, c: &str) -> Self {
        assert!(!self.requires.contains_key(c), "requires and optional are disjoint (section 2)");
        self.optional.insert(c.into(), BTreeMap::new());
        self
    }

    /// An optional capability with a floor on one of its fields.
    pub fn optionally_at_least(mut self, c: &str, f: &str, v: Val) -> Self {
        assert!(!self.requires.contains_key(c), "requires and optional are disjoint (section 2)");
        self.optional.entry(c.into()).or_default().insert(f.into(), v);
        self
    }

    pub fn running(mut self, script: Vec<Step>) -> Self {
        self.script = script;
        self
    }

    /// The capability names a grant may carry: `requires + optional`, well defined because the
    /// two are disjoint. Admission refuses a grant naming anything else (D18).
    pub fn declared(&self) -> BTreeSet<CapName> {
        self.requires.keys().chain(self.optional.keys()).cloned().collect()
    }

    /// Every capability the manifest names, with the field floors it declared for it (D36).
    pub fn minima_by_capability(
        &self,
    ) -> impl Iterator<Item = (&CapName, &BTreeMap<FieldName, Val>)> {
        self.requires.iter().chain(self.optional.iter())
    }
}
