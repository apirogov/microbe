//! What the host does with an entry point, read off its signature and nothing else.
//!
//! A microbe is one typed function. Everything else -- a command with an exit status, a filter
//! on a pipe -- is the *host* presenting that function in a shape a terminal can reach, and
//! which presentation applies is decided here, by looking at the declared parameters and result.
//! No interface name is consulted and no flag overrides it, so an image cannot claim a shape its
//! signature does not have.
//!
//! The two older entry points fall out of the same table rather than being special:
//!
//! | signature | feed | emit |
//! |---|---|---|
//! | `func() -> result<_, _>` | nothing | nothing, failing with a message -- *this is `wasi:cli/run`* |
//! | `func(string) -> string` | the whole of stdin | the result, to stdout |
//! | `func(list<u8>) -> list<u8>` | the whole of stdin | the result, to stdout |
//! | `func(input-stream, output-stream, output-stream) -> result<_, u8>` | the live ends | nothing, failing with a status -- *this is `microbe:abi/tool`* |
//!
//! A signature that matches no row has no projection. That is not a refusal of the image: it is
//! still callable by name with [`crate::Runtime::run_typed`], where the caller supplies the
//! arguments and reads the results instead of the host guessing at them from a byte stream.
//!
//! **Handles are recognised by position, not by identity.** A component's type, before it is
//! instantiated, spells `input-stream` as `Own(Uninstantiated { index: 3 })` -- an index into
//! that component, which cannot be compared with the host's own stream types. Only after
//! instantiation does it resolve to `Own(Host(..))`, equal to `ResourceType::host::<DynInputStream>()`.
//! So the shape is settled here from arity and kind, and the identity of each handle is checked
//! against the real thing at the point the arguments are built, where getting it wrong is a
//! refusal with a sentence rather than a stream flowing the wrong way.

use wasmtime::component::Type;

use crate::value::Signature;

/// How the host supplies the call's parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feed {
    /// No parameters. The guest reaches its input, if it wants one, through `wasi:cli`.
    Nothing,
    /// One `string`: the whole of stdin, which must be UTF-8.
    Text,
    /// One `list<u8>`: the whole of stdin, as bytes.
    Bytes,
    /// Three handles, in the order `stdin, stdout, stderr`: the live ends, nothing materialised.
    Streams,
    /// Every parameter, from one JSON document on stdin -- an object keyed by parameter name,
    /// or a positional array. The road for signatures the blessed rows cannot fit.
    Json,
}

impl Feed {
    /// Whether the host reads the run's input itself to build the parameters.
    fn reads_input(self) -> bool {
        !matches!(self, Self::Nothing)
    }
}

/// How a value is spelled on a byte stream.
///
/// The **feed decides it**, so a run answers in the dialect it was asked in: text in, text out.
/// A caller that sent JSON gets JSON back, including for a record or a variant; one that piped
/// a line of text gets the result verbatim where it is text or bytes, and WAVE -- the spelling
/// WIT itself uses -- for anything structured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Native,
    Json,
}

/// How a returned `err` becomes a status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The error payload is an integer, so it *is* the status. `err(0)` is still a failure --
    /// zero is what `ok` says -- and becomes 1.
    Status,
    /// Anything else: rendered to stderr, and the run exits 1.
    Message,
}

/// What the host does with what comes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Emit {
    /// Whether a success carries a value to write to stdout.
    pub payload: bool,
    /// How the signature says a failure, where it can say one at all.
    pub failure: Option<Failure>,
}

/// One entry point's presentation: where its arguments come from, where its answer goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Projection {
    pub feed: Feed,
    pub emit: Emit,
}

/// Which of the instance's own streams the signature has taken over.
///
/// Where the host feeds a parameter from stdin or writes a result to stdout, the instance must
/// not also see those bytes: `std::io::stdin()` and the parameter would race for one cursor, and
/// a `println!` would interleave with the result and corrupt it. So **the signature wins and std
/// gets what is left** -- an input already at its end, and a stdout routed to stderr so a debug
/// print stays visible without being mistaken for the answer.
///
/// stderr is never taken. Rust's panic message goes there and nowhere else, and a microbe that
/// panicked silently is indistinguishable from one that failed in silence.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Taken {
    pub stdin: bool,
    pub stdout: bool,
}

impl Projection {
    /// The streams this projection takes over, which decides how the instance's own are bound.
    pub fn taken(&self) -> Taken {
        Taken {
            stdin: self.feed.reads_input(),
            // A streaming shape is handed a stdout of its own, so the instance must not write
            // to the same place by another route.
            stdout: self.feed == Feed::Streams || self.emit.payload,
        }
    }

    /// How this projection spells a value on the way out.
    pub fn dialect(&self) -> Dialect {
        match self.feed {
            Feed::Json => Dialect::Json,
            _ => Dialect::Native,
        }
    }
}

/// How the host would drive this signature, or `None` where no shape fits.
pub fn project(signature: &Signature) -> Option<Projection> {
    Some(Projection { feed: feed(&signature.params)?, emit: emit(&signature.results)? })
}

fn feed(params: &[(String, Type)]) -> Option<Feed> {
    let types: Vec<&Type> = params.iter().map(|(_, t)| t).collect();
    match types.as_slice() {
        [] => Some(Feed::Nothing),
        [Type::String] => Some(Feed::Text),
        [t] if is_bytes(t) => Some(Feed::Bytes),
        [Type::Own(_), Type::Own(_), Type::Own(_)] => Some(Feed::Streams),
        // **Matched last, on purpose.** `func(string) -> string` fits here too, and taking it
        // would mean piping `"a b c"` with the quotes to a thing that wants a line of text.
        // The blessed rows are the unix road; this is the one for everything else.
        rest if rest.iter().all(|t| encodable(t)) => Some(Feed::Json),
        _ => None,
    }
}

/// Whether a type can cross as JSON at all.
///
/// A handle cannot: it is a live conduit into the host, and the nearest thing JSON has is a
/// number that means nothing on the other side. A signature carrying one outside the blessed
/// three positions therefore has no projection, and `microbe call` is what drives it.
fn encodable(ty: &Type) -> bool {
    match ty {
        Type::Own(_) | Type::Borrow(_) => false,
        Type::List(l) => encodable(&l.ty()),
        Type::Option(o) => encodable(&o.ty()),
        Type::Result(r) => {
            r.ok().as_ref().is_none_or(encodable) && r.err().as_ref().is_none_or(encodable)
        }
        Type::Tuple(t) => t.types().all(|t| encodable(&t)),
        Type::Record(r) => r.fields().all(|f| encodable(&f.ty)),
        Type::Variant(v) => v.cases().all(|c| c.ty.as_ref().is_none_or(encodable)),
        _ => true,
    }
}

fn emit(results: &[Type]) -> Option<Emit> {
    match results {
        [] => Some(Emit { payload: false, failure: None }),
        [Type::Result(r)] => Some(Emit {
            payload: r.ok().is_some(),
            failure: Some(match r.err() {
                Some(t) if is_integer(&t) => Failure::Status,
                _ => Failure::Message,
            }),
        }),
        // One value of any other type: written out, with no way to say a failure.
        [_] => Some(Emit { payload: true, failure: None }),
        // The component model allows more, but a byte stream has no way to say where one ends
        // and the next begins. Named arguments and typed results are what `run_typed` is for.
        _ => None,
    }
}

fn is_bytes(ty: &Type) -> bool {
    matches!(ty, Type::List(l) if l.ty() == Type::U8)
}

fn is_integer(ty: &Type) -> bool {
    matches!(
        ty,
        Type::U8 | Type::S8 | Type::U16 | Type::S16 | Type::U32 | Type::S32 | Type::U64 | Type::S64
    )
}
