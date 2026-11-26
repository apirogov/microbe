//! The compute flavor: a sandboxed typed function.
//!
//! A compute microbe is a component with **no imports at all**. It cannot read a clock, open a
//! file, or learn anything about the machine it runs on: its only channel to the world is its
//! arguments, and its only output is its return value. That is checked against the binary before
//! it runs, so it is a property of the image rather than a promise in its documentation -- and
//! because it holds, two identical calls must produce identical answers, which is what makes
//! results of a compute microbe safe to cache and compare.
//!
//! The signature is not known to the host at compile time. It is read out of the component, so a
//! caller can invoke a function whose types it never saw, and a text argument can be decoded
//! against the type the guest actually declared.

use wasmtime::Result;
use wasmtime::Store;
use wasmtime::component::{Linker, Val, types};
use wasmtime::error::{bail, format_err};
use wasmtime_wasi::WasiCtx;

use crate::ctx::Ctx;
use crate::engine::Runtime;
use crate::image::Image;
use crate::limits::{Limits, RunLimiter};
use crate::policy::Policy;
use crate::reflect::{exact_name, find_export};
use crate::value::Signature;

/// Which exported function to call.
///
/// Written `interface#function` -- `example:text/counter@0.1.0#count` -- or just `function` for a
/// function exported from the component root. The version is optional: an interface named without
/// one matches whatever version the binary exports, the same tolerance wasmtime applies when it
/// resolves imports, and the reason a guest built against WASI 0.2.6 can run on a host that
/// provides 0.2.12.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    interface: Option<String>,
    func: String,
}

impl Entry {
    pub fn new(interface: Option<impl Into<String>>, func: impl Into<String>) -> Self {
        Self { interface: interface.map(Into::into), func: func.into() }
    }

    pub fn parse(spec: &str) -> Result<Self> {
        match spec.split_once('#') {
            None if spec.is_empty() => bail!("an entry point cannot be empty"),
            None => Ok(Self { interface: None, func: spec.to_string() }),
            Some((_, "")) => bail!("{spec:?} names an interface but no function"),
            Some((iface, func)) => {
                Ok(Self { interface: Some(iface.to_string()), func: func.to_string() })
            }
        }
    }

    pub fn interface(&self) -> Option<&str> {
        self.interface.as_deref()
    }

    pub fn func(&self) -> &str {
        &self.func
    }
}

impl std::fmt::Display for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.interface {
            Some(iface) => write!(f, "{iface}#{}", self.func),
            None => write!(f, "{}", self.func),
        }
    }
}

/// The result of a compute-flavor call.
#[derive(Debug, Clone)]
pub struct ComputeOutcome {
    pub results: Vec<Val>,
    /// Instructions consumed, if the engine meters fuel. Deterministic for a compute microbe,
    /// so it is a usable cost measure and not just a diagnostic.
    pub fuel_used: Option<u64>,
}

/// One compute-flavor call.
#[derive(Debug, Clone)]
pub struct ComputeRequest {
    pub entry: Entry,
    pub args: Vec<Val>,
    pub limits: Limits,
}

impl Runtime {
    /// Reads the declared type of an entry point out of the image, without running it.
    pub fn signature(&self, image: &Image, entry: &Entry) -> Result<Signature> {
        let ty = image.component().component_type();
        let engine = self.engine();

        let item = match entry.interface() {
            None => {
                find_export(ty.exports(engine), entry.func())
                    .ok_or_else(|| {
                        format_err!("this image exports no function {:?}", entry.func())
                    })?
                    .1
            }
            Some(iface) => {
                let (_, item) = find_export(ty.exports(engine), iface)
                    .ok_or_else(|| format_err!("this image exports no interface {iface:?}"))?;
                let types::ComponentItem::ComponentInstance(instance) = item else {
                    bail!("{iface:?} is not an interface");
                };
                find_export(instance.exports(engine), entry.func())
                    .ok_or_else(|| {
                        format_err!("interface {iface:?} exports no function {:?}", entry.func())
                    })?
                    .1
            }
        };

        let types::ComponentItem::ComponentFunc(func) = item else {
            bail!("{entry} is not a function");
        };
        Ok(Signature::from_func_type(&func))
    }

    /// Calls a compute microbe.
    ///
    /// Refuses any image that imports anything: without that check the flavor's whole promise --
    /// no authority, therefore reproducible -- would be an assumption instead of a fact.
    pub async fn call(&self, image: &Image, req: ComputeRequest) -> Result<ComputeOutcome> {
        if !image.imports().is_empty() {
            bail!(
                "this is not a pure computation: the image imports {}. Run it in the process \
                 flavor, where its authority is brokered.",
                image.imports().join(", ")
            );
        }

        let signature = self.signature(image, &req.entry)?;
        check_arity(&req.entry, &signature, &req.args)?;

        // No WASI is linked at all, so this context exists only to carry the limiter: there is
        // nothing for a policy to broker when the image asked for nothing.
        // Nothing is granted and nothing is declared for this run to narrow, so the tree is the
        // installed set and a run holding none of it -- which is what the compute flavour is.
        let policy = Policy::pure();
        let tree = crate::tree::Tree::rooted(
            crate::policy::decls(std::iter::empty()),
            policy.grant(),
            &req.limits,
            &image.digest_hex(),
            // The compute flavour links no WASI at all, so there is nothing a manifest could
            // declare that this run could reach. Nothing granted, nothing to declare.
            None,
        )?;
        let ctx = Ctx::new(
            WasiCtx::builder().build(),
            policy,
            RunLimiter::new(req.limits.clone(), tree),
            image.digest_hex(),
        );
        let linker: Linker<Ctx> = Linker::new(self.engine());

        let mut store = Store::new(self.engine(), ctx);
        store.limiter(|ctx| &mut ctx.limiter);
        store.set_epoch_deadline(self.deadline_ticks(req.limits.wall));
        if self.fuel_metering() {
            store.set_fuel(req.limits.fuel.unwrap_or(u64::MAX))?;
        }

        let instance = linker.instantiate_async(&mut store, image.component()).await?;
        let func = resolve(self, image, &mut store, &instance, &req.entry)?;

        let mut results = vec![Val::Bool(false); signature.results.len()];
        func.call_async(&mut store, &req.args, &mut results).await?;

        let fuel_used = if self.fuel_metering() {
            let remaining = store.get_fuel().unwrap_or(0);
            Some(req.limits.fuel.unwrap_or(u64::MAX).saturating_sub(remaining))
        } else {
            None
        };

        Ok(ComputeOutcome { results, fuel_used })
    }
}

/// Finds the function an [`Entry`] names on an instantiated component.
///
/// Shared by every flavor that drives a typed export: the compute flavor, which links no WASI at
/// all, and rung 3, which links the brokered kind. Resolution goes through the exact export
/// names the binary uses, which the signature lookup has already matched version-tolerantly.
pub(crate) fn resolve(
    rt: &Runtime,
    image: &Image,
    store: &mut Store<Ctx>,
    instance: &wasmtime::component::Instance,
    entry: &Entry,
) -> Result<wasmtime::component::Func> {
    let index = match entry.interface() {
        None => instance
            .get_export_index(&mut *store, None, &exact_name(rt, image, None, entry.func())?)
            .ok_or_else(|| format_err!("{entry} vanished between reflection and call"))?,
        Some(iface) => {
            let iface_name = exact_name(rt, image, None, iface)?;
            let iface_index = instance
                .get_export_index(&mut *store, None, &iface_name)
                .ok_or_else(|| format_err!("interface {iface_name:?} is not instantiated"))?;
            let func_name = exact_name(rt, image, Some(iface), entry.func())?;
            instance
                .get_export_index(&mut *store, Some(&iface_index), &func_name)
                .ok_or_else(|| format_err!("{entry} vanished between reflection and call"))?
        }
    };
    instance.get_func(store, index).ok_or_else(|| format_err!("{entry} is not a function"))
}

/// Checks that a call matches the signature the image declared, before anything is instantiated.
///
/// Arity only: the values themselves were decoded against this same signature, so a mismatch
/// here is the caller passing the wrong number of them.
pub(crate) fn check_arity(entry: &Entry, signature: &Signature, args: &[Val]) -> Result<()> {
    if signature.params.len() != args.len() {
        bail!(
            "{} takes {} argument(s), got {}: {}",
            entry,
            signature.params.len(),
            args.len(),
            signature.render(entry.func())
        );
    }
    Ok(())
}
