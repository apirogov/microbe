//! Section 5's refusal vocabulary: the incubator's negative answer, fixed uniformly for every
//! capability (R3) and shared by admission, which has no vocabulary of its own.

use crate::grant::{CapName, FieldName, QuantName};

/// Each token says **what was wrong**, not where the incubator decided it. Section 7 applies the
/// orderings; section 5 fixes them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Token {
    /// What was asked for lies outside what the asker holds.
    Denied,
    /// A limit the request is subject to cannot supply what it needs.
    Exhausted,
    /// The arguments were rejected on their own terms.
    PreconditionFailed,
    /// Did not complete, and the implementation does not decompose why.
    Failed,
}

/// What the refusal names, beside its token.
///
/// **A reason is not a token** (D26). The token set is fixed and adding to it is a compatibility
/// break; a reason is a payload, so a caller that ignores it behaves exactly as it did before.
/// That is why the reason is where the detail goes. Section 5 gives the next acts a reason buys
/// inside `exhausted`, and gives them once: restated here they drifted, dropping one and keeping
/// the count that named it.
///
/// It names only what the asker could already learn. A run reads its own bounds and balances
/// (D24), a capability's fields are declared, and the asker wrote the request -- so a reason tells
/// it which part of what it already knew went wrong, never anything new.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Reason {
    /// A capability: not held, not permitted, or required and absent.
    Capability(CapName),
    /// One narrowing field of a capability: wider than the asker holds, below a declared floor, or
    /// carrying a value of the wrong shape.
    Field(CapName, FieldName),
    /// One quantity: its limit could not supply what was needed, its bound was wider than the
    /// asker may pass on, or it was stated for a capability the request does not name.
    Quantity(QuantName),
    /// A handle naming a run the asker did not spawn (G10).
    Handle,
    /// Nothing. `failed` does not decompose, by its own rule.
    Undecomposed,
}

/// A negative answer: the token, and what it names.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Refusal {
    pub token: Token,
    pub reason: Reason,
}

impl Refusal {
    pub fn denied(reason: Reason) -> Self {
        Refusal { token: Token::Denied, reason }
    }

    pub fn exhausted(q: &str) -> Self {
        Refusal { token: Token::Exhausted, reason: Reason::Quantity(q.into()) }
    }

    pub fn unmet(reason: Reason) -> Self {
        Refusal { token: Token::PreconditionFailed, reason }
    }

    pub fn failed() -> Self {
        Refusal { token: Token::Failed, reason: Reason::Undecomposed }
    }
}

/// The answer to a call, or to a request to admit a run: the result, or a refusal.
pub type Answer<T> = Result<T, Refusal>;
