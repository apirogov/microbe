//! What a compute call costs, and where it goes.
//!
//! Four configurations over one component, so each difference isolates one decision:
//!
//! * **A** -- the library's public `Runtime::call`: dynamic values, a fresh instance per call,
//!   fuel and limits set up each time. What a caller gets today.
//! * **B** -- typed `bindgen!` bindings, fresh instance per call, no bookkeeping. B against A is
//!   the price of our own per-call setup.
//! * **C** -- typed, one instance reused. C against B is the price of instantiation.
//! * **D** -- dynamic values, one instance reused. D against C is the price of going through
//!   `Val` instead of lowering a Rust type straight into the canonical ABI -- the number that
//!   decides whether a serde-shaped caller API costs anything worth caring about.
//!
//! The input is deliberately tiny (the guest burns ~2300 instructions), so what is being measured
//! is boundary overhead rather than the guest's own work. A microbe doing real work amortises all
//! of this; one called in a tight loop does not.

use std::time::{Duration, Instant};

use microbe::{ComputeRequest, Entry, Limits, Pool, Runtime};
use wasmtime::Store;
use wasmtime::component::{Linker, Val};

wasmtime::component::bindgen!({
    path: "../../fixtures/wordcount/wit",
    world: "wordcount",
});

const INPUT: &str = "one two three";
const WARMUP: usize = 100;
const ITERS: usize = 2000;

fn main() -> wasmtime::Result<()> {
    let pooled = std::env::args().any(|a| a == "--pool");
    let runtime = Runtime::builder().pool(pooled.then(Pool::default)).build()?;
    println!("allocator  {}\n", if pooled { "pooling" } else { "on-demand (default)" });
    let image = runtime.load_file(microbe_fixtures::fixture("wordcount"))?;
    let component = image.component().clone();
    let engine = runtime.engine().clone();

    let entry = Entry::new(Some("microbe-fixture:wordcount/counter"), "count");
    let signature = runtime.signature(&image, &entry)?;
    println!("component  {}", signature.render("count"));
    println!("input      {INPUT:?} ({} bytes)\n", INPUT.len());

    // The component imports nothing, so a bare `()` store suffices: no WASI, no context.
    let linker: Linker<()> = Linker::new(&engine);
    let pre = linker.instantiate_pre(&component)?;
    let typed_pre = WordcountPre::new(pre.clone())?;

    let reactor = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;

    let a = measure(|| {
        let out = reactor
            .block_on(runtime.call(
                &image,
                ComputeRequest {
                    entry: entry.clone(),
                    args: vec![Val::String(INPUT.into())],
                    limits: Limits::default(),
                },
            ))
            .expect("call");
        std::hint::black_box(out.results.len());
    });

    // A store built by hand is misconfigured three ways at once: the engine meters fuel, so it
    // starts with none; its epoch deadline is already expired; and the deadline is relative to
    // the current epoch, so a `u64::MAX` "never" wraps around into "already". All three trap on
    // the first call. Strong argument for the library owning store construction rather than
    // handing a caller the bare `Engine`.
    let b = measure(|| {
        let mut store = Store::new(&engine, ());
        store.set_fuel(u64::MAX).expect("fuel");
        store.set_epoch_deadline(1 << 40);
        let bindings = typed_pre.instantiate(&mut store).expect("instantiate");
        let stats = bindings
            .microbe_fixture_wordcount_counter()
            .call_count(&mut store, INPUT)
            .expect("call");
        std::hint::black_box(stats.is_ok());
    });

    let mut store = Store::new(&engine, ());
    store.set_fuel(u64::MAX)?;
    store.set_epoch_deadline(1 << 40);
    let bindings = typed_pre.instantiate(&mut store)?;
    let c = measure(|| {
        let stats = bindings
            .microbe_fixture_wordcount_counter()
            .call_count(&mut store, INPUT)
            .expect("call");
        std::hint::black_box(stats.is_ok());
    });

    let mut store = Store::new(&engine, ());
    store.set_fuel(u64::MAX)?;
    store.set_epoch_deadline(1 << 40);
    let instance = pre.instantiate(&mut store)?;
    let iface = instance
        .get_export_index(&mut store, None, "microbe-fixture:wordcount/counter@0.1.0")
        .expect("interface");
    let index = instance.get_export_index(&mut store, Some(&iface), "count").expect("function");
    let func = instance.get_func(&mut store, index).expect("func");
    let d = measure(|| {
        let mut results = [Val::Bool(false)];
        func.call(&mut store, &[Val::String(INPUT.into())], &mut results).expect("call");
        std::hint::black_box(&results);
    });

    report("A  public Runtime::call (dynamic, fresh instance, limits)", a);
    report("B  typed bindgen        (fresh instance, no bookkeeping) ", b);
    report("C  typed bindgen        (instance reused)                ", c);
    report("D  dynamic Val          (instance reused)                ", d);
    println!();
    println!("per-call setup   A - B = {:>9.0} ns", nanos(a) - nanos(b));
    println!("instantiation    B - C = {:>9.0} ns", nanos(b) - nanos(c));
    println!(
        "dynamic vs typed D - C = {:>9.0} ns  ({:.2}x)",
        nanos(d) - nanos(c),
        nanos(d) / nanos(c)
    );
    Ok(())
}

fn measure(mut op: impl FnMut()) -> (Duration, Duration) {
    for _ in 0..WARMUP {
        op();
    }
    let mut best = Duration::MAX;
    let start = Instant::now();
    for _ in 0..ITERS {
        let one = Instant::now();
        op();
        best = best.min(one.elapsed());
    }
    (start.elapsed() / ITERS as u32, best)
}

fn nanos((mean, _): (Duration, Duration)) -> f64 {
    mean.as_nanos() as f64
}

fn report(label: &str, (mean, best): (Duration, Duration)) {
    println!("{label}  mean {:>9.0} ns   best {:>9.0} ns", mean.as_nanos(), best.as_nanos());
}
