//! What a run was, written down so it can be audited afterwards.
//!
//! **An audit artifact and nothing more.** Split along what an auditor asks: [`RunRecord::grant`],
//! [`RunRecord::inputs`], [`RunRecord::substitutes`] and [`RunRecord::limits`] are what the run
//! was *given*, [`RunRecord::audit`] is what it then *asked for* and what was decided, and
//! [`RunRecord::outcome`] is how it *ended*. A field that is none of those does not belong here.
//!
//! It carries no verdict about whether the run could be repeated, and there is no command that
//! reruns one. Such a verdict can only be computed from the grant, and a run granted no clock
//! can still read a directory whose files have changed since or an input this does not hold --
//! so the document would assert something about the world while computing something about the
//! grant. The facts go in; the conclusions are the reader's.
//!
//! The model's section 16 is *The run record* and is unwritten. This is its first real customer,
//! and is deliberately the working thing rather than a guess ahead of one.

use std::collections::BTreeMap;

use microbe_core::grant::Grant;
use microbe_core::shape::{Amount, Val};
use serde::{Deserialize, Serialize};

use crate::policy::Verdict;
use crate::process::{Exit, ProcessOutcome, ProcessRequest};

/// Which image ran.
///
/// **The digest is the identity and the name is a label.** Nothing stops an author rebuilding
/// with changes and keeping `0.1.0`, so the name is what the image calls itself, read out of its
/// own manifest -- useful for recognising a record six months later, and never what anything
/// matches on. Docker makes the same split: a registry resolves `name:tag` to a digest, tags
/// move, and a deployment that wants the same bytes pins the digest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageRef {
    pub digest: String,
    /// What the image's manifest calls it. Absent where it carries no manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// One value in a narrowing, as the record writes it.
///
/// A mirror of section 4's `Val`, because the model depends on nothing and so cannot derive
/// serde. The variants are its variants and nothing here decides anything: the point is that a
/// grant round-trips exactly, whatever capability wrote it, including one this binary has never
/// heard of.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ValRef {
    Names(Vec<String>),
    Paths(Vec<String>),
    /// `None` is unbounded, which is the normal case (D8).
    Amount(Option<u64>),
}

impl ValRef {
    fn of(v: &Val) -> Self {
        match v {
            Val::Names(s) => ValRef::Names(s.iter().cloned().collect()),
            Val::Paths(s) => ValRef::Paths(s.iter().cloned().collect()),
            Val::Amount(Amount::Finite(n)) => ValRef::Amount(Some(*n)),
            Val::Amount(Amount::Unbounded) => ValRef::Amount(None),
        }
    }

    fn val(&self) -> Val {
        match self {
            ValRef::Names(s) => Val::Names(s.iter().cloned().collect()),
            ValRef::Paths(s) => Val::paths(s.clone()),
            ValRef::Amount(Some(n)) => Val::Amount(Amount::Finite(*n)),
            ValRef::Amount(None) => Val::Amount(Amount::Unbounded),
        }
    }
}

/// What the run was allowed to reach.
///
/// **Derived from the grant, not from a list of the capabilities this binary ships.** It used to
/// have one field per built-in narrowing -- `env`, `dirs_read`, `dirs_write`, `files` -- with
/// `capabilities` holding only those that narrow along nothing. A capability an embedder added
/// that narrowed along anything else fell between the two and was recorded as nothing at all:
/// not refused, not named, absent. Measured, on a host brokering exactly one such capability
/// with one value granted, the whole section read `{}`.
///
/// Now every capability the grant holds appears under its own name, with its narrowing spelled
/// in its own field names. One that narrows along nothing has an empty map, which is the
/// difference between "held, unrestricted" and "not held".
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GrantRef {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub held: BTreeMap<String, BTreeMap<String, ValRef>>,
}

/// What each capability was handed or stood in with, under its own name.
///
/// The same keying as [`GrantRef::held`], so one capability reads the same in both halves of
/// the record: `grant.held["fs"]` is what a run was allowed to reach and `inputs["fs"]` is what
/// was there to reach. It used to be a field per built-in -- `env`, `mounts`, `files`,
/// `spores` -- which named four capabilities in a struct every capability shares, and had no
/// place at all for one an embedder added.
///
/// The value is whatever that capability's [`crate::capability::Capability::input`] or
/// [`crate::capability::Capability::substitute`] returned, because what was handed over does
/// not describe itself the way a grant does.
pub type Given = BTreeMap<String, serde_json::Value>;

/// The limits the run was held to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LimitsRef {
    pub memory: u64,
    pub wall_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fuel: Option<u64>,
    pub output: u64,
    /// How much delegating the subtree was allowed. Absent is unbounded, which is the normal
    /// case (D8). Recorded because a refusal is unreadable without it: an audit showing a
    /// second spawn denied, with nothing saying what denied it, describes a run nobody can
    /// account for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spawns: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_runs: Option<u64>,
}

/// What came out. **Digests rather than bytes**: a record stays small, and output a person might
/// not want copied does not end up in a file they pass around.
///
/// The two are absent where the host never saw the bytes, which is the case when the streams were
/// inherited rather than captured -- so a record says what it holds and is silent about the
/// rest, rather than recording an absence as a value.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OutcomeRef {
    pub exit: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_sha256: Option<String>,
}

/// One capability check, as the audit saw it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckRef {
    pub cap: String,
    pub verdict: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Which spores this check happened inside, outermost first. Absent for the run itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub within: Vec<String>,
}

/// One run, in full.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunRecord {
    pub image: ImageRef,
    /// Which function was driven, as `interface#function`.
    ///
    /// Nothing else carries it: an image can export several, resolution
    /// prefers one, and driving another is a different run. Written out in full rather than as
    /// a kind, because a kind is exactly what a microbe does not have -- what the host did with
    /// this function was read off *its* signature.
    pub entry: String,

    // What the run was given.
    pub grant: GrantRef,
    /// What each capability was handed, under its own name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inputs: Given,
    /// What stood in for each capability that was withheld, under its own name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub substitutes: Given,
    pub limits: LimitsRef,

    // What it then did.
    pub outcome: OutcomeRef,
    pub audit: Vec<CheckRef>,
}

impl RunRecord {
    /// Write down a run that has finished.
    ///
    /// **The registry is here for one half of the document and not the other.** The grant is
    /// read off itself: it states its capabilities and their narrowing in section 4's
    /// vocabulary, so nothing has to be asked. What each capability was *handed* has no such
    /// vocabulary, so every capability is asked how its own offer reads. That asymmetry is the
    /// whole shape of this function.
    pub fn of(
        registry: &crate::capability::Registry,
        digest: String,
        entry: String,
        manifest: Option<&crate::manifest::Manifest>,
        req: &ProcessRequest,
        out: &ProcessOutcome,
    ) -> Self {
        let grant = GrantRef::of(req.policy.grant());

        let mut inputs = Given::new();
        let mut substitutes = Given::new();
        for cap in registry.iter() {
            if let Some(v) = cap.input(req) {
                inputs.insert(cap.name().to_string(), v);
            }
            if let Some(v) = cap.substitute(req) {
                substitutes.insert(cap.name().to_string(), v);
            }
        }

        RunRecord {
            image: ImageRef {
                digest,
                name: manifest.map(|m| m.microbe.name.clone()),
                version: manifest.map(|m| m.microbe.version.clone()),
            },
            entry,
            grant,
            inputs,
            substitutes,
            limits: LimitsRef {
                memory: req.limits.memory as u64,
                wall_ms: req.limits.wall.as_millis() as u64,
                fuel: req.limits.fuel,
                output: req.limits.output as u64,
                spawns: req.limits.spawns,
                live_runs: req.limits.live_runs,
            },
            outcome: OutcomeRef {
                exit: exit_word(&out.exit),
                // Only where the host held the bytes. Inherited streams went straight past it.
                stdout_sha256: (!out.stdout.is_empty()).then(|| sha256_hex(&out.stdout)),
                stderr_sha256: (!out.stderr.is_empty()).then(|| sha256_hex(&out.stderr)),
            },
            audit: out
                .audit
                .iter()
                .map(|e| CheckRef {
                    cap: describe(&e.cap),
                    verdict: match e.verdict {
                        Verdict::Allow => "allow".into(),
                        Verdict::Deny => "deny".into(),
                    },
                    reason: e.reason.as_ref().map(why),
                    within: e.within.clone(),
                })
                .collect(),
        }
    }
}

impl GrantRef {
    /// Read off the grant itself, so nothing can fall between a fixed set of fields.
    ///
    /// The registry is not consulted and does not need to be: a grant already states which
    /// capabilities it holds and how each is narrowed, in section 4's own vocabulary.
    pub fn of(grant: &Grant) -> Self {
        GrantRef {
            held: grant
                .cap_names()
                .map(|c| {
                    let fields = grant
                        .restriction(c)
                        .map(|r| r.iter().map(|(f, v)| (f.clone(), ValRef::of(v))).collect())
                        .unwrap_or_default();
                    (c.clone(), fields)
                })
                .collect(),
        }
    }

    /// Build the policy this grant describes: the authority half of the run, read back out.
    pub fn to_policy(&self) -> crate::Policy {
        let grant = self.held.iter().fold(Grant::new(), |g, (cap, fields)| {
            if fields.is_empty() {
                return g.with_bare_cap(cap);
            }
            g.with_cap(cap, fields.iter().map(|(f, v)| (f.clone(), v.val())).collect())
        });
        crate::Policy::from_grant(grant)
    }
}

/// A capability as the record names it: the name, and what it was about where that differs per
/// check.
///
/// The capability already said how it spells the subject, so there is nothing per-capability
/// here and a record can carry one this crate never heard of.
fn describe(cap: &crate::capability::Cap) -> String {
    match &cap.subject {
        Some(subject) => format!("{}:{}", cap.name, subject.replace(' ', ":")),
        None => cap.name.to_string(),
    }
}

/// What the refusal was against. The capability is already the row's `cap`, so this says only
/// which *kind* of thing did not fit -- the capability itself, or one of its fields by name.
fn why(reason: &microbe_core::token::Reason) -> String {
    use microbe_core::token::Reason;
    match reason {
        Reason::Capability(_) => "not granted".into(),
        Reason::Field(_, f) => format!("outside the grant's `{f}`"),
        Reason::Quantity(q) => format!("quantity `{q}`"),
        Reason::Handle => "handle".into(),
        Reason::Undecomposed => "undecomposed".into(),
    }
}

fn exit_word(exit: &Exit) -> String {
    match exit {
        Exit::Ok => "ok".into(),
        Exit::Failed => "failed".into(),
        Exit::Code(c) => format!("code {c}"),
        Exit::Timeout => "wall-clock budget".into(),
        Exit::OutOfFuel => "instruction budget".into(),
        Exit::MemoryLimit => "memory ceiling".into(),
        Exit::TableLimit => "table ceiling".into(),
        Exit::Uninstantiable(m) => format!("would not instantiate: {m}"),
        Exit::Trap(m) => format!("trap: {m}"),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}
