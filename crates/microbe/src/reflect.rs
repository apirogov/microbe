//! Reading an image's shape out of its binary.
//!
//! The host is not compiled against the images it runs, so everything it knows about one it reads
//! from the component itself: what it imports, which is its maximum authority, and what it
//! exports, which is what a caller can ask it to do. That is also how a caller discovers an entry
//! point it had no prior knowledge of.
//!
//! Names carry versions and a guest's version comes from whatever toolchain built it -- a stock
//! Rust command component imports `wasi:cli/stdin@0.2.6` while exporting `wasi:cli/run@0.2.0` --
//! so every lookup here treats the `@version` suffix as optional.
//!
//! There is no notion here of what *kind* of thing an image is. It offers entry points and it asks
//! for authority; both are read from the binary, and how it gets invoked is the caller's choice.

use wasmtime::Result;
use wasmtime::component::types;
use wasmtime::error::{bail, format_err};

use crate::compute::Entry;
use crate::engine::Runtime;
use crate::image::Image;
use crate::value::Signature;

/// The `wasi:cli/run` export that makes an image runnable as a program.
const RUN_INTERFACE: &str = "wasi:cli/run";

/// One function an image exports, with the type it declares for it.
#[derive(Debug, Clone)]
pub struct ExportedFunc {
    /// The interface it belongs to, as the binary spells it, or `None` for the component root.
    pub interface: Option<String>,
    pub name: String,
    pub signature: Signature,
}

impl ExportedFunc {
    /// The entry point that names this function.
    pub fn entry(&self) -> Entry {
        Entry::new(self.interface.clone(), self.name.clone())
    }

    /// The declaration as WIT-ish text.
    pub fn render(&self) -> String {
        self.signature.render(&self.name)
    }
}

impl Runtime {
    /// Every function this image exports, interfaces walked one level deep.
    pub fn exported_funcs(&self, image: &Image) -> Vec<ExportedFunc> {
        let ty = image.component().component_type();
        let engine = self.engine();
        let mut found = Vec::new();

        for (name, item) in ty.exports(engine) {
            match item.ty {
                types::ComponentItem::ComponentFunc(func) => found.push(ExportedFunc {
                    interface: None,
                    name: name.to_string(),
                    signature: Signature::from_func_type(&func),
                }),
                types::ComponentItem::ComponentInstance(instance) => {
                    for (inner, item) in instance.exports(engine) {
                        if let types::ComponentItem::ComponentFunc(func) = item.ty {
                            found.push(ExportedFunc {
                                interface: Some(name.to_string()),
                                name: inner.to_string(),
                                signature: Signature::from_func_type(&func),
                            });
                        }
                    }
                }
                _ => {}
            }
        }
        found
    }

    /// Whether this image exports `wasi:cli/run`, which is what lets it be driven like a
    /// program: streams, arguments, an exit status.
    ///
    /// This is a property of one entry point, not a kind of image. The same binary can export a
    /// runnable entry and typed ones, and the caller picks which to use.
    pub fn is_runnable(&self, image: &Image) -> bool {
        self.exported_funcs(image).iter().any(|f| {
            f.name == "run"
                && f.interface.as_deref().is_some_and(|i| version_tolerant_eq(i, RUN_INTERFACE))
        })
    }
}

/// True if `actual` is `wanted`, with or without an `@version` suffix.
pub(crate) fn version_tolerant_eq(actual: &str, wanted: &str) -> bool {
    actual == wanted
        || (actual.len() > wanted.len()
            && actual.starts_with(wanted)
            && actual.as_bytes()[wanted.len()] == b'@')
}

/// Finds an export by name, tolerating an omitted `@version`. Prefers an exact hit.
pub(crate) fn find_export<'a, I>(exports: I, wanted: &str) -> Option<(String, types::ComponentItem)>
where
    I: Iterator<Item = (&'a str, types::ComponentExtern<'a>)>,
{
    let mut versioned = None;
    for (name, item) in exports {
        if name == wanted {
            return Some((name.to_string(), item.ty));
        }
        if versioned.is_none() && version_tolerant_eq(name, wanted) {
            versioned = Some((name.to_string(), item.ty));
        }
    }
    versioned
}

/// The name as the binary spells it, given a name that may omit the version.
pub(crate) fn exact_name(
    rt: &Runtime,
    image: &Image,
    within: Option<&str>,
    wanted: &str,
) -> Result<String> {
    let ty = image.component().component_type();
    let engine = rt.engine();
    let found = match within {
        None => find_export(ty.exports(engine), wanted).map(|(name, _)| name),
        Some(iface) => {
            let (_, item) = find_export(ty.exports(engine), iface)
                .ok_or_else(|| format_err!("this image exports no interface {iface:?}"))?;
            let types::ComponentItem::ComponentInstance(instance) = item else {
                bail!("{iface:?} is not an interface");
            };
            find_export(instance.exports(engine), wanted).map(|(name, _)| name)
        }
    };
    found.ok_or_else(|| format_err!("this image exports no {wanted:?}"))
}
