//! What one run is allowed to reach.
//!
//! A policy is the *grant* side of the design: the image declares what it may request, the
//! policy declares what this launch actually hands over, and the effective authority is the
//! intersection. A capability that is requested but not granted is refused at the call boundary
//! -- the guest gets a typed `denied` and may carry on -- unless the policy asks for a trap.
//!
//! **The decision is the model's.** A [`Policy`] holds a [`Grant`] and every check is
//! [`microbe_core::grant::permits`] -- section 4's demand-fits form -- rather than a predicate
//! written here. So the host narrows along the same algebra the model states its theorems over,
//! and a capability gaining a narrowing field costs a [`Decls`] entry rather than a new branch.
//!
//! Every check is recorded whether it passes or fails. An unrecorded refusal is invisible to the
//! operator, and a capability system nobody can observe is a capability system nobody trusts.

use crate::capability::Cap;
use microbe_core::grant::{CapDecl, Decls, Grant, Operation, QuantName, permits};
use microbe_core::quantity::{ELAPSED, FUEL, Kind, MEMORY};
use microbe_core::token::Reason;
use std::collections::BTreeMap;

/// The capability names this host brokers, re-exported from the capabilities themselves.
///
/// They were a second set of `const`s here, with `caps.rs`'s doc prose copied beside them and
/// already drifted in wording, `spawn` missing, and five of them read by nothing. Two names for
/// one string is how a field name drifts: renaming `env`'s field in `caps.rs` would have left
/// this copy reading `"names"` and anything using it building a restriction against a field no
/// capability declares. One definition, in the file that owns the capability.
pub use crate::caps::{
    ARGS, ENV, ENV_NAMES, FILES, FILES_PATHS, FS, FS_READ, FS_WRITE, MONOTONIC_CLOCK, RANDOM,
    SPAWN, STDIO, WALL_CLOCK,
};

/// Interfaces that confer nothing by being imported, so no manifest need declare them.
///
/// Two kinds. **Types** -- `wasi:io/streams` is how a stream is spoken about, and the authority
/// is holding one, which comes from `stdio`. **Plumbing** -- the `terminal-*` interfaces answer
/// "is this a terminal" and `exit` sets a status; a run holding neither still ends and still
/// writes nowhere. Importing these is what `std` does, not what a microbe asks for.
pub const AMBIENT: &[&str] = &[
    // `introspect` confers nothing -- knowing you were not given a clock is not a clock -- and
    // is always answered, so no manifest need declare it and one that could not would make a
    // microbe that asks what it holds unbuildable.
    "microbe:abi/introspect",
    "wasi:io/error",
    "wasi:io/poll",
    "wasi:io/streams",
    "wasi:cli/exit",
    "wasi:cli/terminal-input",
    "wasi:cli/terminal-output",
    "wasi:cli/terminal-stdin",
    "wasi:cli/terminal-stdout",
    "wasi:cli/terminal-stderr",
];

/// What a run would do in a directory.
///
/// Two path-set fields rather than one mount set and a mode: a mode field would hold one value
/// for the whole grant, so `/a` read-only beside `/b` read-write could not be said. Two sets say
/// it exactly, and the refusal then names *which* -- `write` where the path was fine and the act
/// was not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Read,
    ReadWrite,
}

impl Mode {
    pub fn writes(self) -> bool {
        matches!(self, Mode::ReadWrite)
    }
}

/// What this host declares for one run: every capability it brokers, and the shape each
/// narrows along.
///
/// Asked of the registry rather than written out here, so a capability's universe is stated
/// once -- in its own implementation -- and a host with a capability this crate never heard of
/// declares it the same way.
pub fn decls_from(
    registry: &crate::capability::Registry,
    cx: &crate::capability::Declared<'_>,
) -> wasmtime::Result<Decls> {
    let caps: BTreeMap<String, CapDecl> = registry
        .iter()
        .map(|c| Ok((c.name().to_string(), c.declare(cx)?)))
        .collect::<wasmtime::Result<_>>()?;
    Ok(Decls { quants: quantities(&caps), caps })
}

/// Every quantity this incubator knows, with its kind: the three a run consumes by **existing**,
/// which belong to no capability and whose set is closed (D23), and every dimension a capability
/// declares for itself.
///
/// Derived from the capability declarations rather than written out beside them, so a capability
/// that declares a dimension needs nothing here and the two cannot drift. An empty map was the
/// reason `Limits` could not become meters: a bound on a quantity the declarations do not carry
/// names nothing, so no meter could open and section 7's tree had no numbers in it.
fn quantities(caps: &BTreeMap<String, CapDecl>) -> BTreeMap<QuantName, Kind> {
    let mut quants = BTreeMap::from([
        (FUEL.to_string(), Kind::Budget),
        (ELAPSED.to_string(), Kind::Deadline),
        (MEMORY.to_string(), Kind::Ceiling),
    ]);
    for d in caps.values() {
        quants.extend(d.spends.iter().map(|(q, k)| (q.clone(), *k)));
    }
    quants
}

/// The declarations of the default registry, for a caller that has no registry of its own.
///
/// The names are handed over as an offered environment, which is how a launch without a
/// manifest declares one: what it offers is what exists. Nothing here can be refused, because
/// refusing is a manifest holding a launch to something and there is no manifest.
pub fn decls<I: IntoIterator<Item = String>>(declared_env: I) -> Decls {
    let run = crate::ProcessRequest {
        offers: crate::process::Offers::default().with(
            crate::caps::VARS,
            declared_env.into_iter().map(|n| (n, String::new())).collect::<Vec<_>>(),
        ),
        ..Default::default()
    };
    decls_from(&crate::capability::Registry::default(), &crate::capability::Declared { run: &run })
        .expect("a launch with no manifest is held to nothing, so no capability can refuse it")
}

/// The grants for one run.
///
/// **There is one way a capability can fail to be reached, and it is not being granted.** No
/// mode chooses between a refusal and a harsher one: a run that does not hold `fs` has no
/// preopens, so the directory does not exist for it, and a run reaching for an interface the host
/// never wired fails to instantiate at all. Both are the boundary itself rather than a reaction
/// to crossing it, which is why there is nothing here to configure.
#[derive(Debug, Clone, Default)]
pub struct Policy {
    grant: Grant,
}

impl Policy {
    /// A policy that is exactly this grant, for a child handed part of its parent's authority.
    pub fn from_grant(grant: Grant) -> Self {
        Self { grant }
    }

    /// Grants nothing at all: the compute-flavor profile.
    pub fn pure() -> Self {
        Self::default()
    }

    /// Grants the standard streams and args: the unix-tool profile.
    pub fn tool() -> Self {
        Self::pure().with_stdio().with_args()
    }

    /// Grants one capability, narrowed by whatever its own implementation makes of the tokens.
    ///
    /// **The one way to grant anything.** There used to be a builder per capability --
    /// `with_stdio`, `with_env_keys`, `with_dirs`, `with_files` -- which meant a new capability
    /// was ungrantable until someone added its own, and meant four places that knew how a
    /// restriction is spelled. The capability knows; this asks it.
    pub fn granting_in(
        mut self,
        registry: &crate::capability::Registry,
        cap: &str,
        tokens: &[String],
    ) -> Result<Self, wasmtime::Error> {
        let Some(c) = registry.get(cap) else {
            return Err(wasmtime::Error::msg(format!(
                "no capability named {cap:?}. This host brokers {}.",
                registry.names().join(", ")
            )));
        };
        let restriction = c.grant(tokens)?;
        // One call: `with_bare_cap(c)` IS `with_cap(c, Restriction::new())`, so the branch
        // that stood here distinguished nothing while reading like section 4's "granted with
        // nothing narrowed is not the same value as not granted" -- which `with_cap` holds.
        self.grant = std::mem::take(&mut self.grant).with_cap(c.name(), restriction);
        Ok(self)
    }

    /// The same against the **built-in** catalogue, for a caller that has no registry to hand.
    ///
    /// A capability an embedder added is not in that catalogue, so granting one goes through
    /// [`Policy::granting_in`] with the registry that brokers it -- `Runtime::registry()`.
    ///
    /// Panics on a name this host does not broker or a token it cannot read, because a grant
    /// written in Rust is written by the embedder rather than typed by an operator: it is a
    /// mistake in the program, not bad input.
    pub fn granting_with(self, cap: &str, tokens: &[&str]) -> Self {
        let tokens: Vec<String> = tokens.iter().map(|t| (*t).to_string()).collect();
        self.granting_in(&crate::capability::Registry::default(), cap, &tokens)
            .unwrap_or_else(|e| panic!("granting {cap}: {e:#}"))
    }

    /// Grants a capability that narrows along nothing.
    pub fn granting(self, cap: &str) -> Self {
        self.granting_with(cap, &[])
    }

    /// Grants the standard streams.
    pub fn with_stdio(self) -> Self {
        self.granting(crate::caps::STDIO)
    }

    /// Grants the command-line arguments.
    pub fn with_args(self) -> Self {
        self.granting(crate::caps::ARGS)
    }

    /// Grants `env`, narrowed to these names.
    pub fn with_env_keys<I, S>(self, keys: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let keys: Vec<String> = keys.into_iter().map(Into::into).collect();
        let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
        self.granting_with(crate::caps::ENV, &refs)
    }

    /// Grants `env` without narrowing it: **every name the image declared.**
    pub fn with_all_declared_env(self) -> Self {
        self.granting_with(crate::caps::ENV, &[])
    }

    /// Grants the filesystem: these directories, each at its own mode.
    pub fn with_dirs<I, S>(self, dirs: I) -> Self
    where
        I: IntoIterator<Item = (S, Mode)>,
        S: Into<String>,
    {
        let tokens: Vec<String> = dirs
            .into_iter()
            .map(|(p, m)| format!("{}:{}", p.into(), if m.writes() { "rw" } else { "ro" }))
            .collect();
        let refs: Vec<&str> = tokens.iter().map(String::as_str).collect();
        self.granting_with(crate::caps::FS, &refs)
    }

    /// Grants these files, by host path. Read-only, always.
    pub fn with_files<I, S>(self, paths: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let tokens: Vec<String> = paths.into_iter().map(Into::into).collect();
        let refs: Vec<&str> = tokens.iter().map(String::as_str).collect();
        self.granting_with(crate::caps::FILES, &refs)
    }

    /// What this policy hands over, as the model reads it.
    pub fn grant(&self) -> &Grant {
        &self.grant
    }

    /// Decides one request. Pure: deciding must never have a side effect, so that a denial
    /// provably leaves no trace.
    ///
    /// The whole decision is `permits`, and the reason it gives is carried through unchanged.
    pub fn check(&self, decls: &Decls, cap: &Cap) -> (Verdict, Option<Reason>) {
        // The request already carries its demand -- reading one off a request is the
        // capability's own job, which it did when it made this. Nothing here knows which
        // capability it is looking at.
        let operation =
            Operation { cap: cap.name.into(), name: cap.name.into(), demands: cap.demands.clone() };
        match permits(decls, self.grant.restriction(cap.name), &operation) {
            Ok(()) => (Verdict::Allow, None),
            Err(reason) => (Verdict::Deny, Some(reason)),
        }
    }
}

/// The answer to one capability check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Deny,
}

/// One recorded capability check.
#[derive(Debug, Clone)]
pub struct AuditEntry {
    pub cap: Cap,
    pub verdict: Verdict,
    /// What the refusal named, in section 5's vocabulary. `None` where it was allowed.
    pub reason: Option<Reason>,
    /// The spores this check was made inside, outermost first: empty for the run that owns the
    /// audit, `["fmt"]` for one its child made, `["fmt", "lint"]` for a grandchild's.
    ///
    /// **An audit that stopped at the first delegation would describe the least interesting
    /// run in the tree.** A parent's record says what it handed on; without this it would not
    /// say what was then done with it.
    pub within: Vec<String>,
}

/// Every capability check made by one run **and everything it spawned**, in order.
#[derive(Debug, Clone, Default)]
pub struct Audit {
    entries: Vec<AuditEntry>,
}

impl Audit {
    pub fn record(&mut self, cap: Cap, verdict: Verdict, reason: Option<Reason>) {
        self.entries.push(AuditEntry { cap, verdict, reason, within: Vec::new() });
    }

    /// Take in everything a child decided, naming the spore it was.
    ///
    /// The entries arrive where the parent joined the child rather than when the child made
    /// them, because a join is the first moment the parent can hold them. What they keep exactly
    /// is their order among themselves and which run they belong to.
    pub fn absorb(&mut self, spore: &str, entries: Vec<AuditEntry>) {
        self.entries.extend(entries.into_iter().map(|mut e| {
            e.within.insert(0, spore.to_string());
            e
        }));
    }

    pub fn entries(&self) -> &[AuditEntry] {
        &self.entries
    }
}
