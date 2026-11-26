//! What an image's manifest declares, enforced where every caller gets it.
//!
//! **This belongs to the library and not to the command.** A manifest is the low-level surface:
//! it says what the image asks for, and the rules about it -- an undeclared name is an error, a
//! required one with no value refuses the launch, a declared one with neither takes its default
//! -- are what make the declaration mean anything. A front end that implemented them would be
//! holding logic the library lacks, and an embedding program would get a sandbox with the
//! declaration unenforced.
//!
//! Nothing here decides authority. It resolves the *environment a launch offers* against what the
//! image declared, and says which names exist to be granted; the grant then narrows within that,
//! as it does for every other capability.

use std::collections::BTreeMap;

use crate::manifest::Manifest;

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum Violation {
    #[error("{name} is not declared by {image}: its manifest names {}",
            if .declared.is_empty() { "no variables at all".to_string() } else { .declared.join(", ") })]
    Undeclared { image: String, name: String, declared: Vec<String> },

    #[error("{name} is required by {image} and was not supplied")]
    MissingRequired { image: String, name: String },
}

/// The environment a run actually gets, and the names that exist for a grant to narrow.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Environment {
    /// Name and value, including defaults the manifest supplied.
    pub offered: Vec<(String, String)>,
    /// **The universe of names**, which is the manifest's where there is one: an unstated
    /// `names` field in a grant is top, and top has to mean *everything the author declared*
    /// rather than everything this launch happened to pass.
    pub declared: Vec<String>,
}

/// Resolve what a launch offers against what the image declared.
///
/// Without a manifest the launch is the whole story, which is what running a bare component
/// means -- there is no declaration to hold it to.
pub fn environment(
    manifest: Option<&Manifest>,
    offered: &[(String, String)],
) -> Result<Environment, Violation> {
    let Some(m) = manifest else {
        return Ok(Environment {
            offered: offered.to_vec(),
            declared: offered.iter().map(|(k, _)| k.clone()).collect(),
        });
    };

    let declared: Vec<String> = m.requests.env.keys().cloned().collect();
    let image = m.microbe.name.clone();

    // Supplying an undeclared name is an error rather than a silent grant: the alternative makes
    // the operator the declarer and the manifest stops meaning anything.
    for (name, _) in offered {
        if !m.requests.env.contains_key(name) {
            return Err(Violation::Undeclared { image, name: name.clone(), declared });
        }
    }

    let mut resolved: BTreeMap<String, String> = offered.iter().cloned().collect();
    for (name, req) in &m.requests.env {
        if resolved.contains_key(name) {
            continue;
        }
        match (&req.default, req.required) {
            // A required name with no value refuses the launch, so a tool never starts half
            // configured rather than starting and failing somewhere less obvious.
            (_, true) => {
                return Err(Violation::MissingRequired { image, name: name.clone() });
            }
            (Some(d), _) => {
                resolved.insert(name.clone(), d.clone());
            }
            // Declared, unsupplied, no default: simply absent, which is a thing a guest can see.
            _ => {}
        }
    }

    Ok(Environment { offered: resolved.into_iter().collect(), declared })
}
