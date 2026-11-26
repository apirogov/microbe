//! Driving an entry point through its projection.
//!
//! This is what `microbe run` does, and it is the only thing it does. One typed function is
//! resolved ([`crate::entry`]), its signature decides how the host presents it
//! ([`crate::shape`]), and that presentation is carried out here: arguments built from the run's
//! input, the answer written to the run's output, a status taken from whatever the signature can
//! say about failure.
//!
//! There is no flavor and no rung. A command and a filter are two rows of one table, reached by
//! the same resolution and run by the same call, and the difference between them is which
//! parameters their signatures declare.
//!
//! **The grant still decides.** The input a projection feeds a parameter from is the input the
//! `stdio` capability granted, and where it was withheld there is none -- the parameter gets the
//! empty state, which is the same thing a program sees from `wasi:cli/stdin` when it is
//! withheld. A projection is a presentation, never an authority.

use std::io::Read as _;

use wasmtime::Result;
use wasmtime::component::{Func, Val};
use wasmtime::error::{Context as _, bail};

use crate::compute::{self, Entry};
use crate::ctx::Ctx;
use crate::engine::Runtime;
use crate::image::Image;
use crate::limits::RunLimiter;
use crate::pipe::CappedPipe;
use crate::process::{
    self, Destination, Exit, Prepared, ProcessOutcome, ProcessRequest, Source, Started, Stdin,
};
use crate::shape::{Dialect, Failure, Feed};

impl Runtime {
    /// Runs an entry point the way its signature says to.
    ///
    /// The projection is read off the signature here rather than taken from the caller, so the
    /// presentation and the streams it takes over cannot disagree: `req.taken` is set from it.
    /// An entry whose signature matches no shape is refused, with the suggestion that names the
    /// thing that *can* run it.
    pub async fn run_projected(
        &self,
        image: &Image,
        entry: &Entry,
        mut req: ProcessRequest,
    ) -> Result<ProcessOutcome> {
        let signature = self.signature(image, entry)?;
        let Some(projection) = crate::shape::project(&signature) else {
            bail!(
                "`{entry}` is `{}`, which has no shape a byte stream can be fitted to. Call it \
                 by name with `microbe call`, where the arguments are given and the results read \
                 as values.",
                signature.render(&entry.to_string())
            )
        };
        req.taken = projection.taken();

        let Prepared { mut builder, audit, streams, keep: _keep, decls } =
            process::prepare(self, &req)?;
        let (out_pipe, err_pipe) = match &streams {
            Some(ends) => (ends.out_pipe().cloned(), ends.err_pipe().cloned()),
            None => (None, None),
        };

        // Read before the guest exists: a materialising shape consumes the whole input, and the
        // instance was denied its own view of it so nothing is taken twice. Where `stdio` was
        // withheld there is no input at all.
        let fed = match (&streams, projection.feed) {
            (Some(_), Feed::Text | Feed::Bytes | Feed::Json) => drain(&req.stdin).await?,
            _ => Vec::new(),
        };

        // **Decoded before anything is instantiated.** Input that does not fit the signature is
        // the caller getting the invocation wrong, not the image failing to run, and reporting
        // it as a stopped run would give it an exit status among the ceilings. Only the
        // streaming shape has to wait, because its arguments are handles in a store.
        let decoded = decode(projection.feed, &signature, entry, fed)?;

        let policy = req.policy.clone();
        let tree = crate::tree::Tree::rooted(
            decls,
            req.policy.grant(),
            &req.limits,
            &image.digest_hex(),
            req.manifest.as_ref(),
        )?;
        let limiter = RunLimiter::new(req.limits.clone(), tree);
        let mut ctx = Ctx::new(builder.build(), policy, limiter, image.digest_hex());
        ctx.audit = audit;
        ctx.offering(self, &req);

        let linker = process::linker(self)?;
        let mut store = process::store(self, ctx, &req.limits)?;

        // The epoch bounds a spinning guest; the outer timeout bounds one blocked in a host
        // call, where the epoch never gets a chance to fire. Both are needed.
        let grace = req.limits.wall + std::time::Duration::from_secs(1);
        let mut results = vec![Val::Bool(false); signature.results.len()];
        let call = async {
            // Instantiation, resolution and argument building are all the host failing to drive
            // the image rather than the guest going wrong, so they are `No`: nothing has run.
            let instance = linker
                .instantiate_async(&mut store, image.component())
                .await
                .map_err(Started::No)?;
            let func = compute::resolve(self, image, &mut store, &instance, entry)
                .map_err(|e| Started::No(wasmtime::Error::msg(format!("{e:#}"))))?;
            let args = match projection.feed {
                Feed::Streams => {
                    handles(&mut store, &func, streams.as_ref()).map_err(Started::No)?
                }
                _ => decoded,
            };
            func.call_async(&mut store, &args, &mut results).await.map_err(Started::Yes)
        };
        let result = tokio::time::timeout(grace, call).await;

        let fuel_used = process::fuel_used(self, &mut store, &req.limits);
        let mut ctx = store.into_data();
        ctx.settle(fuel_used, true);
        let ctx = ctx;
        let exit = match result {
            Err(_elapsed) => Exit::Timeout,
            Ok(Err(started)) => process::classify(started, &ctx),
            // The call returned, so what it *returned* decides the status -- which is the only
            // place a typed function can say it failed.
            Ok(Ok(())) => answer(projection, &results, streams.as_ref()).await?,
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

/// Everything the run's input has, for a shape that takes it whole.
///
/// Async because one source is a live pipe from another run, and reading it to its end means
/// waiting on a producer that is running right now -- on the same reactor, so blocking here
/// would stop the thing being waited for.
async fn drain(stdin: &Stdin) -> Result<Vec<u8>> {
    match stdin {
        Stdin::Empty => Ok(Vec::new()),
        Stdin::Bytes(bytes) => Ok(bytes.clone()),
        Stdin::Inherit => {
            let mut buf = Vec::new();
            std::io::stdin().read_to_end(&mut buf).context("reading this run's input")?;
            Ok(buf)
        }
        Stdin::Pipe(end) => {
            use tokio::io::AsyncReadExt as _;
            // Taken already: the end is gone, and what a consumer sees then is what it would
            // see from a producer that finished -- nothing.
            let Some(mut reader) = end.take() else { return Ok(Vec::new()) };
            let mut buf = Vec::new();
            reader.read_to_end(&mut buf).await.context("reading the pipe from the previous run")?;
            Ok(buf)
        }
    }
}

/// The call's value arguments, decoded from the run's input the way the shape says.
///
/// Everything but the streaming shape, whose arguments are handles and need a store.
fn decode(
    feed: Feed,
    signature: &crate::value::Signature,
    entry: &Entry,
    fed: Vec<u8>,
) -> Result<Vec<Val>> {
    Ok(match feed {
        Feed::Nothing | Feed::Streams => Vec::new(),
        Feed::Text => vec![Val::String(
            String::from_utf8(fed)
                .context("this entry takes a `string`, so its input must be UTF-8")?,
        )],
        Feed::Bytes => vec![Val::List(fed.into_iter().map(Val::U8).collect())],
        Feed::Json => {
            // **Empty is not an empty document.** A `string` parameter can be fed nothing --
            // `""` is a value -- but no JSON text is, so there is nothing to decode and
            // nothing to default to. Treating it as `{}` would invent a document nobody sent
            // and then blame the function for the parameters it is missing.
            if fed.is_empty() {
                bail!(
                    "`{entry}` takes {}, and nothing arrived on stdin. Pipe a JSON object keyed \
                     by parameter name -- or a positional array -- or name the arguments with \
                     `microbe call`.",
                    named(&signature.params)
                )
            }
            let document: serde_json::Value = serde_json::from_slice(&fed).with_context(|| {
                format!("`{entry}` takes its parameters as one JSON document on stdin")
            })?;
            crate::value::args_from_json(signature, &document)?
        }
    })
}

/// The three handles a streaming shape is called with, pushed into the store it will run in.
fn handles(
    store: &mut wasmtime::Store<Ctx>,
    func: &Func,
    ends: Option<&crate::capability::Ends>,
) -> Result<Vec<Val>> {
    handles_match(store, func)?;
    // Where `stdio` was withheld there are no ends, and the handles carry nothing: input
    // already at its end, output accepted and dropped. That is the empty state a program gets,
    // said in the only vocabulary a signature of three handles has.
    let (input, out, err) = match ends {
        Some(ends) => (ends.input.p2_stream(), ends.out.p2_stream(), ends.err.p2_stream()),
        None => (
            Source::Empty.p2_stream(),
            Destination::Sink.p2_stream(),
            Destination::Sink.p2_stream(),
        ),
    };
    Ok(vec![push_in(store, input)?, push_out(store, out)?, push_out(store, err)?])
}

/// That the three handles really are stdin, stdout and stderr, in that order.
///
/// The shape was settled from an un-instantiated component type, where a handle is an index into
/// that component and cannot be compared with anything. Here the function is instantiated and
/// each parameter has resolved to the host type behind it, so the order can be held to. Getting
/// it wrong would otherwise mean a guest reading from the stream its output goes to.
fn handles_match(store: &mut wasmtime::Store<Ctx>, func: &Func) -> Result<()> {
    use wasmtime::component::{ResourceType, Type};
    let input = ResourceType::host::<wasmtime_wasi::p2::DynInputStream>();
    let output = ResourceType::host::<wasmtime_wasi::p2::DynOutputStream>();
    let wanted = [("stdin", &input), ("stdout", &output), ("stderr", &output)];
    for ((name, ty), (_, got)) in wanted.iter().zip(func.ty(&*store).params()) {
        if !matches!(&got, Type::Own(r) if r == *ty) {
            bail!(
                "this entry takes three handles, so it is driven as a filter -- but its {name} \
                 parameter is {}, not the stream it would have to be. The order is stdin, \
                 stdout, stderr.",
                crate::value::render_type(&got)
            );
        }
    }
    Ok(())
}

fn push_in(
    store: &mut wasmtime::Store<Ctx>,
    stream: wasmtime_wasi::p2::DynInputStream,
) -> Result<Val> {
    use wasmtime_wasi::WasiView as _;
    let handle = store.data_mut().ctx().table.push(stream)?;
    Ok(Val::Resource(handle.try_into_resource_any(store)?))
}

fn push_out(
    store: &mut wasmtime::Store<Ctx>,
    stream: wasmtime_wasi::p2::DynOutputStream,
) -> Result<Val> {
    use wasmtime_wasi::WasiView as _;
    let handle = store.data_mut().ctx().table.push(stream)?;
    Ok(Val::Resource(handle.try_into_resource_any(store)?))
}

/// What the call returned, written where it goes, rendered as a status.
async fn answer(
    projection: crate::shape::Projection,
    results: &[Val],
    ends: Option<&crate::capability::Ends>,
) -> Result<Exit> {
    let (emit, dialect) = (projection.emit, projection.dialect());
    // Where `stdio` was withheld there is nowhere to write, and a result is simply not seen --
    // the same thing that happens to a denied program's output.
    let (out, err) = match ends {
        Some(ends) => (&ends.out, &ends.err),
        None => (&Destination::Sink, &Destination::Sink),
    };

    let Some(failure) = emit.failure else {
        if emit.payload
            && let Some(value) = results.first()
        {
            out.emit(&rendered(value, dialect)?).await?;
        }
        return Ok(Exit::Ok);
    };

    let Some(Val::Result(outcome)) = results.first() else {
        bail!("this entry declares a `result` but returned {results:?}")
    };
    match outcome {
        Ok(payload) => {
            if let Some(value) = payload {
                out.emit(&rendered(value, dialect)?).await?;
            }
            Ok(Exit::Ok)
        }
        Err(payload) => Ok(match (failure, payload) {
            // Zero is what `ok` says, so `err(0)` is a failure that named no code.
            (Failure::Status, Some(value)) => match status(value) {
                0 => Exit::Failed,
                code => Exit::Code(code),
            },
            (Failure::Status, None) => Exit::Failed,
            (Failure::Message, Some(value)) => {
                let text = rendered(value, dialect)?;
                // A diagnostic is a line, so it ends like one. JSON already terminates itself.
                let ends_the_line = text.last() == Some(&b'\n');
                err.emit(&text).await?;
                if !ends_the_line {
                    err.emit(b"\n").await?;
                }
                Exit::Failed
            }
            (Failure::Message, None) => Exit::Failed,
        }),
    }
}

/// The parameters an entry takes, as a refusal has to name them.
fn named(params: &[(String, wasmtime::component::Type)]) -> String {
    match params {
        [] => "no parameters".into(),
        [(one, _)] => format!("one parameter, `{one}`"),
        many => format!(
            "{} parameters -- {}",
            many.len(),
            many.iter().map(|(n, _)| format!("`{n}`")).collect::<Vec<_>>().join(", ")
        ),
    }
}

/// A returned value as the bytes to write out, in the dialect the call was made in.
///
/// Text and bytes go out as they are -- a microbe that produced a string produced those bytes,
/// not a quoted spelling of them. Anything structured is WAVE, the spelling WIT itself uses,
/// unless the caller sent JSON, in which case it gets JSON back.
fn rendered(value: &Val, dialect: Dialect) -> Result<Vec<u8>> {
    if dialect == Dialect::Json {
        let mut bytes = serde_json::to_vec(&crate::value::to_json(value)?)
            .map_err(|e| wasmtime::Error::msg(format!("encoding the result as JSON: {e}")))?;
        bytes.push(b'\n');
        return Ok(bytes);
    }
    match value {
        Val::String(text) => Ok(text.clone().into_bytes()),
        Val::List(items) => match items.iter().map(byte).collect::<Option<Vec<u8>>>() {
            Some(bytes) => Ok(bytes),
            None => Ok(crate::value::to_wave(value)?.into_bytes()),
        },
        other => Ok(crate::value::to_wave(other)?.into_bytes()),
    }
}

fn byte(value: &Val) -> Option<u8> {
    match value {
        Val::U8(b) => Some(*b),
        _ => None,
    }
}

/// An integer error payload as an exit status.
fn status(value: &Val) -> i32 {
    match value {
        Val::U8(n) => i32::from(*n),
        Val::S8(n) => i32::from(*n),
        Val::U16(n) => i32::from(*n),
        Val::S16(n) => i32::from(*n),
        Val::U32(n) => *n as i32,
        Val::S32(n) => *n,
        Val::U64(n) => *n as i32,
        Val::S64(n) => *n as i32,
        // `Failure::Status` is only chosen for an integer payload, so this cannot be reached
        // from a real signature; failing rather than succeeding is the safe reading.
        _ => 1,
    }
}
