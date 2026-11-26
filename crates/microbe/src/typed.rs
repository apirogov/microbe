//! Rung 3: a typed function, under brokered authority.
//!
//! The shape composition actually runs on. A microbe another program calls -- or that another
//! microbe will call -- is a function with declared parameters and a declared result, not a
//! command and not a stream filter. Rungs 1 and 2 are the *shell's* shapes: they exist because a
//! terminal has argv and a pipe, and they flatten everything to bytes on the way through.
//!
//! The difference from the compute flavor is authority and nothing else. [`Runtime::call`] drives
//! the same typed export, but refuses any image that imports anything, because that refusal is
//! what makes its answer reproducible. That promise is worth keeping and it is also unkeepable
//! by ordinary Rust: growing a `Vec` links std's runtime, which imports the whole of `wasi:cli`
//! whether or not the guest can observe it. So a typed microbe written normally has thirteen
//! imports and is not a computation -- it is this, a typed function whose imports are brokered
//! exactly as a program's are.
//!
//! It therefore goes through [`crate::process::prepare`], like the other two rungs, and gets the
//! same instance-scoped streams a program does: a typed guest is still a std program, and its
//! `println!`, its environment and its panic message all go through `wasi:cli`. What it does not
//! get is a stream in its signature; that is rung 2, and the reason rung 2 exists is to stream
//! more than fits in memory, which a `list<u8>` parameter cannot do.

use wasmtime::Result;
use wasmtime::component::Val;

use crate::compute::{self, Entry};
use crate::ctx::Ctx;
use crate::engine::Runtime;
use crate::image::Image;
use crate::limits::RunLimiter;
use crate::pipe::CappedPipe;
use crate::process::{self, Exit, Prepared, ProcessOutcome, ProcessRequest, Started};

/// One rung-3 call: which function, with which arguments, under which authority.
#[derive(Debug, Clone)]
pub struct TypedRequest {
    pub entry: Entry,
    pub args: Vec<Val>,
    /// The authority the call runs with. It is a [`ProcessRequest`] because the question is the
    /// same one the other rungs ask -- a typed microbe is granted, audited, bounded and given
    /// files exactly as a program is, and the only thing that differs is which export is driven.
    pub run: ProcessRequest,
}

/// What a rung-3 call produced.
#[derive(Debug, Clone)]
pub struct TypedOutcome {
    /// The function's return values, one per declared result.
    pub results: Vec<Val>,
    /// Everything that is true of any run: how it ended, what it wrote, what it was allowed.
    /// Shared with the other rungs rather than restated, so a caller reads one set of facts.
    pub run: ProcessOutcome,
}

impl Runtime {
    /// Calls a typed export with its authority brokered.
    ///
    /// The signature is read out of the image first, so a call with the wrong number of
    /// arguments is refused before anything is instantiated and nothing runs.
    pub async fn run_typed(&self, image: &Image, req: TypedRequest) -> Result<TypedOutcome> {
        let signature = self.signature(image, &req.entry)?;
        compute::check_arity(&req.entry, &signature, &req.args)?;

        let Prepared { mut builder, audit, streams, keep: _keep, decls } =
            process::prepare(self, &req.run)?;
        let (out_pipe, err_pipe) = match &streams {
            Some(ends) => (ends.out_pipe().cloned(), ends.err_pipe().cloned()),
            None => (None, None),
        };

        let policy = req.run.policy.clone();
        let tree = crate::tree::Tree::rooted(
            decls,
            req.run.policy.grant(),
            &req.run.limits,
            &image.digest_hex(),
            req.run.manifest.as_ref(),
        )?;
        let limiter = RunLimiter::new(req.run.limits.clone(), tree);
        let mut ctx = Ctx::new(builder.build(), policy, limiter, image.digest_hex());
        ctx.audit = audit;
        ctx.offering(self, &req.run);

        let linker = process::linker(self)?;
        let mut store = process::store(self, ctx, &req.run.limits)?;

        // The epoch bounds a spinning guest; the outer timeout bounds one blocked in a host call,
        // where the epoch never gets a chance to fire. Both are needed.
        let grace = req.run.limits.wall + std::time::Duration::from_secs(1);
        let mut results = vec![Val::Bool(false); signature.results.len()];
        let call = async {
            // Instantiation and resolution are both the host failing to drive the image rather
            // than the guest going wrong, so they are `No`: nothing of the guest has run.
            let instance = linker
                .instantiate_async(&mut store, image.component())
                .await
                .map_err(Started::No)?;
            let func = compute::resolve(self, image, &mut store, &instance, &req.entry)
                .map_err(|e| Started::No(wasmtime::Error::msg(format!("{e:#}"))))?;
            func.call_async(&mut store, &req.args, &mut results).await.map_err(Started::Yes)
        };
        let result = tokio::time::timeout(grace, call).await;

        let fuel_used = process::fuel_used(self, &mut store, &req.run.limits);
        let mut ctx = store.into_data();
        ctx.settle(fuel_used, true);
        let ctx = ctx;
        let exit = match result {
            Err(_elapsed) => Exit::Timeout,
            // A typed function reports failure in its return value, not in an exit status, so a
            // call that returned at all is `Ok` however the `result` inside it reads. Rendering
            // that to a status is the front end's business -- see `microbe call`.
            Ok(Ok(())) => Exit::Ok,
            Ok(Err(started)) => process::classify(started, &ctx),
        };
        if exit != Exit::Ok {
            results.clear();
        }

        Ok(TypedOutcome {
            results,
            run: ProcessOutcome {
                exit,
                stdout: out_pipe.as_ref().map(CappedPipe::contents).unwrap_or_default(),
                stderr: err_pipe.as_ref().map(CappedPipe::contents).unwrap_or_default(),
                stdout_truncated: out_pipe.as_ref().is_some_and(CappedPipe::truncated),
                stderr_truncated: err_pipe.as_ref().is_some_and(CappedPipe::truncated),
                fuel_used,
                audit: ctx.audit().entries().to_vec(),
            },
        })
    }
}

/// Whether this image offers a typed export that rung 3 could drive.
///
/// Anything that is neither of the other two rungs: `wasi:cli/run` is a program and
/// `microbe:abi/tool` is a filter, and both are reached by their own machinery rather than by
/// name. What is left is a function a caller names.
pub fn typed_exports(rt: &Runtime, image: &Image) -> Vec<Entry> {
    rt.exported_funcs(image)
        .iter()
        .filter(|f| {
            let iface = f.interface.as_deref();
            let is_program =
                iface.is_some_and(|i| crate::reflect::version_tolerant_eq(i, "wasi:cli/run"));
            let is_filter =
                iface.is_some_and(|i| crate::reflect::version_tolerant_eq(i, "microbe:abi/tool"));
            !is_program && !is_filter
        })
        .map(|f| Entry::new(f.interface.clone(), f.name.clone()))
        .collect()
}
