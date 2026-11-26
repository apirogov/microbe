//! Several microbes as one pipeline, with live pipes between them.
//!
//! A pipeline used to mean running one microbe to completion, capturing its output into a
//! bounded buffer, and handing the bytes to the next as `Stdin::Bytes`. Two things were wrong
//! with that and only one of them was about memory. The intermediate result sat whole in the
//! host -- so composing a microbe built to stream more than it can allocate was impossible --
//! and it sat behind the run's **output ceiling**, so a long pipeline truncated silently at
//! whatever `--output` happened to allow.
//!
//! **What was missing was not streams but concurrency.** The ends existed; what did not was two
//! guests running at the same time. A live pipe between runs that execute one after the other
//! deadlocks the moment its buffer fills: the producer blocks on a write nobody is reading, and
//! the reader has not been started. So a pipeline is not a loop over runs -- it is one `join`
//! over all of them.
//!
//! ## The wall clock belongs to the pipeline
//!
//! A stage blocked on its producer is not a stage spinning, and charging it wall-clock time for
//! waiting would let a slow first stage kill a perfectly well-behaved second one. So the wall
//! budget here bounds **the pipeline**, taken from the longest stage's, and the per-stage
//! timeout is not applied.
//!
//! Nothing else moves. Fuel is per stage and a blocked guest burns none of it. Memory is per
//! stage because each has its own store. The epoch deadline is per stage and still bounds a
//! guest that spins, which is the thing a wall clock was protecting against in the first place.
//! Each stage is granted, audited and refused exactly as it would be on its own.
//!
//! ## This is the road through code, and the only other one is the shell
//!
//! There is no `microbe pipeline` command and there will not be one. A terminal composes
//! microbes the way it composes anything else -- `microbe run a.wasm | microbe run b.wasm` --
//! and that gives each stage an invocation of its own to spell its own grant in. One command
//! over several stages would instead have to say which grant belongs to which stage inside an
//! argument list. What this call adds over the shell is one process and one shared accounting,
//! which is something a caller asks for in code or not at all.

use wasmtime::Result;
use wasmtime::error::bail;

use crate::compute::Entry;
use crate::engine::Runtime;
use crate::image::Image;
use crate::process::{ProcessOutcome, ProcessRequest, Stdin, Stdout};

/// One microbe in a pipeline: which image, which function, under which authority.
///
/// The `stdin` of every stage but the first and the `stdout` of every stage but the last are
/// replaced with the pipe ends, because those are the pipeline's to decide. What each stage
/// says about its own stderr, its grant, its budgets and its files is left alone.
pub struct Stage {
    pub image: Image,
    pub entry: Entry,
    pub run: ProcessRequest,
}

impl Stage {
    pub fn new(image: Image, entry: Entry, run: ProcessRequest) -> Self {
        Self { image, entry, run }
    }
}

impl Runtime {
    /// Runs every stage at once, each one's output the next one's input.
    ///
    /// The outcomes come back in the order the stages were given, whatever order they finished
    /// in. A stage that fails does not stop the others: its pipe end closes, the next stage
    /// reads end-of-input, and every stage reports its own exit -- which is what a shell
    /// pipeline does, and what lets a reader see *which* stage went wrong rather than only
    /// that something did.
    pub async fn run_pipeline(&self, mut stages: Vec<Stage>) -> Result<Vec<ProcessOutcome>> {
        match stages.len() {
            0 => bail!("a pipeline needs at least one stage"),
            // Not a special case so much as the absence of one: with no pipe to build, this is
            // an ordinary run, and routing it through the same call keeps it that way.
            1 => {
                let only = stages.remove(0);
                return Ok(vec![self.run_projected(&only.image, &only.entry, only.run).await?]);
            }
            _ => {}
        }

        for i in 0..stages.len() - 1 {
            let (write, read) = crate::live::pipe();
            stages[i].run.stdout = Stdout::Pipe(write);
            stages[i + 1].run.stdin = Stdin::Pipe(read);
        }

        // One budget for the whole thing, for the reason in this module's docs: waiting on a
        // producer is not running.
        let wall = stages.iter().map(|s| s.run.limits.wall).max().unwrap_or_default();
        let grace = wall + std::time::Duration::from_secs(1);

        let running = stages.into_iter().map(|stage| {
            let Stage { image, entry, mut run } = stage;
            // Each stage keeps its epoch, which bounds a guest that spins. What it loses is the
            // outer timeout, which cannot tell spinning from waiting.
            run.limits.wall = wall;
            async move { self.run_projected(&image, &entry, run).await }
        });

        match tokio::time::timeout(grace, futures::future::join_all(running)).await {
            Ok(outcomes) => outcomes.into_iter().collect(),
            Err(_elapsed) => {
                bail!("the pipeline ran past its wall-clock budget of {wall:?}")
            }
        }
    }
}
