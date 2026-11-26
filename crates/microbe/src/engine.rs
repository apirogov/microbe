//! The compilation engine and the clock that bounds runs.
//!
//! A [`Runtime`] is built once and shared: it owns the wasmtime `Engine` (and so the compiled
//! code cache) plus one epoch ticker thread. Runs are cheap against it.
//!
//! Wall-clock bounds need a tick source. Wasmtime's epoch interruption is the only mechanism
//! that can preempt a guest spinning in a loop that never yields, so a background thread
//! advances the engine's epoch on a fixed interval and every store gets a deadline in ticks.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use wasmtime::Result;
use wasmtime::error::Context as _;
use wasmtime::{Config, Engine};

use crate::image::Image;

/// The default epoch tick. Fine enough that a 5 ms budget is meaningful, coarse enough that the
/// ticker thread costs nothing measurable.
const DEFAULT_TICK: Duration = Duration::from_millis(5);

/// Stack left over, above the guest's ceiling, for the host code that runs on the same fiber.
///
/// **This is a host-safety constant, not a tuning knob.** A run executes on an async fiber whose
/// stack is `max_wasm_stack + this`; host calls the guest makes -- every WASI implementation,
/// every `introspect` answer -- run on that same stack *after* the guest has used its share.
/// Leave too little and the fiber overflows, which is not a trap the guest gets to see: wasmtime
/// **aborts the process**. Measured: a 2 MiB guest ceiling with wasmtime's default 2 MiB fiber
/// killed the test binary with SIGABRT.
///
/// wasmtime validates only `max_wasm_stack <= async_stack_size`, so the value that kills the host
/// passes its check. Deriving the fiber from the ceiling instead of letting them be set
/// independently is what makes [`RuntimeBuilder::stack`] total: 1.5 MiB is the headroom
/// wasmtime's own defaults leave (a 2 MiB fiber under a 512 KiB ceiling), kept at every ceiling
/// rather than only at the default one.
pub const HOST_STACK_HEADROOM: usize = 3 << 19;

/// Builds a [`Runtime`]. The defaults are the sandbox-first ones: async support on, epochs on,
/// fuel metering on, floating point canonicalized.
pub struct RuntimeBuilder {
    registry: crate::capability::Registry,
    tick: Duration,
    fuel_metering: bool,
    deterministic_floats: bool,
    stack: usize,
    pool: Option<Pool>,
}

/// Sizing for the pooling allocator: how many instances may be live at once, and the largest
/// linear memory any one of them may claim.
#[derive(Debug, Clone, Copy)]
pub struct Pool {
    pub instances: u32,
    pub max_memory: usize,
}

impl Default for Pool {
    fn default() -> Self {
        Self { instances: 64, max_memory: 256 << 20 }
    }
}

impl Default for RuntimeBuilder {
    fn default() -> Self {
        Self {
            registry: crate::capability::Registry::default(),
            tick: DEFAULT_TICK,
            fuel_metering: true,
            deterministic_floats: true,
            stack: 512 << 10,
            pool: None,
        }
    }
}

impl RuntimeBuilder {
    /// Adds a capability to what this host brokers, or replaces a built-in of the same name.
    ///
    /// **From here it is indistinguishable from a built-in**: the same check, the same audit
    /// line, the same `--grant` spelling, the same build-time check against an image's imports.
    /// There is one check and a capability cannot opt out of it, so an embedder cannot arrive
    /// at a weaker one than the host's own.
    pub fn with_capability(mut self, cap: impl crate::capability::Capability) -> Self {
        self.registry = std::mem::take(&mut self.registry).with(cap);
        self
    }

    /// Replaces the whole catalogue -- for a host that brokers nothing it did not choose.
    pub fn registry(mut self, registry: crate::capability::Registry) -> Self {
        self.registry = registry;
        self
    }

    /// How often the epoch advances. Shorter is more precise and wakes a thread more often.
    pub fn tick(mut self, tick: Duration) -> Self {
        self.tick = tick;
        self
    }

    /// Instruction metering. Required for [`crate::Limits::fuel`], and the only *deterministic*
    /// bound available -- a fuel-limited run stops at the same instruction every time, where an
    /// epoch-limited one stops wherever the clock caught it. Costs a counter per block.
    pub fn fuel_metering(mut self, enabled: bool) -> Self {
        self.fuel_metering = enabled;
        self
    }

    /// NaN canonicalization. Without it, float results can differ between hosts, which would
    /// break the compute flavor's promise that a rerun is bit-identical. Costs float throughput.
    pub fn deterministic_floats(mut self, enabled: bool) -> Self {
        self.deterministic_floats = enabled;
        self
    }

    /// The native stack a guest may use, in bytes. Exceeding it traps.
    ///
    /// **Engine-wide and not per run**, because wasmtime's `max_wasm_stack` is engine
    /// configuration: every run on a runtime is held to the same depth. A per-run stack ceiling
    /// would need a runtime per depth.
    ///
    /// Any value is safe to pass. That is not free -- see [`HOST_STACK_HEADROOM`].
    pub fn stack(mut self, bytes: usize) -> Self {
        self.stack = bytes;
        self
    }

    /// Pre-reserve instance slots so a fresh instance costs a page remap rather than an mmap.
    ///
    /// This is the lever that makes "throw the instance away after every call" affordable, which
    /// is what keeps a guest from carrying state between calls in its own heap.
    pub fn pool(mut self, pool: Option<Pool>) -> Self {
        self.pool = pool;
        self
    }

    pub fn build(self) -> Result<Runtime> {
        let mut config = Config::new();
        // As of wasmtime 48 async support is no longer an engine-wide mode -- `async_support`
        // is a deprecated no-op and sync and async calls coexist -- so there is nothing to
        // choose here.
        config
            .epoch_interruption(true)
            .consume_fuel(self.fuel_metering)
            .cranelift_nan_canonicalization(self.deterministic_floats)
            .wasm_component_model(true)
            // One call occupies one host thread and therefore at most one core. Whether the
            // threads proposal is on by default depends on which cargo features resolved, and a
            // sandbox should state its posture rather than inherit one.
            .wasm_threads(false)
            .max_wasm_stack(self.stack)
            // Derived, never set beside it: see `HOST_STACK_HEADROOM`.
            .async_stack_size(self.stack.saturating_add(HOST_STACK_HEADROOM));

        if let Some(pool) = self.pool {
            let mut pooling = wasmtime::PoolingAllocationConfig::default();
            pooling
                .total_component_instances(pool.instances)
                .total_core_instances(pool.instances * 4)
                .total_memories(pool.instances * 4)
                .total_tables(pool.instances * 4)
                .max_memory_size(pool.max_memory);
            config.allocation_strategy(wasmtime::InstanceAllocationStrategy::Pooling(pooling));
        }

        let engine = Engine::new(&config).context("configuring the wasmtime engine")?;
        let ticker = Ticker::spawn(engine.clone(), self.tick);
        Ok(Runtime {
            registry: Arc::new(self.registry),
            engine,
            ticker: Arc::new(ticker),
            tick: self.tick,
            fuel_metering: self.fuel_metering,
        })
    }
}

/// A host that can load and run microbe images.
#[derive(Clone)]
pub struct Runtime {
    /// What this host brokers. **A property of the host, not of a run**: a microbe no more
    /// chooses its incubator's capabilities than a process chooses its kernel's calls, and
    /// `microbe capabilities` is a question about this and nothing else.
    registry: Arc<crate::capability::Registry>,
    engine: Engine,
    #[allow(dead_code)] // held so the ticker thread lives exactly as long as the runtime
    ticker: Arc<Ticker>,
    tick: Duration,
    fuel_metering: bool,
}

impl Runtime {
    pub fn new() -> Result<Self> {
        RuntimeBuilder::default().build()
    }

    pub fn builder() -> RuntimeBuilder {
        RuntimeBuilder::default()
    }

    /// What this host brokers, which every check, audit line and grant spelling is asked of.
    pub fn registry(&self) -> &crate::capability::Registry {
        &self.registry
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub(crate) fn fuel_metering(&self) -> bool {
        self.fuel_metering
    }

    /// Compiles an image from component bytes.
    pub fn load(&self, bytes: &[u8]) -> Result<Image> {
        Image::new(&self.engine, bytes)
    }

    /// Compiles an image from a file.
    pub fn load_file(&self, path: impl AsRef<std::path::Path>) -> Result<Image> {
        let path = path.as_ref();
        let bytes =
            std::fs::read(path).with_context(|| format!("reading image {}", path.display()))?;
        self.load(&bytes)
    }

    /// A wall-clock budget expressed in epoch ticks, rounded up so a budget is never zero.
    pub(crate) fn deadline_ticks(&self, wall: Duration) -> u64 {
        let ticks = wall.as_nanos().div_ceil(self.tick.as_nanos().max(1));
        u64::try_from(ticks).unwrap_or(u64::MAX).max(1)
    }
}

/// Advances an engine's epoch until dropped.
struct Ticker {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl Ticker {
    fn spawn(engine: Engine, tick: Duration) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let handle = std::thread::Builder::new()
            .name("microbe-epoch".into())
            .spawn(move || {
                while !flag.load(Ordering::Relaxed) {
                    std::thread::sleep(tick);
                    engine.increment_epoch();
                }
            })
            .expect("spawning the epoch ticker");
        Self { stop, handle: Some(handle) }
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **Every stack size builds, and every one leaves the host its room.** The fiber is derived
    /// from the guest ceiling rather than configured beside it, so there is no pair of settings
    /// an embedder can choose that passes wasmtime's check and then aborts the process.
    #[test]
    fn a_stack_ceiling_always_leaves_the_host_room_above_it() {
        for bytes in [4 << 10, 512 << 10, 2 << 20, 64 << 20] {
            let rt = Runtime::builder().stack(bytes).build();
            let rt = rt.unwrap_or_else(|e| panic!("a {bytes}-byte stack was refused: {e}"));
            let engine = rt.engine();
            assert_eq!(engine.get_max_wasm_stack(), bytes);
            assert_eq!(
                engine.get_async_stack_size() - engine.get_max_wasm_stack(),
                HOST_STACK_HEADROOM,
                "the headroom has to hold at every ceiling, not only the default one"
            );
        }
    }
}
