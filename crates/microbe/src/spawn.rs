//! `microbe:abi/spawn`: a microbe bringing another into being, under its own authority.
//!
//! **The one capability an incubator cannot answer any other way.** Every other capability is
//! answered by code that could be swapped for other code without a grant being rewritten; these
//! four operations dispatch to transitions of the model's own -- `open` to admission, `start`
//! and `join` to the transitions of those names, `close` to termination -- so there is nothing
//! here for an implementation to decide differently, and everything that decides anything is in
//! `microbe-core`.
//!
//! What that buys, concretely: a child is **a run in its parent's tree**, not a tree of its own.
//! Its memory ceiling and fuel budget are reserved out of its parent's balances at `open`, its
//! slot is held against `live-runs` until it ends, and its spawn is charged to `runs-spawned`
//! cumulatively over the subtree. A parent cannot escape its own limits by delegating, because
//! there is one set of meters and the child draws on them.
//!
//! **There is one narrowing algebra and one grant spelling**, and this edge uses both. What an
//! operator writes on the command line to narrow a run's authority is what a parent writes to
//! narrow its child's, parsed by the capability itself and checked by the same narrowing
//! invariant. The operator-to-root edge and the parent-to-child edge are not two mechanisms
//! that must be kept in agreement; they are one mechanism, applied twice.
//!
//! **A child runs from `start`, and `join` waits for it.** The model's `start` records what a
//! run was started with and its `join` takes the result; it does not say when a guest makes
//! progress, but a `start` that returned and left the child idle until it was joined would make
//! the operation's own promise false -- a parent that starts two children before joining either
//! would have delegated nothing, and a parent that never joins would have run nothing. So the
//! child goes on the runtime at `start`, and what `join` does is wait.
//!
//! Two guests therefore make progress together, cooperatively: a child runs while its parent is
//! at an await, which is every host call the parent makes. One tree and one set of meters serve
//! both, which is what the shared configuration was for -- two children drawing on one pool is
//! the same claim whether they draw on it in turn or at once.

use std::collections::BTreeMap;

use crate::capability::Cap;
use crate::ctx::Ctx;
use crate::image::Image;
use crate::limits::Limits;
use crate::policy::{Policy, Verdict};
use crate::process::{ProcessRequest, Stdout};
use crate::tree::Tree;

wasmtime::component::bindgen!({
    path: "wit",
    world: "spawning",
    imports: { default: async },
    with: { "microbe:abi/spawn.child": Child },
});

use self::microbe::abi::spawn::{Completion, Host, HostChild, Refusal};

/// A live child run, as the parent holds it.
///
/// It owns no `Config`: `tree` is a view of the one its parent lives in, remembering only which
/// run the child is. Dropping this is `close`.
pub struct Child {
    tree: Tree,
    /// What the parent named it, for the audit: a check this child makes is reported as having
    /// happened inside this spore.
    spore: String,
    image: Image,
    policy: Policy,
    limits: Limits,
    /// What this child is offered: its parent's offers, narrowed where the grant that opened it
    /// named something narrower. Held here rather than read from the parent at `join`, because
    /// what a child may reach is decided when it is admitted.
    offers: crate::process::Offers,
    manifest: Option<crate::manifest::Manifest>,
    /// The child, running. `None` before `start` and after `join` has taken the result.
    running: Option<tokio::task::JoinHandle<wasmtime::Result<crate::ProcessOutcome>>>,
    /// Set once it has run, so joining twice does not run it twice.
    done: bool,
}

/// **Dropping a child stops it.** Whatever ends the run that holds it -- `close`, its parent
/// returning, its parent trapping, the store being torn down -- the task goes with it, because
/// this is the one place every one of those paths passes through. Hanging the abort off the
/// `close` operation instead would leave a child running after the parent that is paying for it
/// has ended, in exactly the cases nobody writes a test for.
///
/// The task stops at its next await. What it has already spent stays spent, which is what
/// "ends wherever it had got to" means.
impl std::ops::Drop for Child {
    fn drop(&mut self) {
        if let Some(running) = &self.running {
            running.abort();
        }
    }
}

/// The model's refusal vocabulary, as the guest sees it.
///
/// Every arm comes from a `microbe-core` refusal rather than from a judgement made here, which
/// is what keeps a guest's view of why it was refused the same as the host's.
fn refusal_of(r: &microbe_core::token::Refusal) -> Refusal {
    use microbe_core::token::{Reason, Token};
    let what = match &r.reason {
        Reason::Capability(c) => c.clone(),
        Reason::Field(c, f) => format!("{c}.{f}"),
        Reason::Quantity(q) => q.clone(),
        Reason::Handle => "handle".to_string(),
        Reason::Undecomposed => String::new(),
    };
    match r.token {
        Token::Exhausted => Refusal::Exhausted(what),
        Token::PreconditionFailed => Refusal::PreconditionFailed(what),
        _ => Refusal::Denied(what),
    }
}

impl Ctx {
    /// Write a spawn into the audit, so delegation is traced like every other decision.
    ///
    /// **Spawn is the one capability decided while the run is going**, against a spore it names
    /// then rather than against something the launch wrote down -- so it has nothing to ask at
    /// `requests` time and was, for a while, the single entry in the registry that `--trace-caps`
    /// never mentioned. Section 8a's claim is that the host does the same things to every
    /// capability and has no way to say *except this one*, and an untraced spawn made that
    /// false: an operator reading a trace would see a run reach nothing and not learn it had
    /// brought another run into being.
    ///
    /// The subject is the spore's name, which is what the guest asked for and what an operator
    /// offered. Not its path: a trace says what was decided, in the words the decision was made
    /// in.
    fn note(&mut self, spore: &str, outcome: Result<(), Option<microbe_core::token::Reason>>) {
        let cap = Cap {
            name: crate::caps::SPAWN,
            demands: BTreeMap::new(),
            subject: Some(spore.to_string()),
        };
        let (verdict, reason) = match outcome {
            Ok(()) => (Verdict::Allow, None),
            Err(reason) => (Verdict::Deny, reason),
        };
        self.audit.record(cap, verdict, reason);
    }

    /// What this run may hand on, for one capability the parent named.
    ///
    /// **The parent's own restriction, never a wider one.** A parent granted two environment
    /// variables hands on those two or fewer, and cannot invent a third for its child: the child
    /// receives this run's restriction verbatim, and `admit` then checks the whole grant is no
    /// wider than this run's (the narrowing invariant), so a name this run does not hold is
    /// refused rather than quietly dropped.
    ///
    /// **A parent may also narrow within what it holds**, and does it in the spelling an
    /// operator uses: `CAP[=ARG]`, repeatable, read by the capability's own
    /// [`grant`](crate::Capability::grant) -- the single place in this host that knows how a
    /// restriction is written. A parent granted `/data` read-write hands on `fs=/data/in:ro`
    /// and the child holds that and nothing else. There is no second narrowing algebra and
    /// there is no second parser: the operator-to-root edge and the parent-to-child edge are
    /// the same edge, so a grant that is legal on the command line is legal here.
    ///
    /// A bare `CAP` means the whole of what this run holds of it, which is the common case.
    ///
    /// **What this never does is widen.** A narrowing the parent does not hold is stated
    /// faithfully and refused by `admit` against the narrowing invariant, naming the field --
    /// rather than quietly met with the parent's. Asking for what one does not hold is a
    /// refusal, not a silent trim (D18's spirit, one edge down).
    fn handed_on(
        &self,
        registry: &crate::capability::Registry,
        specs: &[String],
    ) -> Result<(microbe_core::grant::Grant, crate::process::Offers), Refusal> {
        let mine = self.policy().grant();

        // What the child is offered: its parent's offers, until a narrowing token replaces
        // them. A capability handed on bare reaches what its parent reached; one handed on with
        // an argument reaches what the argument names and nothing else, because the token that
        // narrows the grant is the token that names the thing.
        let mut offers = self.offers.clone();

        // Every token a spec gave for one capability reaches that capability at once, because a
        // restriction is one value however many times it was named -- the same rule `--grant
        // dir=a --grant dir=b` is read by.
        let mut asked: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for spec in specs {
            let (cap, token) = match spec.split_once('=') {
                Some((cap, token)) => (cap, Some(token.to_string())),
                None => (spec.as_str(), None),
            };
            asked.entry(cap).or_default().extend(token);
        }

        let mut out = microbe_core::grant::Grant::new();
        for (cap, tokens) in asked {
            if tokens.is_empty() {
                out = match mine.restriction(cap) {
                    Some(r) => out.with_cap(cap, r.clone()),
                    // Not held, or held bare. Either way this states the capability with no
                    // narrowing and lets `admit` answer -- a capability this run does not hold
                    // fails the narrowing invariant and comes back `denied`, naming it.
                    None => out.with_bare_cap(cap),
                };
                continue;
            }
            // A name this host does not broker is a name this run does not hold, which `admit`
            // already refuses. Nothing is decided here that it would not decide.
            let Some(c) = registry.get(cap) else {
                out = out.with_bare_cap(cap);
                continue;
            };
            let r = c.grant(&tokens).map_err(|e| Refusal::Failed(format!("{cap}: {e}")))?;
            // What the capability makes of its own tokens replaces what it was handed, so a
            // narrowed `fs` does not also carry the parent's mounts. Which key that is, this
            // does not know and does not need to.
            let mut narrowed = crate::process::Offers::default();
            c.offer(&tokens, &mut narrowed).map_err(|e| Refusal::Failed(format!("{cap}: {e}")))?;
            offers.absorb(narrowed);
            out = if r.is_empty() { out.with_bare_cap(cap) } else { out.with_cap(cap, r) };
        }
        Ok((out, offers))
    }
}

impl Ctx {
    /// Put a child on the runtime, running from now until it ends or is closed.
    ///
    /// Shared by `start` and the `join` that fuses it, because the two differ in when they are
    /// called and in nothing else. The request is built here rather than at `join` so that what
    /// a child may reach is fixed when it is started, which is where the arguments arrive.
    fn launch(
        &mut self,
        this: &wasmtime::component::Resource<Child>,
        arguments: Vec<String>,
    ) -> Result<(), Refusal> {
        let Some(runtime) = self.runtime.clone() else {
            return Err(Refusal::Failed("this flavour of run cannot spawn".into()));
        };
        let child = self.table.get_mut(this).map_err(|e| Refusal::Failed(e.to_string()))?;
        // **The host refuses a second `start` where the model permits one.** Section 7's `start`
        // guards on G10 and nothing else: a second one overwrites the arguments outstanding,
        // which a mock guest can answer and a real one cannot -- there is no restarting a guest
        // that is already executing. Refusing is the narrow reading, and a run gets `failed`
        // rather than a second copy of itself. The model is right and this is the bug report;
        // what would resolve it is a ruling on whether `start` on a working run is legal at all.
        if child.running.is_some() {
            return Err(Refusal::Failed("this child has already been started".into()));
        }
        let req = ProcessRequest {
            argv0: "microbe".into(),
            args: arguments.clone(),
            policy: child.policy.clone(),
            limits: child.limits.clone(),
            manifest: child.manifest.clone(),
            // A child is offered what its parent was offered, narrowed by the grant that opened
            // it, so a chain of spawns reaches no further than its root and no run can introduce
            // a spore the launch never passed in.
            offers: child.offers.clone(),
            stdout: Stdout::Capture,
            stderr: Stdout::Capture,
            ..Default::default()
        };
        let (image, tree) = (child.image.clone(), child.tree.clone());
        // No lock is held across this. The child's own meter movements reach back into the
        // shared configuration as it runs, which is the whole point of the tree being shared --
        // and is what makes two children running at once draw on one pool rather than two.
        child.running =
            Some(tokio::spawn(async move { runtime.run_in_tree(&image, req, tree).await }));
        Ok(())
    }
}

impl HostChild for Ctx {
    /// **`start`**: hand a live child arguments, set it running, and return at once.
    ///
    /// **Returning is not deferring.** The child is on the runtime from here, so a parent that
    /// starts two children and joins them afterwards has two guests running at once, and a
    /// parent that starts one and never joins it has still run it. What `join` then does is
    /// wait and take the result.
    async fn start(
        &mut self,
        this: wasmtime::component::Resource<Child>,
        arguments: Vec<String>,
    ) -> Result<(), Refusal> {
        let handle = self.table.get(&this).map_err(|e| Refusal::Failed(e.to_string()))?.tree.run();
        // G10 lives here: a handle naming a run this one did not spawn is `denied`, which the
        // model answers and this does not second-guess.
        self.limiter.tree().start_child(handle, arguments.clone()).map_err(|r| refusal_of(&r))?;
        self.launch(&this, arguments)
    }

    /// **`join`**: wait for a started child and take its result.
    ///
    /// Joining one that was never started starts it with no arguments, which is the one-shot
    /// form fused (D7) rather than a fifth operation.
    async fn join(
        &mut self,
        this: wasmtime::component::Resource<Child>,
    ) -> Result<Completion, Refusal> {
        let child = self.table.get_mut(&this).map_err(|e| Refusal::Failed(e.to_string()))?;
        if child.done {
            return Err(Refusal::Failed("this child has already been joined".into()));
        }
        child.done = true;
        let (tree, started) = (child.tree.clone(), child.running.is_some());
        let spore = child.spore.clone();
        let handle = tree.run();

        if !started {
            // The fused one-shot, in D30's order: `start` then `join`, because the synchronous
            // form is those two and not a fifth operation. G10 refuses a handle naming a run
            // this one did not spawn here, before anything is launched.
            self.limiter.tree().start_child(handle, Vec::new()).map_err(|r| refusal_of(&r))?;
            self.launch(&this, Vec::new())?;
        }

        // The model's half, on its own terms, before anything is waited on.
        self.limiter.tree().join_child(handle).map_err(|r| refusal_of(&r))?;

        let running = self
            .table
            .get_mut(&this)
            .map_err(|e| Refusal::Failed(e.to_string()))?
            .running
            .take()
            .expect("a child is running by here, started above or before");

        let out = running
            .await
            .map_err(|e| Refusal::Failed(format!("the child did not finish: {e}")))?
            // **It never ran.** A launch refused because what was handed over does not satisfy
            // the spore's own declaration is the arguments being wrong on their own terms, not a
            // run that did not finish -- and `failed` says the implementation cannot decompose
            // why, when here it can and the parent could act on it.
            .map_err(|e| Refusal::PreconditionFailed(format!("{e:#}")))?;

        // **What the child decided comes back with what it produced.** The audit of a delegating
        // run is the audit of its subtree, or it describes the one run in the tree that did the
        // least. A child of a child arrives already naming its own spore, so the chain composes.
        self.audit.absorb(&spore, out.audit);

        Ok(Completion {
            status: match out.exit {
                crate::Exit::Ok => 0,
                _ => 1,
            },
            stdout: out.stdout,
        })
    }

    /// **`close`**: dropping the handle ends the child wherever it had got to, and everything
    /// below it with it. Its slot in `live-runs` comes back; what it spent does not.
    async fn drop(&mut self, this: wasmtime::component::Resource<Child>) -> wasmtime::Result<()> {
        let child = self.table.delete(this)?;
        // Taking it out of the table drops it, and dropping it stops it -- see `impl Drop`.
        // A refusal here would be G10 on a handle this run did not spawn, which the table makes
        // impossible: the resource was in this run's own table.
        let _ = self.limiter.tree().close_child(child.tree.run());
        Ok(())
    }
}

impl Host for Ctx {
    /// **`open`**: admit a child of this run.
    ///
    /// Everything that is charged is charged here -- `runs-spawned` spent, `live-runs` held, the
    /// child's own ceilings reserved out of this run's balances -- so a parent out of any of
    /// them is refused before a child exists rather than part-way into one.
    async fn open(
        &mut self,
        spore: String,
        grant: Vec<String>,
    ) -> Result<wasmtime::component::Resource<Child>, Refusal> {
        // Asked for up front, and not only because the grant is read through its registry: a
        // flavour with no runtime can never run a child, so admitting one here would charge for
        // a run that `join` is going to refuse.
        let Some(runtime) = self.runtime.clone() else {
            self.note(&spore, Err(None));
            return Err(Refusal::Failed("this flavour of run cannot spawn".into()));
        };
        let offered = self.offers.get(crate::caps::SPORES).cloned().unwrap_or_default();
        let Some(offer) = offered.iter().find(|o| o.name == spore) else {
            self.note(&spore, Err(None));
            return Err(Refusal::UnknownSpore(spore));
        };
        let (image, manifest) = (offer.image.clone(), offer.manifest.clone());

        // What the child holds: what each spec asks for, defaulting to this run's own
        // restriction, which `admit` then checks is no wider than this run's whole grant.
        let (requested, offers) = match self.handed_on(runtime.registry(), &grant) {
            Ok(both) => both,
            Err(e) => {
                self.note(&spore, Err(None));
                return Err(e);
            }
        };
        let policy = crate::policy::Policy::from_grant(requested.clone());

        // **A child states no bound of its own, which is D8's normal case**, and it is what
        // makes a subtree share one pool rather than each run getting a fresh allowance. With no
        // bound stated no meter is opened for the child, so its applicable meter for memory is
        // the nearest ancestor that has one -- its parent's. Every byte it grows comes out of
        // the balance its parent is drawing on, and two children share what one run was given.
        //
        // Reserving the parent's own bound instead would be wrong twice: it is refused the
        // moment the parent has used any of it, and were it to succeed it would hand a subtree
        // twice the allowance of the run that asked for it.
        let limits = self.limiter.limits().clone();
        // The child's own declaration, held to exactly as a root run's is: a capability it marks
        // required and this parent did not hand on refuses the spawn here.
        let spore_decl =
            crate::tree::declaration(&image.digest_hex(), &requested, manifest.as_ref());

        let opened = self.limiter.tree().open_child(&spore, &spore_decl, &requested);
        self.note(&spore, opened.as_ref().map(|_| ()).map_err(|r| Some(r.reason.clone())));
        let child_tree = opened.map_err(|r| refusal_of(&r))?;

        let child = Child {
            tree: child_tree,
            spore: spore.clone(),
            image,
            policy,
            limits,
            offers,
            // The offer's own, so the child is held to its own declaration in both halves.
            // This was `None` while the binding sat two statements above being used for
            // `tree::declaration` alone -- so a child's capability `requires` was checked and
            // the env half of its manifest was not, `declared::environment` taking the branch
            // where the launch *is* the declaration. Measured: a child read a name its image
            // never declared, and a child's `required` name that nobody supplied ran anyway.
            manifest,
            running: None,
            done: false,
        };
        self.table.push(child).map_err(|e| Refusal::Failed(e.to_string()))
    }
}

/// Names the store state the generated code reaches `spawn` through.
pub struct Spawn;

impl wasmtime::component::HasData for Spawn {
    type Data<'a> = &'a mut Ctx;
}

pub(crate) fn add_to_linker(linker: &mut wasmtime::component::Linker<Ctx>) -> wasmtime::Result<()> {
    self::microbe::abi::spawn::add_to_linker::<Ctx, Spawn>(linker, |ctx| ctx)
}
