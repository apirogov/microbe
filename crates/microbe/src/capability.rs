//! What a capability *is*, as far as the host is concerned.
//!
//! One trait, one implementation per capability, and nothing outside an implementation knows
//! which capabilities exist. Before this, a capability was spread across eight places -- a `Cap`
//! variant, a `demand` arm, a `decls` entry, a `Policy` builder, a wiring block, an `interface`
//! arm, a substitute field and a command-line flag -- so adding one meant editing all of them
//! and getting any of them wrong meant a capability that was grantable but never checked, or
//! checked but never wired. The failure mode of a scattered definition is a hole in the sandbox,
//! which is the one failure this project exists to prevent.
//!
//! So a capability answers for itself: what it is called, what it gates, what a grant of it
//! narrows along, how an operator spells one, what a run asks of it, and how what was allowed
//! reaches the guest. The host does the same six things to every entry in the registry and has
//! no way to say "except this one".
//!
//! **That is also what makes it pluggable.** An embedder with a capability of its own writes one
//! implementation and registers it; it needs no change here, and it cannot get a weaker check
//! than the built-in ones because there is only one check.

use std::collections::BTreeMap;

use microbe_core::grant::{CapDecl, Restriction};
use microbe_core::shape::Val;
use wasmtime::Result;

use crate::pipe::CappedPipe;
use crate::process::ProcessRequest;

/// One request against one capability: what is being asked for, said in the algebra's terms.
///
/// Data rather than a variant per capability. A demand is already a map from field name to a
/// value in that field's universe -- section 4's vocabulary -- so a capability that narrows
/// along something new needs no new shape here, only a new implementation that fills this in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cap {
    /// Which capability. The model's `CapName`.
    pub name: &'static str,
    /// What this request demands of each of the capability's fields. Empty where the capability
    /// narrows along nothing: holding it is the whole of it, and the name alone decides.
    pub demands: BTreeMap<String, Val>,
    /// How the capability spells this request to a reader -- `FOO`, `/tmp rw`. Carried rather
    /// than derived, so an audit or a record can be read back without consulting the registry.
    pub subject: Option<String>,
}

impl Cap {
    /// A request against a capability that narrows along nothing.
    pub fn bare(name: &'static str) -> Self {
        Self { name, demands: BTreeMap::new(), subject: None }
    }

    /// A request against one field of one capability.
    pub fn on(name: &'static str, field: &str, value: Val, subject: impl Into<String>) -> Self {
        Self {
            name,
            demands: BTreeMap::from([(field.to_string(), value)]),
            subject: Some(subject.into()),
        }
    }

    /// Whether this is a request against the named capability.
    pub fn is(&self, name: &str) -> bool {
        self.name == name
    }

    /// The request as an operator reads it: the capability, and what it was against.
    pub fn render(&self) -> String {
        match &self.subject {
            Some(subject) => format!("{} {subject}", self.name),
            None => self.name.to_string(),
        }
    }
}

/// One request and what the policy said about it.
///
/// Kept in the order the requests were made, so a capability can line its own decisions up
/// with whatever it made them about without matching on text.
#[derive(Debug, Clone)]
pub struct Decided {
    pub cap: Cap,
    pub verdict: crate::policy::Verdict,
}

impl Decided {
    pub fn allowed(&self) -> bool {
        self.verdict == crate::policy::Verdict::Allow
    }
}

/// What the host declares for one run, which a capability reads its universes out of.
///
/// The universe of a field is not fixed: `env`'s names are whatever the image declared for this
/// run, so a capability is told rather than assuming.
pub struct Declared<'a> {
    /// The launch, which a capability reads its own universe out of.
    ///
    /// It carried `env: &[String]` and `offered: &[(String, String)]` as well -- the names an
    /// image declares and the environment resolved against them -- which answered for one
    /// capability and no other, and meant the host resolved an environment before any
    /// capability was asked. `env` now does that for itself, out of its own key and the
    /// manifest, and this struct names nothing.
    pub run: &'a ProcessRequest,
}

impl<'a> Declared<'a> {
    /// What every capability was handed. `files` is the case that shows why a capability reads
    /// its own universe here: a manifest declares environment variable names and no files, so
    /// for `files` the launch *is* the declaration, and a grant naming one the launch never
    /// offered is refused rather than covering nothing in silence.
    pub fn offers(&self) -> &'a crate::process::Offers {
        &self.run.offers
    }
}

/// The run under construction, which a capability wires what it was granted into.
pub struct Wiring<'a> {
    /// The context being built. Most capabilities reach the guest through this.
    pub builder: &'a mut wasmtime_wasi::WasiCtxBuilder,
    /// What the launch asked for. A capability reads its own part of it and nothing else.
    pub run: &'a ProcessRequest,
    /// Anything a capability made that must **outlive the run**, parked so it is not dropped.
    ///
    /// `files` has no WASI preopen to use, so it synthesises a directory holding exactly the
    /// granted file; dropping that `TempDir` would pull the files out from under a running
    /// guest. Nothing ever reads this back -- every caller binds it and ignores it -- so it
    /// asks nothing of what goes in but that it live long enough, and is a `Vec<TempDir>` for
    /// no capability in particular.
    pub keep: &'a mut Vec<Box<dyn std::any::Any + Send + Sync>>,
    /// The run's three stream ends, filled by whichever capability owns the streams. A rung
    /// that passes handles rather than binding them opens them onto these same ends, so both
    /// routes lead to one place.
    pub streams: &'a mut Option<Ends>,
}

/// Where one run's three streams lead.
///
/// A source and two destinations rather than streams: each can be opened more than once -- the
/// instance's own `wasi:cli` stream and a handle in a filter's signature -- and the whole point
/// is that every opening leads to the same end.
pub struct Ends {
    pub input: crate::process::Source,
    pub out: crate::process::Destination,
    pub err: crate::process::Destination,
}

impl Ends {
    /// The buffer an output end is read back from, where it is a captured one.
    pub fn out_pipe(&self) -> Option<&CappedPipe> {
        self.out.pipe()
    }

    pub fn err_pipe(&self) -> Option<&CappedPipe> {
        self.err.pipe()
    }
}

/// A typed name for something a capability keeps beside a run.
///
/// **The name and the type travel together**, so a capability cannot read its own data back at
/// the wrong type: the key is one const in the capability's own file and both ends use it. The
/// `Any` underneath never reaches a call site.
///
/// The name is the capability's own, which is what keeps two from colliding -- the same rule the
/// registry already resolves names by.
pub struct Key<T> {
    pub(crate) cap: &'static str,
    marker: std::marker::PhantomData<fn() -> T>,
}

impl<T> Key<T> {
    pub const fn new(cap: &'static str) -> Self {
        Self { cap, marker: std::marker::PhantomData }
    }
}

impl<T> Clone for Key<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Key<T> {}

/// One capability the host brokers.
///
/// Every method is about this capability alone, and the host calls the same ones on every
/// entry in the registry. A capability that narrows along nothing implements four of them.
pub trait Capability: Send + Sync + 'static {
    /// The name a grant uses. The model's `CapName`, and what `--grant` takes.
    fn name(&self) -> &'static str;

    /// One line for `--help`: what granting this means, and what it costs to grant.
    fn about(&self) -> &'static str;

    /// How an operator spells the argument, where it takes one. `None` is a capability that
    /// narrows along nothing: `--grant stdio` is the whole of it.
    fn syntax(&self) -> Option<&'static str> {
        None
    }

    /// The interface ids this capability gates, **exactly as a component imports them**.
    ///
    /// This is the one mapping from a capability to what it answers for, and it is matched
    /// against a real import list -- so every entry here is an id that can appear in a binary,
    /// never a label. One interface may serve two capabilities: `wasi:cli/environment` carries
    /// `get-arguments` and `get-environment` alike, so declaring either covers the import and
    /// the *grant* is what still separates them.
    fn interfaces(&self) -> &'static [&'static str];

    /// The same thing as an operator reads it, for `microbe capabilities` and the audit.
    ///
    /// Defaults to [`Capability::interfaces`] and is overridden only where one interface serves
    /// two capabilities, which an id alone cannot distinguish: `wasi:cli/environment#env` says
    /// which half of it `env` is about. A display name is never matched against anything, which
    /// is why it may say something no binary ever imports.
    fn gates(&self) -> &'static [&'static str] {
        self.interfaces()
    }

    /// The fields a grant of this narrows along, and the universe of each.
    ///
    /// The default is a capability that narrows along nothing, which is the common case.
    ///
    /// **A capability may refuse the launch here**, which is where `env` enforces what an image
    /// declared: supplying a name the manifest does not list, or omitting a required one, is
    /// refused before anything is wired. The alternative was the host resolving an environment
    /// up front so that one capability could be handed the answer.
    fn declare(&self, _cx: &Declared<'_>) -> Result<CapDecl> {
        Ok(CapDecl::default())
    }

    /// Turns the operator's tokens into a narrowing of this capability.
    ///
    /// Every token the launch passed for this capability at once, because a grant is one
    /// restriction however many times the flag was repeated: `--grant dir=a --grant dir=b` is
    /// one `fs` grant over both. An empty slice is the capability granted without narrowing.
    ///
    /// The default accepts no token, which is what a capability that narrows along nothing
    /// should do -- and refusing one out loud beats silently ignoring it.
    fn grant(&self, tokens: &[String]) -> Result<Restriction> {
        if let Some(first) = tokens.first() {
            wasmtime::error::bail!(
                "--grant {}={first}: {} takes no argument, it is held or it is not",
                self.name(),
                self.name()
            );
        }
        Ok(Restriction::default())
    }

    /// What those same tokens hand over, for a capability whose grant names a *thing* rather
    /// than only permission to reach one.
    ///
    /// **A grant and the offer it narrows come from one token list.** `fs=/data:ro` says both
    /// which directory is reachable and that there is a directory there to reach: the
    /// restriction without the mount grants authority over nothing, and the mount without the
    /// restriction is a preopen the policy will refuse. Writing them separately is how they
    /// drift, so the capability that reads the token produces both.
    ///
    /// The default adds nothing, which is right for every capability whose grant is permission
    /// alone -- `stdio`, the clocks, `random`, `spawn`. `env` is the other kind again: its
    /// values come from the launch's environment rather than from the grant, so a name is a
    /// selection from what was offered and not an offer of its own.
    fn offer(&self, _tokens: &[String], _into: &mut crate::process::Offers) -> Result<()> {
        Ok(())
    }

    /// Add whatever interface this capability answers for to the linker.
    ///
    /// **A capability that answers calls rather than gating existing ones needs this, and
    /// without it cannot exist outside this crate.** Gating is the common case -- `fs` and the
    /// clocks decide whether stock WASI is wired and add nothing of their own -- so the default
    /// is to add nothing.
    ///
    /// The three interfaces the host links unconditionally are not capabilities and do not come
    /// through here: WASI is the base every component is built against, `microbe:abi/introspect`
    /// tells a run what it holds and confers nothing, and `microbe:abi/spawn` dispatches to the
    /// model's own transitions and so is the one thing an incubator cannot answer another way.
    /// Everything else is a plugin, including every capability this crate happens to ship.
    fn link(&self, _linker: &mut wasmtime::component::Linker<crate::ctx::Ctx>) -> Result<()> {
        Ok(())
    }

    /// What this run asks of this capability: one request per thing to decide.
    ///
    /// `stdio` asks once; `env` asks once per variable the launch offered; `fs` once per mount.
    /// A capability a run does not touch returns nothing and is never checked, which is what
    /// keeps an audit a list of real decisions rather than a roll call.
    fn requests(&self, cx: &Declared<'_>) -> Vec<Cap>;

    /// Hands over what was allowed.
    ///
    /// `decided` is [`Capability::requests`]'s own list with a verdict against each, in the
    /// same order -- so a capability that made one request per mount can walk its mounts and
    /// this together. A capability refused everything usually wires nothing, because nothing
    /// wired is nothing reachable; the three whose interface answers with a value whatever you
    /// do are the ones that implement the refused case.
    fn wire(&self, _decided: &[Decided], _cx: &mut Wiring<'_>) -> Result<()> {
        Ok(())
    }

    /// How what this capability was handed appears in a run record, under its own name.
    ///
    /// **A grant describes itself and an offer does not**, which is the whole reason this
    /// exists. A `Restriction` is a map from field name to a value in section 4's vocabulary,
    /// so [`crate::record::GrantRef`] reads the authority half off the grant without asking
    /// anyone. What was *handed over* is an `Arc<dyn Any>`: it has no vocabulary, describes
    /// nothing about itself, and the record cannot derive it. So the capability that put it
    /// there says how it reads.
    ///
    /// `None` is a capability that was handed nothing, or that has decided its offer does not
    /// belong in a document people pass around. **That second case is a real choice and this is
    /// where it is made** -- a capability holding a credential writes `None` here and the
    /// record is correct rather than merely silent. The audit still says it was granted.
    ///
    /// By reference where there is a choice: a mount records the two paths and the mode, never
    /// the files, the same way an outcome records a digest rather than the bytes.
    fn input(&self, _run: &ProcessRequest) -> Option<serde_json::Value> {
        None
    }

    /// What stood in for this capability where it was **withheld**, which is not an input.
    ///
    /// A seed handed to a generator nobody granted is not something the run was given; it is
    /// what the host put where a capability was not. The record keeps the two apart, so this is
    /// its own answer rather than a second kind of [`Capability::input`] -- and the two are
    /// disjoint in practice, because the capabilities with something to stand in are exactly
    /// the ones with nothing to hand over.
    ///
    /// Answer `None` where this capability *was* granted: there was nothing to stand in for,
    /// and saying otherwise records something that did not happen. `crate::ungranted` has the
    /// reason only three capabilities implement this at all.
    fn substitute(&self, _run: &ProcessRequest) -> Option<serde_json::Value> {
        None
    }
}

/// Every capability this host brokers, in the order they are decided.
///
/// A `Runtime` holds one. The built-in set is nine: eight answered by WASI, and `spawn`,
/// whose interface the host links itself. An embedder
/// adds its own with [`Registry::with`], and from that moment it is indistinguishable from a
/// built-in one -- same check, same audit, same command-line surface.
pub struct Registry {
    caps: Vec<Box<dyn Capability>>,
}

impl Registry {
    /// An empty registry: a host that brokers nothing.
    pub fn empty() -> Self {
        Self { caps: Vec::new() }
    }

    /// Adds a capability. A second one under the same name replaces the first, so an embedder
    /// can substitute its own implementation of a built-in.
    pub fn with(mut self, cap: impl Capability) -> Self {
        let name = cap.name();
        self.caps.retain(|c| c.name() != name);
        self.caps.push(Box::new(cap));
        self
    }

    pub fn iter(&self) -> impl Iterator<Item = &dyn Capability> {
        self.caps.iter().map(|c| c.as_ref())
    }

    /// The capability of that name, if this host brokers one.
    pub fn get(&self, name: &str) -> Option<&dyn Capability> {
        self.caps.iter().find(|c| c.name() == name).map(|c| c.as_ref())
    }

    /// Every name, for an error message that has to list them.
    /// Is this import answered by one of these declared capabilities, or by nothing in
    /// particular?
    ///
    /// **The one mapping from a capability to the interfaces it gates**, asked of the
    /// capabilities themselves. There used to be a second copy of it as a `match` in `policy`,
    /// feeding the build-time check while this one fed the audit -- so the two had to agree and
    /// nothing made them, and an embedder's own capability was in one and not the other, which
    /// made every import of it read as undeclared at build.
    ///
    /// Versions are compared loosely on purpose: a guest's version comes from its toolchain, and
    /// a manifest that had to track it would go stale on a compiler upgrade.
    pub fn covers(&self, import: &str, declared: &[String]) -> bool {
        fn base(s: &str) -> &str {
            s.split_once('@').map(|(h, _)| h).unwrap_or(s)
        }
        let i = base(import);
        crate::policy::AMBIENT.contains(&i)
            // Both sides, which is what "loosely" has to mean. Stripping the import alone made a
            // capability that declared a versioned id -- the spelling the WIT world uses, so the
            // one an embedder copies -- cover nothing at all, silently, and the author was then
            // told their manifest did not request an interface they had just declared.
            || declared
                .iter()
                .filter_map(|c| self.get(c))
                .any(|c| c.interfaces().iter().any(|d| base(d) == i))
    }

    pub fn names(&self) -> Vec<&'static str> {
        self.caps.iter().map(|c| c.name()).collect()
    }
}

impl Default for Registry {
    /// The capabilities a microbe host brokers out of the box.
    fn default() -> Self {
        use crate::caps;
        Self::empty()
            .with(caps::Stdio)
            .with(caps::Args)
            .with(caps::Env)
            .with(caps::Fs)
            .with(caps::Files)
            .with(caps::WallClock)
            .with(caps::MonotonicClock)
            .with(caps::Random)
            .with(caps::Spawn)
    }
}
