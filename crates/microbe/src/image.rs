//! A loaded microbe image.
//!
//! An image is one component plus the facts the host needs about it before it runs: its content
//! digest, which is its identity, and its real import list, which is its maximum authority.
//!
//! The import list is read from the binary, never from a declaration. That is what makes an
//! image's authority auditable: a manifest can claim less than the binary does, so the binary is
//! the source of truth and the manifest is checked against it.

use sha2::{Digest, Sha256};
use wasmtime::Engine;
use wasmtime::Result;
use wasmtime::component::Component;
use wasmtime::error::Context as _;

#[derive(Clone)]
pub struct Image {
    digest: [u8; 32],
    component: Component,
    imports: Vec<String>,
}

/// By what it is rather than what it holds: a compiled component has no useful rendering, and
/// the digest is the identity everything else names an image by.
impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Image")
            .field("digest", &self.digest_hex())
            .field("imports", &self.imports.len())
            .finish_non_exhaustive()
    }
}

impl Image {
    pub(crate) fn new(engine: &Engine, bytes: &[u8]) -> Result<Self> {
        let digest: [u8; 32] = Sha256::digest(bytes).into();
        let component = Component::new(engine, bytes).context("compiling the component")?;
        let imports = reflect_imports(engine, &component)?;
        Ok(Self { digest, component, imports })
    }

    /// The image id: sha256 of the component file.
    pub fn digest(&self) -> &[u8; 32] {
        &self.digest
    }

    pub fn digest_hex(&self) -> String {
        self.digest.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Every name this component imports, as written in the binary. Sorted, so two images with
    /// the same authority compare equal here regardless of section order.
    pub fn imports(&self) -> &[String] {
        &self.imports
    }

    pub fn component(&self) -> &Component {
        &self.component
    }
}

fn reflect_imports(engine: &Engine, component: &Component) -> Result<Vec<String>> {
    let ty = component.component_type();
    let mut names: Vec<String> = ty.imports(engine).map(|(name, _item)| name.to_string()).collect();
    names.sort();
    Ok(names)
}
