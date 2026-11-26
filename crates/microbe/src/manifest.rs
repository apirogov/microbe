//! The image manifest: what a microbe declares it needs, carried inside the image itself.
//!
//! A manifest is authored as `microbe.toml` beside `Cargo.toml` and travels as a custom section
//! named [`SECTION`] holding canonical JSON. Custom sections are ignored by wasmtime, so an image
//! stays a plain component that `wasmtime run` and `wasm-tools` still understand.
//!
//! **It does not duplicate the interface types.** The component already carries its full WIT type
//! information, which is what reflection reads; the manifest declares *requests*, and `inspect`
//! diffs them against the binary's real import list so the two cannot drift.
//!
//! **This was its own crate, on the rule that a file format should not have to link a runtime.**
//! Nothing was ever able to use that: the check the manifest exists for -- that a declaration
//! matches the binary's real imports -- reads those imports through wasmtime and maps them
//! through the capability registry, so `microbe build` needs both and a runtime-free author-side
//! tool cannot be written against this format as it stands. A boundary whose whole justification
//! is an audience that cannot exist is one to drop.
//!
//! If a reader ever wants a manifest without a runtime -- a registry listing what an image asks
//! for -- that is [`extract`] alone, and it can be split out then, with the consumer in hand.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// The custom section an image carries its manifest in. Versioned in the name, so a future shape
/// is a different section rather than a guess about what the bytes mean.
pub const SECTION: &str = "microbe.manifest.v1";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("reading the manifest as TOML: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("reading the manifest as JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("reading the component: {0}")]
    Wasm(#[from] wasmparser::BinaryReaderError),
    #[error("this image carries no manifest: no `{SECTION}` section")]
    NoManifest,
    #[error("{0}")]
    Invalid(String),
}

/// What one microbe declares about itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub microbe: Meta,
    #[serde(default)]
    pub requests: Requests,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub name: String,
    pub version: String,
    /// The default entry point, as `interface#function`. A caller may name another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
}

/// What the microbe asks the operator for. **The maximum, not the grant**: an operator may hand
/// over less, and never more.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Requests {
    /// Every capability this microbe may be granted, by the names a grant uses -- not interface
    /// ids. Verified at build against the component's real import list.
    #[serde(default)]
    pub capabilities: BTreeMap<String, CapRequest>,
    /// Every variable this microbe may read. Nothing outside this set can ever reach it.
    #[serde(default)]
    pub env: BTreeMap<String, EnvRequest>,
}

/// One declared capability.
///
/// A capability can be **required**, because for most microbes worth writing some capability is
/// not an enhancement but the whole point: a formatter granted no `fs` has no source tree to
/// format, and a run of it is not a lesser formatting, it is nothing. Declaring that is the
/// author's one chance to say so, and a launch that withholds it is refused before the run
/// starts rather than after the first call fails.
///
/// Optional is the other real case and stays the default, since what is withheld answers with
/// nothing: a microbe that logs if it can and works if it cannot declares `log` and takes what
/// it is given.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapRequest {
    /// A launch that does not grant this capability is refused.
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
}

/// One declared environment variable.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnvRequest {
    /// Used when the launch supplies no value. A declared name with neither is simply absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    /// A launch supplying no value for this name is refused, so a tool never starts half
    /// configured.
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

// **No limits here, by D36**: a manifest asks for capabilities and never for quotas. How much
// fuel, time or memory an arbitrary microbe needs is not knowable, so a quantity floor is an
// unverifiable claim by the least trusted party -- and a manifest-supplied *default* is worse,
// since an author could set a generous one and get it from every operator who did not override
// it. Limits are the operator's, and the host's conservative profile is what stands when the
// operator says nothing. A microbe that genuinely knows its floor reads its own bounds and stops
// on its first instruction, which puts the claim where it can be checked.

impl Manifest {
    /// Parse `microbe.toml`.
    pub fn from_toml(text: &str) -> Result<Self, Error> {
        let m: Manifest = toml::from_str(text)?;
        m.validate()?;
        Ok(m)
    }

    /// The canonical JSON an image carries. `serde_json` writes maps in key order and this type's
    /// maps are `BTreeMap`, so the same manifest is the same bytes -- which is what lets an image
    /// digest be stable.
    pub fn to_json(&self) -> Result<Vec<u8>, Error> {
        Ok(serde_json::to_vec(self)?)
    }

    pub fn from_json(bytes: &[u8]) -> Result<Self, Error> {
        let m: Manifest = serde_json::from_slice(bytes)?;
        m.validate()?;
        Ok(m)
    }

    fn validate(&self) -> Result<(), Error> {
        if self.microbe.name.is_empty() {
            return Err(Error::Invalid("a microbe needs a name".into()));
        }
        if self.requests.capabilities.keys().any(String::is_empty) {
            return Err(Error::Invalid("a capability needs a name".into()));
        }
        for name in self.requests.env.keys() {
            if name.is_empty() || name.contains('=') {
                return Err(Error::Invalid(format!("not an environment variable name: {name:?}")));
            }
        }
        Ok(())
    }

    /// Every capability this microbe declares, required and optional alike.
    pub fn declared(&self) -> Vec<String> {
        self.requests.capabilities.keys().cloned().collect()
    }

    /// Those it cannot run without. A launch granting less than this is refused.
    pub fn required(&self) -> Vec<String> {
        self.requests
            .capabilities
            .iter()
            .filter(|(_, r)| r.required)
            .map(|(c, _)| c.clone())
            .collect()
    }

    /// Which of these imports no declared capability answers for.
    ///
    /// **Which interfaces a capability covers is the host's to know**, not this crate's: a
    /// manifest is a file format, and the mapping from `stdio` to three WASI interface ids is a
    /// fact about the runtime. So the caller passes the test and this walks the imports.
    ///
    /// Required or optional makes no difference here: both are declarations, and an import has
    /// to be answered by one of them whichever way the author marked it.
    pub fn undeclared<'a>(
        &self,
        imports: &'a [String],
        covered: impl Fn(&str, &[String]) -> bool,
    ) -> Vec<&'a str> {
        let declared = self.declared();
        imports.iter().map(String::as_str).filter(|i| !covered(i, &declared)).collect()
    }
}

/// Add the manifest to a component as a custom section, replacing one already there.
///
/// A custom section at the end of a component is valid and ignored by everything that does not
/// look for it, so this leaves a plain component behind.
pub fn embed(component: &[u8], manifest: &Manifest) -> Result<Vec<u8>, Error> {
    let mut out = strip(component)?;
    let section =
        wasm_encoder::CustomSection { name: SECTION.into(), data: manifest.to_json()?.into() };
    // The id byte is the section framing and `Encode` does not write it -- it writes the length
    // and the body only, which `Section::section` prefixes. Writing the body alone produced a
    // component whose next section id was read out of our JSON.
    out.push(wasm_encoder::ComponentSection::id(&section));
    wasm_encoder::Encode::encode(&section, &mut out);
    Ok(out)
}

/// The manifest an image carries, if it carries one.
pub fn extract(component: &[u8]) -> Result<Manifest, Error> {
    for payload in wasmparser::Parser::new(0).parse_all(component) {
        if let wasmparser::Payload::CustomSection(c) = payload?
            && c.name() == SECTION
        {
            return Manifest::from_json(c.data());
        }
    }
    Err(Error::NoManifest)
}

/// Every byte of the component except a manifest section, so stamping twice is the same as
/// stamping once.
fn strip(component: &[u8]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::with_capacity(component.len());
    let mut last = 0usize;
    for payload in wasmparser::Parser::new(0).parse_all(component) {
        if let wasmparser::Payload::CustomSection(c) = payload?
            && c.name() == SECTION
        {
            // `range` covers the section's contents; the id and size bytes precede it, and the
            // header is at most 1 + 5 bytes. Find the id byte by walking back over the LEB.
            let start = section_start(component, c.range().start);
            out.extend_from_slice(&component[last..start]);
            last = c.range().end;
        }
    }
    out.extend_from_slice(&component[last..]);
    Ok(out)
}

/// Walk back from a section's payload to the `0x00` id byte that introduces it.
///
/// A section is `id | size | payload`, and `size` is an unsigned LEB128 whose bytes all carry the
/// high bit except the last. So the byte before the payload is the LEB's last, every byte before
/// that with the high bit set belongs to it too, and the one before those is the id.
fn section_start(bytes: &[u8], payload_start: usize) -> usize {
    let mut leb = payload_start - 1; // the LEB's final byte
    while leb > 0 && bytes[leb - 1] & 0x80 != 0 {
        leb -= 1;
    }
    leb - 1 // the id byte
}
