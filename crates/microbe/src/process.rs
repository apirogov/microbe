//! The process flavor: run a microbe the way a shell runs a program.
//!
//! The guest is a `wasi:cli/command` component. It sees standard streams, arguments and an
//! environment, and it ends with an exit status -- so a microbe drops into a pipeline like any
//! other tool. What it does *not* see is anything the policy did not grant: streams are wired
//! only if stdio is granted, and the environment contains exactly the granted names.
//!
//! Every way a run can end is a distinct [`Exit`] rather than an opaque error string, because
//! "the guest failed" and "we stopped the guest" are different facts to the caller.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use wasmtime::Result;
use wasmtime::Store;
use wasmtime::component::Linker;
use wasmtime::error::Context as _;
use wasmtime::error::bail;
use wasmtime_wasi::p2::bindings::CommandPre;
use wasmtime_wasi::p2::pipe::MemoryInputPipe;
use wasmtime_wasi::{FsPerms, I32Exit, WasiCtx};

use crate::ctx::Ctx;
use crate::engine::Runtime;
use crate::image::Image;
use crate::limits::{Limits, RunLimiter};
use crate::pipe::CappedPipe;
use crate::policy::{AuditEntry, Mode, Policy};

/// Where the guest's input comes from.
#[derive(Debug, Clone, Default)]
pub enum Stdin {
    /// Immediate end of file. The default: input is a grant like everything else.
    #[default]
    Empty,
    Bytes(Vec<u8>),
    /// The host's own stdin.
    Inherit,
    /// The live read end of a pipe from another run. Unlike the others this holds no bytes and
    /// cannot be read twice: it is a conduit, and whoever takes it has it.
    Pipe(crate::live::LiveIn),
}

/// Where one of the guest's output streams goes.
#[derive(Debug, Clone, Default)]
pub enum Stdout {
    /// Accepted and dropped.
    Discard,
    /// Captured in memory, up to [`Limits::output`].
    #[default]
    Capture,
    /// The host's own stream.
    Inherit,
    /// The live write end of a pipe to another run, with nothing buffered on the way.
    Pipe(crate::live::LiveOut),
}

/// One directory offered to a run: where it is on the host, what the guest calls it, and what the
/// run would do in it.
///
/// The guest path is separate so that a host layout never reaches the guest: a microbe granted
/// `/home/me/project` can see it as `/work` and learn nothing about where it really is.
#[derive(Debug, Clone)]
pub struct Mount {
    pub host_path: PathBuf,
    pub guest_path: String,
    pub mode: Mode,
}

/// Hand over the files a policy permits, each in a directory made to hold it alone.
///
/// A **hardlink**, so the guest reads the same bytes rather than a snapshot that could already be
/// stale. Not a symlink: a link out of a preopened directory is refused by the sandbox, which
/// `tests/containment.rs` proves, so a symlink here would make the file unreachable. Where a
/// hardlink cannot be made -- the file is on another filesystem from the temporary directory --
/// a copy stands in, and the caller is told, because a copy is a snapshot and that is a different
/// promise.
///
/// **Only a cross-device link falls back to a copy, and two files may not share a guest path.**
/// Both halves of that are load-bearing and neither used to be: the fallback fired on *any* link
/// failure, and two offers with the same guest basename land on one path, so the second link
/// failed with `AlreadyExists` and the copy then truncated a path that was a hardlink of the
/// *first* granted file. A capability documented read-only wrote to the host, at wire time,
/// before the guest existed -- and repeating one `--file` truncated it to nothing, source and
/// destination being one inode.
///
/// The returned directories must outlive the run.
pub(crate) fn synthesise(
    files: &[FileMount],
    builder: &mut wasmtime_wasi::WasiCtxBuilder,
) -> Result<Vec<tempfile::TempDir>> {
    use std::collections::BTreeMap;

    // Grouped by the directory the guest will see them in, so two files given the same parent
    // arrive in one preopen instead of two that collide.
    let mut groups: BTreeMap<String, Vec<(&FileMount, String)>> = BTreeMap::new();
    for f in files {
        let guest = Path::new(&f.guest_path);
        let name = guest
            .file_name()
            .ok_or_else(|| wasmtime::Error::msg(format!("{} names no file", f.guest_path)))?
            .to_string_lossy()
            .into_owned();
        let parent = guest.parent().map(|p| p.to_string_lossy().into_owned());
        groups.entry(parent.unwrap_or_else(|| "/".into())).or_default().push((f, name));
    }

    let mut dirs = Vec::new();
    for (guest_dir, members) in groups {
        let dir = tempfile::TempDir::new().context("making a directory to hold a granted file")?;
        let mut taken: BTreeMap<&str, &FileMount> = BTreeMap::new();
        for (f, name) in &members {
            if let Some(first) = taken.insert(name, f) {
                bail!(
                    "two files are offered at {}: {} and {}. A guest path names one file, and \
                     handing over both would put one of them where the other is",
                    f.guest_path,
                    first.host_path.display(),
                    f.host_path.display()
                );
            }
        }
        for (f, name) in members {
            let at = dir.path().join(&name);
            if let Err(e) = std::fs::hard_link(&f.host_path, &at) {
                // Only this one. Every other failure is the host being unable to hand the file
                // over, and a copy is not the answer to it.
                if e.kind() != std::io::ErrorKind::CrossesDevices {
                    return Err(wasmtime::Error::from(e))
                        .with_context(|| format!("handing over {}", f.host_path.display()));
                }
                std::fs::copy(&f.host_path, &at)
                    .with_context(|| format!("handing over {}", f.host_path.display()))?;
                eprintln!(
                    "microbe: {} is on another filesystem, so the run sees a copy taken now \
                     rather than the file itself",
                    f.host_path.display()
                );
            }
        }
        builder
            .preopened_dir(dir.path(), &guest_dir, FsPerms::ReadOnly)
            .with_context(|| format!("preopening {guest_dir}"))?;
        dirs.push(dir);
    }
    Ok(dirs)
}

/// One file handed to a run, with no directory to resolve a path in.
///
/// **WASI has no pre-opened file**: `wasi:filesystem/preopens` offers directories and nothing
/// else, so the host makes a directory holding exactly this file and preopens that. The guest
/// gets `guest_path` and sees nothing beside it -- not the file's real neighbours, not its real
/// name, not where on the host it lives.
#[derive(Debug, Clone)]
pub struct FileMount {
    pub host_path: PathBuf,
    /// Where the guest finds it, e.g. `/config.toml`. Files sharing a parent share one
    /// synthesised directory, so two of them do not collide at the same preopen.
    pub guest_path: String,
}

/// What a run was offered, which its children inherit whole.
///
/// **A child narrows within its parent's offer and can never reach past it.** Authority and
/// offer are two separate halves and a child needs both: handing on `env` narrowed to one name
/// wires nothing if the child was offered no variables, and offering a variable a child's grant
/// does not name hands over nothing. Inheriting the offer makes the grant the only thing that
/// decides, which is the arrangement everywhere else in the host.
///
/// It is the parent's offer and not the parent's *resolved* environment, because a child reads
/// its own manifest: a default the parent's image declared is the parent's, and a child with a
/// manifest of its own resolves against that one.
#[derive(Debug, Clone, Default)]
pub struct Offers {
    /// What each capability was handed, keyed by its own name and read back through its own
    /// [`Key`](crate::capability::Key) -- so the host carries it without knowing what it is.
    ///
    /// **There is no field here named after a capability.** There were four, and a capability
    /// outside those four could be handed nothing at launch, which made every plugin that needs
    /// an input impossible. `Arc` because a child inherits its parent's offers and an offer does
    /// not change after the launch that made it.
    pub(crate) kept: BTreeMap<&'static str, Arc<dyn std::any::Any + Send + Sync>>,
}

impl Offers {
    /// The same, as one expression: `Offers::default().with(FS, mounts)`.
    #[must_use]
    pub fn with<T: std::any::Any + Send + Sync>(
        mut self,
        key: crate::capability::Key<T>,
        v: T,
    ) -> Self {
        self.put(key, v);
        self
    }

    /// Hand this capability's own data over, under its own key.
    ///
    /// Panics if the key names a different capability, which is a mistake in the capability
    /// rather than bad input -- the same reading `Policy::granting_with` takes.
    pub fn put<T: std::any::Any + Send + Sync>(&mut self, key: crate::capability::Key<T>, v: T) {
        self.kept.insert(key.cap, Arc::new(v));
    }

    /// Take in whatever another set of offers holds, replacing any capability's entry rather
    /// than adding to it.
    ///
    /// **Replacing is the point.** A narrowed `fs` that also carried its parent's mounts would
    /// hand on everything the narrowing was written to withhold. Which key that is, this does
    /// not know -- it replaces whatever the capability wrote and nothing else.
    pub fn absorb(&mut self, other: Offers) {
        self.kept.extend(other.kept);
    }

    /// Read it back, at the type the key names.
    ///
    /// `None` means nothing was offered, which is the ordinary case (D8's shape: an omitted
    /// offer is the normal one). A value of the wrong type is **not** an absence and does not
    /// come back as one -- it panics, because the only code that could have put it there is the
    /// same code reading it.
    pub fn get<T: std::any::Any + Send + Sync>(
        &self,
        key: crate::capability::Key<T>,
    ) -> Option<&T> {
        let held = self.kept.get(key.cap)?;
        Some(held.downcast_ref::<T>().unwrap_or_else(|| {
            panic!(
                "capability {:?} offered something of a different type than its own key names",
                key.cap
            )
        }))
    }
}

/// One spore a run may spawn: what to run, and what it says about itself.
///
/// The manifest travels with the image because a child is held to its declaration exactly as a
/// root run is -- a capability it marked required and the parent did not hand on refuses the
/// spawn, and one handed on that it never asks for is refused too. A spawn that skipped the
/// check would make delegation the one way into the sandbox that reads nobody's declaration.
#[derive(Debug, Clone)]
pub struct SporeOffer {
    /// What the parent names it. **A guest never learns where the image lives**: it names this
    /// and nothing else, so a spore's location is not something a run can come to depend on.
    pub name: String,
    pub image: Image,
    pub manifest: Option<crate::manifest::Manifest>,
    /// Where the image was read from, for the run record: an audit of a run that delegated
    /// wants to know which image it brought into being, and a name alone does not say. An offer
    /// built from bytes rather than a file leaves it empty.
    pub path: String,
}

/// One process-flavor run.
#[derive(Debug, Clone)]
pub struct ProcessRequest {
    /// argv[0] as the guest sees it.
    pub argv0: String,
    /// Arguments after argv[0].
    pub args: Vec<String>,
    /// What the image declares, where it carries a manifest. Enforced here rather than by a
    /// caller, so an embedding program gets the declaration held to as the command does -- and
    /// so the declared names, not the launch's, are the universe a grant narrows within.
    pub manifest: Option<crate::manifest::Manifest>,
    pub stdin: Stdin,
    pub stdout: Stdout,
    pub stderr: Stdout,
    /// What each capability was handed, under its own key: the values behind `env`'s names, the
    /// directories behind `fs`'s paths, the images behind `spawn`'s spore names. Not authority
    /// -- the grant says which of this may be used, and a capability reads only its own key.
    pub offers: Offers,
    /// Which of the instance's own streams the entry's signature has taken over, so the guest
    /// cannot reach the same bytes by two routes. Set from [`crate::shape::Projection::taken`];
    /// the default takes nothing, which is what an entry that does its own I/O wants.
    pub taken: crate::shape::Taken,
    pub limits: Limits,
    pub policy: Policy,
}

impl Default for ProcessRequest {
    fn default() -> Self {
        Self {
            argv0: "microbe".into(),
            args: Vec::new(),
            manifest: None,
            stdin: Stdin::default(),
            stdout: Stdout::default(),
            stderr: Stdout::default(),
            offers: Offers::default(),
            taken: crate::shape::Taken::default(),
            limits: Limits::default(),
            policy: Policy::tool(),
        }
    }
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exit {
    /// The guest returned success.
    Ok,
    /// The guest returned failure through `wasi:cli/run`, which carries no code.
    Failed,
    /// The guest called `wasi:cli/exit` with this code.
    Code(i32),
    /// We stopped it: the wall-clock budget ran out.
    Timeout,
    /// We stopped it: the instruction budget ran out.
    OutOfFuel,
    /// We stopped it: it asked for more memory than its ceiling.
    MemoryLimit,
    /// We stopped it: it asked to grow a table past its ceiling.
    TableLimit,
    /// We refused it: the image does not fit the ceilings this run was given, so it never
    /// started. Carries wasmtime's explanation, because the quantity that did not fit is in it
    /// and a caller that wants to raise the right ceiling needs to read which.
    ///
    /// Separate from [`Exit::Trap`] because it is the host's refusal and not the guest's fault:
    /// a trap is a run that went wrong, and this is a run that never began.
    Uninstantiable(String),
    /// It stopped itself: a trap, with wasmtime's explanation.
    Trap(String),
}

impl Exit {
    /// The exit code a shell should see. Distinct codes for host-imposed stops, so a caller can
    /// tell a guest's own failure from a sandbox intervention without parsing anything.
    pub fn code(&self) -> i32 {
        match self {
            Exit::Ok => 0,
            Exit::Failed => 1,
            Exit::Code(c) => *c,
            Exit::Trap(_) => 70,
            Exit::Timeout => 71,
            Exit::OutOfFuel => 72,
            Exit::MemoryLimit => 73,
            Exit::TableLimit => 74,
            Exit::Uninstantiable(_) => 75,
        }
    }
}

/// The result of a process-flavor run.
#[derive(Debug, Clone)]
pub struct ProcessOutcome {
    pub exit: Exit,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub stdout_truncated: bool,
    pub stderr_truncated: bool,
    /// Instructions consumed, if the engine meters fuel.
    pub fuel_used: Option<u64>,
    pub audit: Vec<AuditEntry>,
}

impl ProcessOutcome {
    pub fn stdout_utf8(&self) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(&self.stdout)
    }

    pub fn stderr_utf8(&self) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(&self.stderr)
    }
}

/// The authority half of a run, done before any export is reached.
///
/// Both rungs share it, and must: the grants, the audit, the environment, the mounts and the
/// substitutes are what a microbe *is*, and the export the host then calls is a detail of how it
/// is driven. A second copy of this would be a second place authority could be decided.
///
/// Standard streams are deliberately *not* wired here, because that is the one thing the two
/// rungs genuinely disagree about: a program looks its streams up on an instance, a filter is
/// handed them per call.
pub(crate) struct Prepared {
    pub(crate) builder: wasmtime_wasi::WasiCtxBuilder,
    pub(crate) audit: crate::policy::Audit,
    /// Where this run's streams lead, filled by whichever capability owns them. `None` is a
    /// run that was not granted any.
    pub(crate) streams: Option<crate::capability::Ends>,
    /// Whatever a capability made that must outlive the run -- a synthesised directory, say.
    /// Dropping it pulls the ground out from under a running guest, so the caller holds it
    /// until the run ends and never looks inside.
    pub(crate) keep: Vec<Box<dyn std::any::Any + Send + Sync>>,
    /// What this host declares, which is what the grant was checked against. Carried out rather
    /// than used here so the run tree is built from these same declarations and the two cannot
    /// come from different registries -- the tree also needs the image digest, which this
    /// function has no business knowing.
    pub(crate) decls: microbe_core::grant::Decls,
}

pub(crate) fn prepare(rt: &Runtime, req: &ProcessRequest) -> Result<Prepared> {
    prepare_with(req, rt.registry())
}

/// The authority half of a run, decided against one registry of capabilities.
///
/// **One loop, and no capability named in it.** Every capability is asked the same four
/// questions -- what do you declare, what does this run ask of you, what did the policy say,
/// and what do you wire -- so there is no place for a capability to be grantable but unchecked,
/// or checked but unwired. Adding one is adding an entry to the registry.
pub(crate) fn prepare_with(
    req: &ProcessRequest,
    registry: &crate::capability::Registry,
) -> Result<Prepared> {
    use crate::capability::{Decided, Declared, Wiring};

    let mut audit = crate::policy::Audit::default();
    let policy = req.policy.clone();

    // What exists for this run to narrow, asked of each capability. One may refuse the launch
    // here -- `env` does, where a name is not the image's to supply -- and a refusal lands
    // before anything is wired, so nothing has run.
    let declared = Declared { run: req };
    let decls = crate::policy::decls_from(registry, &declared)?;

    let mut builder = WasiCtx::builder();
    let mut keep: Vec<Box<dyn std::any::Any + Send + Sync>> = Vec::new();
    let mut streams = None;

    for cap in registry.iter() {
        let decided: Vec<Decided> = cap
            .requests(&declared)
            .into_iter()
            .map(|c| {
                let (verdict, why) = policy.check(&decls, &c);
                audit.record(c.clone(), verdict, why);
                Decided { cap: c, verdict }
            })
            .collect();
        let mut wiring =
            Wiring { builder: &mut builder, run: req, keep: &mut keep, streams: &mut streams };
        cap.wire(&decided, &mut wiring)?;
    }

    Ok(Prepared { builder, audit, streams, keep, decls })
}

/// Wires the linker every run shares: standard WASI, plus `introspect`.
///
/// Always `introspect`, and not by a grant: it tells a run what it holds and confers nothing, so
/// withholding it would only force the guessing it exists to replace.
///
/// Deliberately no blanket `define_unknown_imports_as_traps`. It matches import names exactly,
/// so it would stub `wasi:cli/stdin@0.2.6` -- the version Rust's std emits -- before wasmtime's
/// semver fallback could resolve it against the `@0.2.12` this host provides, and every WASI
/// call would trap. Unwired imports instead fail instantiation, which is the safer default
/// anyway: an image that reaches for something this host does not know about is refused before
/// it runs, not while it runs. Denial of a *known* capability is a per-interface stub, added
/// with the brokers.
pub(crate) fn linker(rt: &Runtime) -> Result<Linker<Ctx>> {
    let mut linker: Linker<Ctx> = Linker::new(rt.engine());
    wasmtime_wasi::p2::add_to_linker_async(&mut linker).context("linking WASI")?;
    crate::introspect::add_to_linker(&mut linker).context("linking microbe:abi/introspect")?;
    crate::spawn::add_to_linker(&mut linker).context("linking microbe:abi/spawn")?;
    // And everything this host brokers, asked rather than listed -- a capability that answers
    // calls of its own is linked here whether this crate shipped it or an embedder added it.
    for cap in rt.registry().iter() {
        cap.link(&mut linker).with_context(|| format!("linking {}", cap.name()))?;
    }
    Ok(linker)
}

/// A store holding one run's context, with its epoch deadline and fuel already set.
pub(crate) fn store(rt: &Runtime, ctx: Ctx, limits: &Limits) -> Result<Store<Ctx>> {
    let mut store = Store::new(rt.engine(), ctx);
    store.limiter(|ctx| &mut ctx.limiter);
    store.set_epoch_deadline(rt.deadline_ticks(limits.wall));
    if rt.fuel_metering() {
        store.set_fuel(limits.fuel.unwrap_or(u64::MAX)).context("setting fuel")?;
    }
    Ok(store)
}

/// Instructions consumed, where the engine meters fuel at all.
pub(crate) fn fuel_used(rt: &Runtime, store: &mut Store<Ctx>, limits: &Limits) -> Option<u64> {
    rt.fuel_metering().then(|| {
        let remaining = store.get_fuel().unwrap_or(0);
        limits.fuel.unwrap_or(u64::MAX).saturating_sub(remaining)
    })
}

impl Runtime {
    /// Runs an image in the process flavor: rung 1, a `wasi:cli/command` component driven the
    /// way a shell drives a program.
    pub async fn run_process(&self, image: &Image, req: ProcessRequest) -> Result<ProcessOutcome> {
        let prepared = prepare(self, &req)?;
        let tree = crate::tree::Tree::rooted(
            prepared.decls.clone(),
            req.policy.grant(),
            &req.limits,
            &image.digest_hex(),
            req.manifest.as_ref(),
        )?;
        self.run_in_tree_prepared(image, req, prepared, tree, true).await
    }

    /// Run a guest that something has **already admitted**, in the tree it was admitted into.
    ///
    /// This is how a spawned child runs: its meters were opened out of its parent's balances at
    /// `open`, so it must not be admitted a second time under an operator that knows nothing
    /// about them. A root run and a child differ in who admitted them and in nothing else.
    pub(crate) async fn run_in_tree(
        &self,
        image: &Image,
        req: ProcessRequest,
        tree: crate::tree::Tree,
    ) -> Result<ProcessOutcome> {
        let prepared = prepare(self, &req)?;
        // A child is not ended by its last instruction: its parent closes it.
        self.run_in_tree_prepared(image, req, prepared, tree, false).await
    }

    async fn run_in_tree_prepared(
        &self,
        image: &Image,
        req: ProcessRequest,
        prepared: Prepared,
        tree: crate::tree::Tree,
        terminating: bool,
    ) -> Result<ProcessOutcome> {
        let Prepared { mut builder, audit, streams, keep: _keep, decls: _decls } = prepared;

        // Instance-scoped streams, wired by the `stdio` capability and read back here. Rung 2's
        // handles are opened onto these same ends -- see `filter`.
        let (out_pipe, err_pipe) = match &streams {
            Some(ends) => (ends.out_pipe().cloned(), ends.err_pipe().cloned()),
            None => (None, None),
        };

        let policy = req.policy.clone();
        let limiter = RunLimiter::new(req.limits.clone(), tree);
        let mut ctx = Ctx::new(builder.build(), policy, limiter, image.digest_hex());
        ctx.audit = audit;
        ctx.offering(self, &req);

        let linker = linker(self)?;
        let mut store = store(self, ctx, &req.limits)?;

        let pre = CommandPre::new(linker.instantiate_pre(image.component())?)
            .context("this image is not a wasi:cli/command component")?;

        // The epoch bounds a spinning guest; the outer timeout bounds one blocked in a host call,
        // where the epoch never gets a chance to fire. Both are needed.
        let grace = req.limits.wall + std::time::Duration::from_secs(1);
        // Instantiation is its own step, because a failure there is the host refusing the image
        // -- it needed more of something than this run was given -- and not the guest going
        // wrong. Folded into the call, the two arrive as one error and only a trap message
        // tells them apart.
        let call = async {
            let command = pre.instantiate_async(&mut store).await.map_err(Started::No)?;
            command.wasi_cli_run().call_run(&mut store).await.map_err(Started::Yes)
        };
        let result = tokio::time::timeout(grace, call).await;

        let fuel_used = fuel_used(self, &mut store, &req.limits);
        let mut ctx = store.into_data();
        ctx.settle(fuel_used, terminating);
        let ctx = ctx;
        let exit = match result {
            Err(_elapsed) => Exit::Timeout,
            Ok(Ok(Ok(()))) => Exit::Ok,
            Ok(Ok(Err(()))) => Exit::Failed,
            Ok(Err(started)) => classify(started, &ctx),
        };

        Ok(ProcessOutcome {
            exit,
            stdout: out_pipe.as_ref().map(CappedPipe::contents).unwrap_or_default(),
            stderr: err_pipe.as_ref().map(CappedPipe::contents).unwrap_or_default(),
            stdout_truncated: out_pipe.as_ref().is_some_and(CappedPipe::truncated),
            stderr_truncated: err_pipe.as_ref().is_some_and(CappedPipe::truncated),
            fuel_used,
            audit: ctx.audit().entries().to_vec(),
        })
    }
}

/// Which of the host's own streams an inherited output end should reach.
#[derive(Clone, Copy)]
pub enum Stream {
    Out,
    Err,
}

/// Where a run's input comes from.
///
/// A source, not a stream, for the same reason [`Destination`] is not one: a run can reach it by
/// more than one route -- the instance's `wasi:cli/stdin`, which is what `std::io::stdin()` uses,
/// and a handle passed to a filter's `run`. Every route is opened onto this one source, and WASI
/// defines what that means: views of one `StdinStream` share their state, so bytes taken by one
/// are gone from all of them. That is `dup(2)`, and it is why opening a second route cannot
/// hand the guest its input twice.
pub enum Source {
    /// Immediate end of input.
    Empty,
    /// Bytes held in memory. Every view of them shares one cursor.
    Memory(MemoryInputPipe),
    /// The host's own stdin, whose readers share it at the descriptor.
    Host,
    /// The live read end of a pipe. **Takeable once**: there is one reader, and a second view
    /// would mean two consumers splitting one stream between them.
    Live(crate::live::LiveIn),
}

impl Source {
    /// A fresh view of this source, for a rung that passes streams as parameters.
    pub fn p2_stream(&self) -> wasmtime_wasi::p2::DynInputStream {
        use wasmtime_wasi::cli::StdinStream as _;
        match self {
            Self::Empty => Box::new(wasmtime_wasi::p2::pipe::ClosedInputStream),
            Self::Memory(pipe) => pipe.p2_stream(),
            // `p2_stream` rather than a pipe of our own: the host's stdin needs the worker
            // thread wasmtime-wasi runs it on, since reading it would otherwise block the whole
            // reactor.
            Self::Host => wasmtime_wasi::cli::stdin().p2_stream(),
            Self::Live(end) => {
                use wasmtime_wasi::cli::StdinStream as _;
                end.p2_stream()
            }
        }
    }
}

/// Decides the three ends a run has, and binds the instance's own streams onto them.
///
/// **Two jobs, and they used to be one.** Deciding where input comes from and binding
/// `wasi:cli/stdin` to it were a single step, which is why a guest could reach the same bytes by
/// two routes and the two had to be reasoned about as `dup(2)` views of one cursor. They are
/// separate now because the entry's signature decides the second: where a parameter is fed from
/// stdin, the instance must not see it as well. See [`crate::shape::Taken`].
///
/// Withheld, the ends are the builder's own defaults: end of input, and output accepted and
/// dropped.
pub(crate) fn wire_streams(
    builder: &mut wasmtime_wasi::WasiCtxBuilder,
    req: &ProcessRequest,
) -> crate::capability::Ends {
    let ends = crate::capability::Ends {
        input: source_of(&req.stdin),
        out: destination_of(&req.stdout, req.limits.output, Stream::Out),
        err: destination_of(&req.stderr, req.limits.output, Stream::Err),
    };
    bind_instance(builder, &ends, req.taken);
    ends
}

/// Binds `wasi:cli`'s three streams -- what `std::io`, `println!` and the panic message use --
/// onto the ends this run has, less whatever the signature took over.
///
/// A taken stdout is bound to the *error* destination rather than left unbound: a `println!`
/// that vanished would make a guest look silent, and one that reached stdout would interleave
/// with the result and corrupt it. stderr is never taken, so a panic always lands.
fn bind_instance(
    builder: &mut wasmtime_wasi::WasiCtxBuilder,
    ends: &crate::capability::Ends,
    taken: crate::shape::Taken,
) {
    if !taken.stdin {
        match &ends.input {
            // The builder's own default is already end-of-input, so there is nothing to bind.
            Source::Empty => {}
            Source::Memory(pipe) => {
                builder.stdin(pipe.clone());
            }
            Source::Host => {
                builder.inherit_stdin();
            }
            Source::Live(end) => {
                builder.stdin(end.clone());
            }
        };
    }
    let out = if taken.stdout { &ends.err } else { &ends.out };
    bind_output(builder, out, Stream::Out);
    bind_output(builder, &ends.err, Stream::Err);
}

/// Binds one of the instance's output slots to a destination.
///
/// The slot and the destination are named separately because they can differ: a taken stdout
/// routes the instance's `stdout` slot to the destination `stderr` leads to.
fn bind_output(builder: &mut wasmtime_wasi::WasiCtxBuilder, dest: &Destination, slot: Stream) {
    use wasmtime_wasi::cli;
    match (slot, dest) {
        // Accept-and-drop is the builder's own default.
        (_, Destination::Sink) => {}
        (Stream::Out, Destination::Host(Stream::Out)) => {
            builder.inherit_stdout();
        }
        (Stream::Out, Destination::Host(Stream::Err)) => {
            builder.stdout(cli::stderr());
        }
        (Stream::Err, Destination::Host(Stream::Out)) => {
            builder.stderr(cli::stdout());
        }
        (Stream::Err, Destination::Host(Stream::Err)) => {
            builder.inherit_stderr();
        }
        (Stream::Out, Destination::Pipe(pipe)) => {
            builder.stdout(pipe.clone());
        }
        (Stream::Err, Destination::Pipe(pipe)) => {
            builder.stderr(pipe.clone());
        }
        (Stream::Out, Destination::Live(end)) => {
            builder.stdout(end.clone());
        }
        (Stream::Err, Destination::Live(end)) => {
            builder.stderr(end.clone());
        }
    };
}

/// Where a run's input comes from. Decides nothing about who may read it.
pub(crate) fn source_of(mode: &Stdin) -> Source {
    match mode {
        Stdin::Empty => Source::Empty,
        Stdin::Bytes(bytes) => Source::Memory(MemoryInputPipe::new(bytes.clone())),
        Stdin::Inherit => Source::Host,
        Stdin::Pipe(end) => Source::Live(end.clone()),
    }
}

/// Where one of a run's output streams ends up.
///
/// A destination, not a stream: a run can reach the same place by more than one route -- the
/// instance's `wasi:cli/stdout`, which is what `println!` and a panic message use, and a handle
/// passed to a filter's `run`. Those must land together or output goes missing depending on
/// which route the guest took, so the mode is turned into a destination exactly once, here, and
/// every route is opened onto that one destination.
pub enum Destination {
    /// Accepted and dropped.
    Sink,
    /// One of the host's own streams.
    Host(Stream),
    /// Captured in memory, up to the run's output ceiling.
    Pipe(CappedPipe),
    /// The live write end of a pipe to another run. **Takeable once**, for the same reason a
    /// live source is.
    Live(crate::live::LiveOut),
}

impl Destination {
    /// A fresh handle onto this destination, for a rung that passes streams as parameters.
    pub fn p2_stream(&self) -> wasmtime_wasi::p2::DynOutputStream {
        use wasmtime_wasi::cli::StdoutStream as _;
        match self {
            Self::Sink => Box::new(wasmtime_wasi::p2::pipe::SinkOutputStream),
            Self::Host(Stream::Out) => wasmtime_wasi::cli::stdout().p2_stream(),
            Self::Host(Stream::Err) => wasmtime_wasi::cli::stderr().p2_stream(),
            Self::Pipe(pipe) => pipe.p2_stream(),
            Self::Live(end) => {
                use wasmtime_wasi::cli::StdoutStream as _;
                end.p2_stream()
            }
        }
    }

    /// The buffer the host reads back afterwards, where this destination is a captured one.
    pub fn pipe(&self) -> Option<&CappedPipe> {
        match self {
            Self::Pipe(pipe) => Some(pipe),
            Self::Sink | Self::Host(_) | Self::Live(_) => None,
        }
    }

    /// Writes bytes the *host* produced here -- the result of a projected call, which the guest
    /// returned rather than wrote.
    ///
    /// Async because one destination is a live pipe into another run, and the write has to
    /// yield while that run drains it rather than blocking the reactor they share.
    pub async fn emit(&self, bytes: &[u8]) -> std::io::Result<()> {
        use std::io::Write as _;
        use tokio::io::AsyncWriteExt as _;
        match self {
            Self::Sink => Ok(()),
            Self::Host(Stream::Out) => std::io::stdout().write_all(bytes),
            Self::Host(Stream::Err) => std::io::stderr().write_all(bytes),
            Self::Pipe(pipe) => {
                pipe.put(bytes);
                Ok(())
            }
            Self::Live(end) => {
                let Some(mut writer) = end.take() else { return Ok(()) };
                // Closing is the write end's own business, in its `Drop` -- see
                // [`crate::live`]. There used to be an explicit `shutdown` here as well, and a
                // mutation showed what belt and braces costs: each mechanism covered the
                // other's absence, so neither was ever tested on its own.
                writer.write_all(bytes).await
            }
        }
    }
}

/// Where an output mode leads. Decides nothing about who writes there.
pub(crate) fn destination_of(mode: &Stdout, cap: usize, which: Stream) -> Destination {
    match mode {
        Stdout::Discard => Destination::Sink,
        Stdout::Inherit => Destination::Host(which),
        Stdout::Capture => Destination::Pipe(CappedPipe::new(cap)),
        Stdout::Pipe(end) => Destination::Live(end.clone()),
    }
}

/// Where the error came from: whether the guest was running when it happened.
///
/// Carried rather than inferred. The two failures look alike once they are both
/// `wasmtime::Error`, and which one it was is the difference between the host refusing an image
/// and the guest going wrong.
pub(crate) enum Started {
    No(wasmtime::Error),
    Yes(wasmtime::Error),
}

/// Turns wasmtime's error into the specific reason the run ended. Recorded facts first: the
/// limiter knows whether it refused memory, which a trap message only hints at.
pub(crate) fn classify(started: Started, ctx: &Ctx) -> Exit {
    let (err, running) = match started {
        Started::No(e) => (e, false),
        Started::Yes(e) => (e, true),
    };
    if let Some(exit) = err.downcast_ref::<I32Exit>() {
        return match exit.0 {
            0 => Exit::Ok,
            code => Exit::Code(code),
        };
    }
    if ctx.limiter.memory_denied() {
        return Exit::MemoryLimit;
    }
    if ctx.limiter.table_denied() {
        return Exit::TableLimit;
    }
    if let Some(trap) = err.downcast_ref::<wasmtime::Trap>() {
        return match trap {
            wasmtime::Trap::Interrupt => Exit::Timeout,
            wasmtime::Trap::OutOfFuel => Exit::OutOfFuel,
            other => Exit::Trap(other.to_string()),
        };
    }
    // Never started, and not a trap on the way in: the store refused to hold what the image
    // needs. The instance ceiling is what reaches here in practice, and the message names the
    // quantity -- which is why it is carried rather than summarised into a verdict of our own.
    if !running {
        return Exit::Uninstantiable(format!("{err:#}"));
    }
    Exit::Trap(format!("{err:#}"))
}
