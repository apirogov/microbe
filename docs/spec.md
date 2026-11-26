# microbe -- a capability-brokered WASM sandbox for non-web executables

The architecture reference: how the model in `docs/model/` is realized, and the platform facts
that realization rests on. The model is the authority on *what* the system is; this document is
only the *how*, and where the two disagree the model wins.

## 1. What this is

A Rust framework that turns a WebAssembly component into a runnable, auditable unit -- a
*microbe image* -- and runs it under a host that brokers every piece of authority the guest
can reach.

**There is only one kind of microbe.** An image *offers* entry points and *asks for* authority,
both read from the binary, and everything else is an upgrade the host adds on top:

- A microbe that asks for nothing is a sandboxed typed function: input in, typed result out,
  nothing else reachable -- no clock, no random, no files, no sockets. Checked, not promised,
  which is what makes a rerun reproducible.
- Grant it streams, arguments and an exit status and the same image behaves like a unix tool.
  Whether that is even meaningful is a property of one entry point -- a `wasi:cli/run` export --
  not a category the image belongs to: a recognised filter signature earns the same treatment,
  and anything else typed is driven with JSON derived from its declared types (section 11).
- Grant it a store and it can remember things between calls. Without one it cannot: heap
  persistence is never a contract, so a microbe that must remember asks for the capability and its
  memory becomes something the host can see (section 9a).

Filesystem and network are deliberately out of scope here (separate design round, section 14),
but the brokering mechanism they will use is defined in section 9 and proven at M4 with two
harmless capabilities.

## 1a. What it has to do, and what it is held to

Six requirements. They are what the design is for, and every mechanism below answers to one of
them:

1. Run code of unknown provenance with enumerable, verifiable authority.
2. Run the *same* artifact under different authority without rebuilding it.
3. Produce reproducible results wherever the conditions for determinism hold.
4. Answer, after any run, what was asked, what was granted, who spent what, which implementation
   answered, and how it ended -- across the whole tree.
5. Bound every run so that no microbe can exhaust the host, including by delegating.
6. Cost little enough per run that isolation is not a thing one is tempted to skip.

The last is not a performance note. An expensive isolation boundary gets reused, and a reused
boundary is not one.

And eleven principles, which decide the arguments the requirements do not:

1. **Verify, do not trust, declarations.** A property derived from the image beats one asserted
   about it.
2. **Prefer the property that cannot be violated to the one that is checked, and the checked one
   to the reviewed one.** Everything that moved up that ordering did so by changing the design
   rather than by adding a check.
3. **The author declares the maximum; the operator decides the actual.** Neither alone determines
   what runs.
4. **Deny by default, bound by default** -- one rule: the narrowest grant that lets the thing
   run.
5. **Make refusal survivable.** Code that observes a denial can degrade; code that is killed
   cannot.
6. **Keep the catalogue minimal and let the layer above grow.** A new capability must be shown
   not to be constructible from the existing ones (section 8b).
7. **Fewer concepts.** A capability, a bound, a call, an edge. Anything that is not one of those
   should be shown not to be before it is added.
8. **Say what is unbounded.** An unstated limit is an unknown limit, not an absent one.
9. **A narrowing dimension the host cannot itself apply is not a narrowing dimension.** It is a
   request, and it should be named one. What a capability's narrowing constrains must therefore
   be visible as a parameter of its interface: a security-relevant input buried inside an opaque
   payload cannot be narrowed by anything but the implementation's own good manners.
10. **Declaration and invocation are separate vocabularies.** What the code may reach is the
    author's declaration; how the caller drives it is the caller's decision. Neither should be
    expressible in the other's terms.
11. **Move work down both axes when it stabilises.** A step that no longer needs judgement should
    become code, ideally code that reaches nothing; a grant that was broad because the
    requirement was unknown should narrow once it is known. Neither happens on its own, and a
    system where neither is happening is not maturing.

## 2. Verified platform baseline (checked 2026-09-09, not remembered)

| Fact | State |
| --- | --- |
| wasmtime | 48.0.1 (2026-08-24); majors ship monthly, 49.0.0-rc.1 already tagged |
| Component model + WASI 0.2 | The stable base. `wasmtime::component::*` is the host API |
| WASI 0.3 (async func, `stream<T>`, `future<T>`) | Spec released 2026-06-11; runtime support from wasmtime 43+, but `wasmtime_wasi::p3` is documented as "experimental, unstable and incomplete" in 48.0.1 |
| Rust target `wasm32-wasip2` | Tier 2, available in this rustup channel (1.96.0) but not yet installed |
| Rust target `wasm32-wasip3` | Tier 3, promotion to Tier 2 still an open compiler-team proposal; **absent from this channel's target list** (verified with `rustup target list`) |
| Guest build | `cargo build --target wasm32-wasip2` emits a component directly; `cargo-component` is being deprecated in favour of plain cargo + `wit-bindgen::generate!` |
| Error type | wasmtime 48 no longer uses `anyhow`: it has its own 99%-compatible `Error`, `Result` and `Context` trait, so `anyhow::Context` does not apply to a wasmtime result. The host uses `wasmtime::Result` throughout and enables wasmtime's `anyhow` feature so a downstream `anyhow` user still gets `?` for free |
| `Config::async_support` | a deprecated no-op in 48. Async and sync calls coexist on one engine, so there is no engine-wide async mode to choose |
| WASI version skew | Rust 1.96's std emits `@0.2.6` imports; wasmtime-wasi 48 provides `@0.2.12`. Only wasmtime's semver fallback bridges them, and it runs at instantiation |
| Numeric exit codes | the `wasi:cli/exit` interface Rust's std imports is `exit: func(status: result)` -- success or failure, no number. `exit-with-code: func(status-code: u8)` is `@since(version = 0.2.12)`, is offered unconditionally by the host, and has to be imported deliberately by the guest |
| WAVE | wasmtime's own `wave` feature provides `Val::from_wave`/`Val::to_wave` and re-exports a version-matched `wasm_wave`. No separate dependency, no version coupling |
| Import-free components | plain `cargo build --target wasm32-wasip2` on a `cdylib` whose wit-bindgen world has no imports produces a component that imports **nothing**, with no `wasm32-unknown-unknown` detour and no external encoder step |
| Local tooling | `wasmtime`, `wac` and `wkg` are absent here; `wasm-tools` 1.258 is installed as the independent oracle for checking the host's own parsing |

**Decision: build on WASI 0.2 / component model, design for a p3 migration.** p3 is the
future (native async, streams as first-class values) but neither the runtime side nor the Rust
target is shippable today. Consequences for the design: keep host-side I/O behind our own
traits so the p2 `InputStream`/`OutputStream` shapes are not baked into the public API, and
avoid inventing our own async plumbing that p3 will replace.

## 3. Vocabulary

- **image**: one `.wasm` component file carrying an embedded manifest. Identified by the
  sha256 of the file. The docker-image analogue.
- **entry point**: one exported function the host can call. A `wasi:cli/run` export is the one
  the host knows how to drive as a program; every other export is called by name and type.
- **manifest**: author-declared metadata inside the image -- name, version, entry
  point, the set of capabilities the code *may request*, default limits.
- **request**: a capability the image declares it wants. Fixed at build time.
- **grant**: a capability the operator hands to one run, with parameters (which dir, which
  host, which env var). Fixed at launch time.
- **effective authority**: `requests` intersected with `grants`. Anything requested but not
  granted is *refusable at the call boundary*, not a load failure.
- **broker**: the host-side implementation of a capability interface: policy check, audit
  record, then the real work.
- **trap**: WebAssembly's abrupt, unrecoverable stop -- the equivalent of an abort, not an
  exception. There is no catching one from inside the guest: execution ends immediately and
  control returns to the host with an error. Raised by the guest's own faults (an `unreachable`,
  an out-of-bounds access, a division by zero, stack exhaustion) and by the host's interventions
  (an exhausted budget, a host function returning an error). A Rust panic reaches it indirectly:
  the panic handler runs first -- which is what drags `wasi:cli/stderr` into the import list --
  and then aborts. Because a trap cannot be caught, it is the harsh end of any policy: `denied`
  lets a guest carry on, a trap does not.
- **fuel**: wasmtime's deterministic instruction budget. With metering enabled the compiler
  charges each operation against a counter on the store, and the guest traps when it reaches
  zero. Fuel counts *work*, not time -- 10 million fuel is not 10 milliseconds -- and the same
  program on the same input spends exactly the same fuel on every machine and every run, which is
  what makes it usable as a reproducibility check and a stable cost measure rather than only a
  limit. Counting costs a decrement per block, which is why it is an engine-wide setting.
- **epoch**: the wall-clock counterpart. A background thread advances the engine's epoch and the
  guest checks it at block boundaries, so it can stop a guest that fuel would not reach for a long
  time. Cheaper than fuel and non-deterministic: it stops wherever the clock caught it. Neither
  mechanism fires while a guest sits inside a host call, which is why a run also carries a
  host-side deadline.

## 4. The crux: one image, different capabilities

In the component model an import list is part of the binary and is resolved at
instantiation. So "run the same image with different capabilities" cannot mean "the binary
changes". It means:

> The image declares the *maximum* authority it can ask for. The launch declares what is
> actually granted. Requests that are not granted are answered with a typed refusal.

That is exactly an agent harness: the tool list is fixed by the build, the tool *policy* is
fixed by the launch, and a call can come back "denied" without killing the caller.

Four enforcement layers, each with a defined job:

- **L3, static verification at load.** Reflect the component's real imports via
  `Component::component_type().imports()` and assert they are a subset of
  `manifest.requests` + the inert set. An image that imports more than it declares
  is refused before instantiation. This is what makes the manifest trustworthy: it can lie
  upward (declare more than it uses) but never downward, so `microbe inspect` shows a real
  upper bound on authority.
- **L2, refusal at the call boundary.** Every microbe-owned capability function returns
  `result<T, error>` with a `denied` case. The broker checks policy first and returns `denied`
  with no side effect. This is the normal deny path: the guest can degrade gracefully.
- **L1, stub-and-trap.** A per-interface trapping stub, defined by name, is the enforcement for
  a `deny-mode = trap` policy. It is deliberately **not** applied as a blanket backstop:
  `Linker::define_unknown_imports_as_traps` matches import names exactly, so on a component built
  by current Rust it stubs `wasi:cli/stdin@0.2.6` before wasmtime's semver fallback can resolve it
  against the host's `@0.2.12`, and every WASI call traps. An import nobody wired therefore fails
  *instantiation* instead, which is the better default anyway: an image reaching for something
  this host does not know about is refused before it runs rather than while it runs.
Two words worth pinning down, because "ambient" is the wrong one. Nothing here is ambient
authority in the POSIX sense: every import was deliberately linked by the host, and one that was
not linked traps. The distinction that matters is narrower -- **instance-scoped** authority is
bound once at instantiation and looked up by the guest whenever it likes, while **call-scoped**
authority arrives as an argument and can differ per call without a new instance.

- **L0, absence and native gating.** For stock WASI interfaces whose signatures we do not
  own (`wasi:filesystem`, `wasi:sockets`), refusal is expressed the WASI way -- no preopened
  dir, a `socket_addr_check` that rejects -- or the interface is simply not linked (then L1
  turns a call into a trap).

**Version tolerance is part of the mechanism, not a nicety.** Interface names carry versions and
the guest's version comes from whatever toolchain built it, so every name comparison the host makes
-- manifest requests against real imports, an entry point against real exports -- matches with the
`@version` suffix optional. Comparing the strings exactly would make an image's declared authority
depend on the Rust release that compiled it.

**Rule that follows, and it is load-bearing:** *new* authority gets a microbe-owned interface
with a refusable `result`; *existing* WASI authority is gated the WASI way. We do not re-skin
`wasi:filesystem` behind a microbe interface -- that would fork the ecosystem and lose every
existing wasip2 crate. The asymmetry is real and must be documented rather than hidden: a
denied microbe capability returns `denied`; a denied WASI capability looks like an ordinary
`access-denied`, or a trap.

## 5. Crate layout

```
microbe/                     (cargo workspace, edition 2024)
  crates/
    microbe-core/            the algebra of authority and the state machine it drives: shapes,
                             grants, `permits`, refusal tokens, meters, transitions, and the
                             theorems as property-checked invariants. Sections 4 to 7 of the
                             model, as the product's only copy of them. Depends on nothing
    microbe/                 both sides of the contract, split by target:
                             - every target: the guest SDK, `microbe::guest` (bindings for
                               `microbe:abi`, `exit`, spawn, the filter export macro) and
                               `#[microbe::main]`. On the host too, so an editor analysing a
                               microbe for the host still resolves it
                             - host only (`cfg(not(target_arch = "wasm32"))`): the runtime --
                               Engine/Config, Image, Policy, brokers, invocation, shapes, entry
                               resolution, pipelines, and the manifest (types, TOML parse,
                               custom-section codec) -- and the `microbe` binary (`src/main.rs`,
                               behind the `cli` feature): build / inspect / call / run / policy.
                               A microbe never compiles wasmtime
      wit/                   microbe:abi@0.1.0 + its deps. The ONE copy: the host binds against
                             it, the guest SDK generates from it, no crate keeps a second. Inside
                             the crate so the published package carries it
    microbe-macros/          `#[microbe::main]`: derives the WIT world and the export
                             from a Rust signature. A proc macro, so it builds for the HOST and
                             must be its own crate
    microbe-fixtures/        where a test fixture comes from, shared by every crate that needs one
  fixtures/                  real microbes compiled to wasm32-wasip2 by the test harness
  tests/                     integration tests over fixtures (no mocks of the runtime)
```

**The policy decision is `microbe-core`'s.** `microbe` holds a `Grant` and decides every
capability check with `permits`, so the theorems are stated over the very code that runs rather
than over a second reading of it. A capability gaining a narrowing field costs a declaration
rather than a branch.

**A capability is one file.** `microbe/src/capability.rs` holds the trait and the registry;
`microbe/src/caps.rs` holds one implementation per capability, and nothing outside an
implementation names a capability. See section 8a.

**Library-first.** `microbe` is the product: the intended consumer is another Rust
program embedding the sandbox -- an agent harness, a build tool, a plugin loader. Its API is
the surface that gets designed and kept clean. The `microbe` binary is a thin front end and must
never hold logic the library lacks; if the CLI needs it, the library exposes it.

## 6. WIT layout

**The package is small on purpose.** Almost everything a microbe reaches is standard WASI, and
`microbe:abi` holds only what WASI has no shape for: the question *what do I hold*, which no
WASI interface asks, and the filter signature, which WASI 0.2 does not define. A capability that
can be expressed as a gated `wasi:` interface is one -- see *Authority is gated, not reinvented*
below.

`wit/microbe.wit`, package `microbe:abi@0.1.0`, is the one copy. The host binds against it, the
guest SDK generates from it, and no crate keeps a second:

```wit
package microbe:abi@0.1.0;

/// Always granted, and the one capability that needs no grant: it confers nothing.
interface introspect {
  granted: func() -> list<string>;   // capability names, sorted, as a grant writes them
  image-digest: func() -> string;    // sha256 of the running image, lowercase hex
  record allowance { quantity: string, bound: option<u64> }
  allowances: func() -> list<allowance>;   // bounds, never balances; durations, never instants
}

/// The streaming shape: three ends handed in per call, so nothing is materialised.
interface tool {
  use wasi:io/streams@0.2.12.{input-stream, output-stream};
  run: func(stdin: input-stream, stdout: output-stream, stderr: output-stream) -> result<_, u8>;
}

world introspection { import introspect; }   // what the host binds
world tool-host     { export tool; }          // what the host calls
world guest         { import introspect; export tool; }   // what the SDK generates from
```

`guest` holds both halves because a microbe may use either: a program imports `introspect` and
exports nothing of ours, a filter exports `tool`. The SDK's export macro is what supplies the
export, so a program that links the SDK and never calls it declares no export at all and the
unused import is dropped.

### Authority is gated, not reinvented

An earlier design had `microbe:abi` interfaces for the environment and for logging, each with a
`result<_, error>` carrying `denied`. Neither is here, and the reason is the same for both:
**a microbe should be an ordinary program.**

`std::env::var` calls `wasi:cli/environment`. Define our own `env` and reading a variable stops
being ordinary Rust inside an ordinary function and becomes a brokered call an author has to
learn -- `examples/redact` stops being one annotated function over `std::env::var`. The authority is identical either way, because the grant decides which names the host
hands over before the guest sees any of them. The ergonomics are not close, so the standard
interface wins and `env` is a capability with no interface of its own.

It costs two things, both real and both accepted:

- **A guest cannot tell *refused* from *unset*.** `get-environment` returns a bare list with no
  failure case. Most of the ambiguity is removed elsewhere -- an undeclared name refuses the
  launch, a `required` name with no value refuses the launch, an optional one takes the
  manifest's default, and `introspect.granted()` says whether `env` is held at all -- so what
  survives is a declared, non-required, defaultless name. If that turns out to matter the fix is
  to widen `introspect`, not to replace the interface.
- **The build-time check cannot separate `args` from `env`.** Both map to
  `wasi:cli/environment`, so an image declaring only `env` passes the import check even if it
  calls `get-arguments`. Enforcement is unaffected: at runtime `Cap::Args` and `Cap::Env(name)`
  are separate decisions with separate audit rows. It is the *declaration* check that is coarse
  here, and nowhere else.

Logging went the same way and further: there is no log capability at all. A microbe writes
diagnostics to stderr, which is `stdio`, and an operator who wants them structured is asking for
something a wrapper does.

`tool` is here because WASI 0.2 has no equivalent -- `wasi:cli/run` takes no parameters, and the
whole point of the streaming shape is that the streams are parameters.

## 7. The manifest and the image format

`microbe.toml`, authored next to `Cargo.toml`:

```toml
[microbe]
name    = "wordcount"
version = "0.1.0"
entry   = "example:wc/counter#count"   # the default entry; a caller may name another

# Capability names, in the same words a grant uses -- not interface ids. Verified at build
# against the component's real import list.
[requests.capabilities]
fs  = { required = true }   # withholding it leaves nothing to count, so the launch is refused
log = {}                    # optional, which is the default: withheld, it answers with nothing

# Every variable this microbe may read. Nothing outside this set can ever reach it.
[requests.env]
LANG = { default = "C" }     # optional: absent unless supplied, falls back to the default
TZ   = { required = true }   # the launch is refused if no value is supplied
```

**A capability may be required, and is optional unless it says so.** The optional case is what
the host already does everywhere else -- what is withheld answers with nothing, so a microbe that
logs when it can and works when it cannot declares `log` and takes what it is given. But for most
microbes worth writing some capability is not an enhancement, it is the whole point: a formatter
granted no `fs` has no source tree to format, and the run that follows is not a lesser formatting
but a program with nothing to do. Declaring it required is the author's one chance to say so, and
the launch is then refused before anything starts rather than after the first call comes back
empty.

Required is a floor on *which* capabilities, never on how much of one, which is why it does not
run into the rule below. A capability name is a thing the author genuinely knows about their own
code; a quantity is not.

**No limits here, and no other key either.** A manifest asks for capabilities and never for
quotas (D36): how much fuel, time or memory an arbitrary microbe needs is not knowable, so a
quantity floor is an unverifiable claim by the least trusted party. A manifest-supplied *default*
is worse than a floor rather than better -- an author could set a generous one and receive it from
every operator who did not override it, which hands the dial to exactly the wrong party. Limits
are the operator's, and the host's conservative profile is what stands when the operator says
nothing. A microbe that genuinely knows its floor reads its own bounds and stops on its first
instruction, which puts the claim where someone can check it.

An unknown key is refused rather than ignored, naming what it expected instead, so a manifest that
tries to set a limit fails loudly instead of appearing to work.

The image is one `.wasm` file with a custom section `microbe.manifest.v1` holding the manifest
as canonical JSON. Custom sections are ignored by wasmtime, so the image stays a plain
component that `wasmtime run` and `wasm-tools` still understand. Written with
`wasmparser` + `wasm-encoder` (no bespoke binary parsing).

**The manifest does not duplicate the interface types.** The component already carries its
full WIT type information -- that is what `component_type()` reflects and what
`wasm-tools component wit` prints. `microbe inspect` reconstructs the interface from the
binary and diffs it against the declared requests, so the two can never drift.

Distribution: a file is the primitive. OCI comes free via `wkg oci push/pull` (any OCI
registry, `ghcr.io/...` style) because an image is a single wasm blob -- no bespoke registry.

### The environment is declared, not inherited

A microbe never sees an environment it was not given, and the *names* it may read are the author's
declaration rather than the operator's improvisation.

**All four rules below are the library's**, in `microbe::declared`, and not the command's. A
front end that implemented them would be holding logic the library lacks, and a program embedding
the sandbox would get a manifest that declared and enforced nothing while the command looked like
it worked -- which is what was true until it was moved. The declared names are also the *universe*
a grant narrows within, so an unstated `names` field means everything the author declared rather
than everything this launch happened to pass.

1. **The manifest names every variable**, and that set is the maximum -- auditable from the file
   with `inspect`, before anything runs.
2. **The launch supplies values for declared names only.** `--env NAME=VALUE` sets one;
   `--pass-env NAME` takes the value from the invoking environment. Supplying an *undeclared* name
   is an error, not a silent grant: the alternative makes the operator the declarer and the
   manifest stops meaning anything.
3. **A declared name with no value is absent** from the guest's view, or takes its manifest
   default. A `required` name with no value refuses the launch, so a tool never starts half
   configured.
4. **Policy can still deny a declared name.** Requests intersected with grants, like every other
   authority, so an operator can run a microbe with less than it asked for and see the refusal in
   the audit trail.

None of this is a filter over a larger set. `wasi:cli/environment.get-environment` returns exactly
the list the host assembled, the host's own environ never enters that list, and `inherit_env` is
not called anywhere in the runtime -- so there is no ambient environment for a guest to reach past.

Arguments are deliberately *not* declared this way. An argv is a sequence the caller composes for
one invocation; an environment is a namespace the guest looks names up in, and those names are
baked into its code. The names earn a declaration; a positional list does not.

## 8. Run pipeline

```
bytes -> digest -> manifest section -> reflect+verify -> linker -> store -> dispatch
```

1. Read the file, sha256 it. That digest is the image id.
2. Extract and parse `microbe.manifest.v1`. An image without one is not a microbe, and what
   happens to it is outside what this design answers for -- there is no flag that admits one on
   different terms, and the declaration rules below are written for an image that carries a
   declaration.
3. Compile. **There is no AOT cache, and that is a decision rather than an omission.** The
   design was `<cache>/<digest>.<wasmtime-version>.<config-hash>.cwasm`, filled by
   `Engine::precompile_component` on a miss. What it would buy, measured in release on this
   machine: a 90 KB image runs end to end in 40 ms and a 138 KB one in 55 ms, of which roughly
   0.3 ms per KB is cranelift -- so tens of milliseconds a run, growing with the image. What it
   costs is a real trust surface: `Component::deserialize_file` is `unsafe` because it trusts
   the artifact, which makes the cache directory trusted state that must be per-user, never
   world-writable and never populated from a download. At one run per invocation that trade is
   not worth taking. It becomes worth taking when something runs the same image hundreds of
   times, and the key design above already survives a wasmtime bump by invalidating rather than
   corrupting.
4. Reflect imports; verify subset of `requests` + base world (L3). Compute
   `effective = requests & grants`.
5. Build the `Linker`: for the program path, `wasmtime_wasi::p2::add_to_linker_async` with a
   `WasiCtx` built from grants; then every microbe-owned interface the grants allow; then
   `define_unknown_imports_as_traps`. `instantiate_pre` the result -- an `InstancePre` is
   cacheable per (component, linker) and is the fast path for repeated runs.
6. Build the `Store` with `Ctx { policy, wasi, limits: StoreLimits, audit }`; attach
   `store.limiter(...)`; set fuel or the epoch deadline.
7. Instantiate, then call the named entry or drive `wasi:cli/run`.
8. Report: typed value or exit code, plus fuel consumed, peak memory, and the audit list of
   brokered calls with verdicts.

## 8a. A capability is one implementation of one trait

**Nothing outside a capability's own implementation knows which capabilities exist.** A
capability answers for itself: what it is called, what WASI interfaces it gates, what a grant of
it narrows along, how an operator spells one, what a run asks of it, and how what was allowed
reaches the guest.

```rust
pub trait Capability: Send + Sync + 'static {
    fn name(&self) -> &'static str;
    fn about(&self) -> &'static str;
    fn syntax(&self) -> Option<&'static str>;              // None: narrows along nothing
    fn interfaces(&self) -> &'static [&'static str];
    fn gates(&self) -> &'static [&'static str];            // the same, as a reader sees them
    fn declare(&self, cx: &Declared<'_>) -> Result<CapDecl>;     // the universe of each field,
                                                                 // or a refusal of the launch
    fn grant(&self, tokens: &[String]) -> Result<Restriction>;
    fn offer(&self, tokens: &[String], into: &mut Offers) -> Result<()>;  // what they hand over
    fn link(&self, linker: &mut Linker<Ctx>) -> Result<()>;      // an interface of its own
    fn requests(&self, cx: &Declared<'_>) -> Vec<Cap>;
    fn wire(&self, decided: &[Decided], cx: &mut Wiring<'_>) -> Result<()>;
    fn input(&self, run: &ProcessRequest) -> Option<Value>;      // how its offer reads in a record
    fn substitute(&self, run: &ProcessRequest) -> Option<Value>; // what stood in, where withheld
}
```

**`declare` is where a capability may refuse a launch**, and it is the only method that can.
`env` is the one that needs it: a name the image's manifest does not declare, or a required one
with no value, is refused before anything is wired. The refusal is the capability's own, so
nothing outside `env` holds the manifest's four rules -- which the host used to, by resolving an
environment up front and handing the answer back in a field named after that capability.

The host does the same four things to every entry in a `Registry` and has no way to say *except
this one*:

```rust
let decls = decls_from(registry, &declared)?;       // every `declare`, and any refusal
for cap in registry.iter() {
    let decided = cap.requests(&declared).into_iter()
        .map(|c| { let (v, why) = policy.check(&decls, &c); audit.record(c.clone(), v, why);
                   Decided { cap: c, verdict: v } })
        .collect::<Vec<_>>();
    cap.wire(&decided, &mut wiring)?;
}
```

**Why this and not a variant per capability.** It was eight places before: a `Cap` variant, a
`demand` arm, a `decls` entry, a `Policy` builder, a wiring block, an `interface` arm, a
substitute field and a command-line flag. Adding a capability meant editing all eight, and
getting any one wrong meant a capability that was grantable but never checked, or checked but
never wired. The failure mode of a scattered definition is a hole in the sandbox, which is the
one failure this project exists to prevent. There is now one check, and a capability cannot
opt out of it.

So `Cap` is data rather than a variant per capability -- a name, the demand it makes of each
field, and how the capability spells the subject for a reader. A demand is already a map from
field to a value in that field's universe, which is section 4's vocabulary, so a capability that
narrows along something new needs no new shape.

Four consequences, each checked rather than hoped for:

- **The command line derives.** One repeatable `--grant CAP[=ARG]`, and the capability reads its
  own argument. `microbe capabilities` lists what this host brokers by asking the registry, so
  the help cannot drift from what is really offered. The list of capabilities that narrow along
  nothing is *derived* -- a capability narrows along nothing exactly when it declares no
  argument -- where it used to be a literal list kept in two files, which had already fallen out
  of step once.
- **The audit derives.** A trace line is the capability's own spelling plus its own interface
  list, so a trace shows a capability this binary never heard of exactly as well as a built-in.
  Including `spawn`, which is the one capability decided while the run is going rather than
  against something the launch wrote down -- it has nothing to ask before the guest starts, and
  for a while that made it the single entry in the registry a trace never mentioned.
- **Delegation derives.** A parent narrowing what it hands a child writes `CAP[=ARG]`, read by
  the same `grant` the command line goes through, so the parent-to-child edge gained no parser
  and no narrowing rule of its own. `offer` is the half a grant needs when it names a *thing*
  rather than permission to reach one: `fs=/data:ro` says both that the directory is reachable
  and that there is a directory there to reach, and a restriction without its mount grants
  authority over nothing. Writing the two separately is how they drift -- the command line did
  write them separately, from one token list, and that was the only reason delegation looked
  like it needed machinery of its own.
- **It is pluggable.** `Runtime::builder().with_capability(..)` adds one, or replaces a built-in
  of the same name, and from that moment it is indistinguishable from a built-in: same check,
  same audit, same `--grant` spelling, same build-time check against an image's imports, same
  record. An embedder cannot get a weaker check than the built-in ones, because there is only
  one check.

  **The registry belongs to the host, not to a run.** A microbe no more chooses its incubator's
  capabilities than a process chooses its kernel's calls, and `microbe capabilities` is a
  question about one host. Every run path asks `Runtime::registry()`, so two hosts in one
  process broker different sets and neither can reach the other's.

  This was the last inch for a long time, and it was missing: `Registry::with` worked, and so
  did the preparation that takes a registry, but nothing could hand one to a run -- the only
  caller passed the built-in catalogue and no API accepted another. The claim above was true of
  everything except the moment someone tried to use one. `tests/embedder.rs` now runs a
  capability this binary did not ship with.

**The build-time check derives too.** Which interfaces a capability answers for is asked of the
capability, so an image that imports what an embedder's own capability gates builds with its
manifest declaring that capability -- where a second list kept beside the registry knew only the
built-in ones. There was such a list, and it had drifted: it gated `stdio` on the three real
`wasi:cli` stream interfaces while the capability itself named a `wasi:cli/stdio` that no
component can import. Both readings were green, because neither was ever compared with the other.
One of them is a display name now, overridden only where one interface serves two capabilities --
`wasi:cli/environment#env` says which half of it `env` is about -- and a display name is matched
against nothing.

### The host hardcodes only what the model forces

**A capability belongs in the host only if it could not possibly be a plugin.** One passes:
`spawn`, whose four operations dispatch to section 7's own transitions, so an implementation
answering them another way would be keeping a second set of books on the same tree. Two things
beside it are linked unconditionally and are not capabilities at all -- WASI, the base every
component is built against, and `introspect`, which tells a run what it holds and confers
nothing. Everything else is a plugin, **including every capability this crate ships**: `fs`,
`stdio`, the clocks and the rest are in the default registry because a host that brokers nothing
is useless, not because the host could not do without them.

Measured against that rule, the trait held and the **data structures around it did not**: a
capability was pluggable for what it decided and hardcoded in what it touched. Every row is now
closed, and the three ways a row closed are worth telling apart.

| | was | became |
| --- | --- | --- |
| `ProcessRequest` / `Offers` | `env`, `mounts`, `files`, `spores` | **keyed** -- `put`/`get` under the capability's own `Key<T>` |
| `Declared` | `env`, `offered`, `offers` | **the launch** -- one field, and `env` resolves its own environment |
| `Wiring` | `builder`, `run`, `offered`, `dirs`, `streams` | `builder`, `run`, `keep`, `streams` |
| `Substitutes` | `clock_at`, `seed` | **keys** -- a stand-in is launch data like any other |
| `GrantRef` | one field per built-in narrowing | **derived** -- read off the grant |
| `InputsRef` / `SubstitutesRef` | seven fields naming seven built-ins | **asked** -- each capability says how its own offer reads |
| `Ctx` | -- | host state and the keyed store; it never named one |

**Derived, keyed, or asked.** A thing that describes itself is derived and nothing is consulted.
A thing that does not is keyed, and the capability that put it there is the only one that reads
it. A thing the host must render for someone else is asked, because only the capability knows
how its own data reads.

`GrantRef` was the one with teeth and is **done**: it had one field per built-in narrowing with
`capabilities` holding only those that narrowed along nothing, so a plugin narrowing along
anything else was absent from the record entirely -- not named with its restriction dropped,
absent. Measured, not reasoned: a host brokering one such capability with one value granted
recorded `{}`. It is now read off the grant, so every capability appears under its own name with
its narrowing in its own field names, and nothing can fall between. The registry is not
consulted and does not need to be, since a grant already says what it holds in section 4's
vocabulary; a `ValRef` mirrors `Val` for serde, the model depending on nothing and so being
unable to derive it.

The record's other half went differently, and the difference is the point. `GrantRef` could be
*derived* because a grant describes itself: a `Restriction` is a map from field name to a value
in section 4's vocabulary, so the record reads it and asks nobody. What a capability was
**handed** has no vocabulary -- an `Arc<dyn Any>` says nothing about itself -- so `InputsRef`
and `SubstitutesRef`, which had one field per built-in between them, could not be derived the
same way. They are now one map keyed by capability name, the same keying `grant.held` uses, and
every capability is **asked** how its own offer reads. That is a new trait method rather than a
deletion, and it is the only place in this table where one was needed.

Being asked carries a second answer: a capability may say **nothing**. A record travels, so a
capability holding a credential returns `None` and does not appear, while the grant and the
audit still show it was held and used. The same question section 14 asks about recording a
`fetch` request is answered here, once, by whoever owns the thing.

What a grant cannot and should not carry -- an `Image`, a guest-visible path the grant is
forbidden to narrow by, a live temporary directory -- lands in a **keyed store**:
`Offers::put`/`get` under a `Key<T>` the capability declares in its own file, so the name and
the type travel together and the `Any` underneath never reaches a call site. A value of the
wrong type is a mistake in that capability rather than bad input, and says so loudly instead of
looking like an absence.

`Wiring` kept two fields and they are not of a kind. `keep` is where a capability parks whatever
must outlive the run -- `files` has no WASI preopen to use, so it synthesises a directory, and
dropping it would pull the files out from under a running guest. Nothing reads it back; every
caller binds it and ignores it. It was a `Vec<TempDir>`, which is one capability's choice of
implementation written into a struct every capability sees.

`streams` stays, and the reason is worth stating rather than leaving as an exception. It is not
a capability's private data: `ProcessRequest` has `stdin`, `stdout` and `stderr`, and
`ProcessOutcome` returns the bytes, so **the host's own surface already commits to a run having
three standard streams**. `stdio` decides whether the guest may reach them and a filter's
handles open onto the same ends, but where they lead is the host's. Moving the field into the
keyed store would leave `process`, `drive` and `typed` each naming `stdio`'s key to get it back,
which is the same hardcoding spelled longer. What would actually move it is a smaller
`ProcessOutcome`, and that is a question about the host's API rather than about capabilities.

## 8b. The catalogue, and the rule that bounds it

Section 8a says what a capability *is*; this says which ones exist. Each row is one
implementation of that trait, and the third column is the record of shaped fields an operator
narrows it along -- empty where the capability is all-or-nothing.

| capability | grants | narrows along | state |
| --- | --- | --- | --- |
| `stdio` | the three standard streams | -- | built |
| `args` | the invocation's argument vector | -- | built |
| `env` | named environment variables | `names`, a name set | built |
| `fs` | resolving paths under a preopened directory | `read` and `write`, path prefix sets | built |
| `files` | reading named files, with no directory to resolve a path in. **Read-only**: there is no mode to pass | `paths` | built |
| `wall-clock` | reading absolute time | -- | built |
| `monotonic-clock` | measuring elapsed time | -- | built |
| `random` | drawing entropy | -- | built |
| `llm` | driving a model at a named endpoint | the endpoint and the model | **not built**, section 14 |
| `cmd` | running one of a named set of host commands, which this design does not contain | the commands allowed | **not built**, section 14a |
| `fetch` | retrieving a named resource over the network, which a harness needs to give a model a tool | an origin set, and the methods allowed | **not built**, section 14 |
| `spawn` | spawning an offered spore, and passing on part of one's own authority | `names` | built |

Five of these rows carry an argument that is easy to get wrong, so each is stated rather than
left to be rediscovered.

**Clocks are two capabilities, not one mode.** A wall clock tells a microbe *when* it is; a
monotonic clock lets it measure durations without knowing the date. Cramming both into one
ordered field makes them look comparable when they answer different questions, and the ecosystem
already separates them. A constant clock needs no capability at all, so a fixed-time clock for
reproducible testing is not a third mode -- it is what a withheld clock already does.

**A precision field for both is wanted and is not expressible.** Coarsening a clock's resolution
is the timing-attack mitigation browsers apply to `performance.now()`, and narrower would mean
coarser. What stands in the way is D60: a field's universe is read out of the launch, and a
clock's resolutions are the capability's own vocabulary, chosen by nobody. Such a field would have
its top -- the finest resolution -- written into this host's code, which is the arrangement D60
withdrew. Nothing has needed it, so nothing has had to answer whether a vocabulary a capability
owns is a universe at all, or whether coarse and fine are two capability names.

**`files` is narrower than `fs`, deliberately.** A named file carries no path resolution and
cannot designate anything else, so most microbes that "need a file" want this one. It is not
called `handles`, because a handle is how every capability designates what it was given.

Its universe is **the files the launch offers**, which is finite and fixed before anything runs:
the caller passes concrete files, the host builds a directory around each one because WASI has no
preopened file, and the grant decides which of them are wired. So `paths` never narrows within the
whole filesystem, and a pattern would only filter a list the caller already wrote out -- it could
not reach a file nobody passed in. A grant naming one that was not offered is refused rather than
covering nothing in silence, which is what the declaration of an `env` name has always done.

**A mount carries a translation, which is not a restriction.** `--dir /srv/data:/data:ro` maps a
host subtree to a guest path, and the guest path is a *renaming* rather than a narrowing: two
mounts of one subtree at different guest paths have no meaningful fieldwise meet. The
translation is fixed by the granter and is not a field a manifest may constrain; a meet over
disagreeing translations is refused rather than computed.

**There is no `process` row, and the reason generalises.** The catalogue carried one --
`none < mediated < wildcard`, executing something outside -- whose stated justification was that
narrow capabilities could be implemented in terms of it: something holding it exports
`git.clone`, and its clients hold that and no process capability at all. The justification
needs an implementer who is *granted* the broad thing, which means an implementer the host does
not trust. There is no such party. A provider is a kernel module by ruling -- whatever you
install into the host, you trust -- and a trusted implementer needs no grant to spawn a process,
it simply spawns one. Section 8a's `Registry::with` is how it arrives, and from that moment it
is indistinguishable from a built-in.

So the row had no client, and what it did have was a value its own description admitted was a
sandbox escape, enforceable only by operator discipline. **Privilege is not a reason for a row**:
the bounding rule asks what cannot be built from the others, and `process` is not fundamental,
it is merely powerful.

The rule this leaves: **a narrow capability is host code, and a broad one exists only to be
delegated to an implementer the host does not trust.** Until there is such an implementer --
which needs section 15's service-call half, a guest answering a capability rather than holding
one -- a broad row is surface with nobody to use it. That day may come with M5 packaging, when a
microbe is shippable by someone who cannot rebuild the host; it has not come yet.

**`spawn` is about delegation only.** Calling something that was implemented in terms of
another capability needs no capability naming the implementer: a microbe holding `git.clone`
calls it the way it reads an environment variable. `spawn` is the narrower and rarer thing --
the right to name a spore, spawn it, and pass on part of what one holds.

It **narrows along nothing**, and the two things that would otherwise want a field are already
settled elsewhere. *Which* spores: the launch offers a named set and a guest cannot name past it,
the same arrangement `--file` has. *How much* spawning: `spawn.runs-spawned` and
`spawn.live-runs` are spends, which is a different axis from narrowing. A field here would be a
third answer to a question twice answered.

**It is the one capability an incubator cannot answer any other way.** Section 9 lets how a
capability is answered change with no grant rewritten; this one is excepted, because its four
operations -- `open`, `start`, `join`, `close` -- dispatch to transitions of the model's own:
admission, the two of those names, and termination. A provider implementing them would be
keeping a second set of books on the same tree.

### The rule that bounds the catalogue

**A capability is fundamental only if it cannot be built from the others.** Anything
constructible belongs in the layer above, where it is implemented in terms of what is already
here and its clients cannot tell the difference. So a store, a build toolchain, a model call and
a mediated `git` are not rows of this table, and the table can shrink later without its consumers
noticing -- which it has: `process` was a row and is one no longer, for the reason above.
Section 14a applies the rule to a build capability, which is one program run in one directory,
and says what confinement it would need before it could exist. Section 9a applies the rule to
`state`, which is constructible from `files` and is therefore not a capability of its own.

The rule is what stops the catalogue growing by sentiment. A proposed row answers one question
first: what, exactly, cannot be written with the rows already here?

### Adding a narrowing dimension

A new field must satisfy two things, or the algebra stops working rather than bending:

1. **Closed under meet.** The intersection of two restrictions is expressible as a restriction.
2. **Decidable order.** Whether `a <= b` holds must be computable, because admission decides it.

Regular languages satisfy both -- closed under intersection by the product construction,
inclusion decidable via complement and emptiness -- so a regular pattern is a legitimate
restriction. The line runs between *regular and more than regular*: backreferences make a pattern
language non-regular and inclusion between such languages undecidable, which puts the familiar
regex libraries on the wrong side.

Globs are the instructive failure. `api.*` met with `*.example.com` is "starts with `api.` and
ends with `.example.com`", which includes `api.example.com`; no single glob expresses it, since
`api.*.example.com` needs both literals without overlap and `api*.example.com` admits
`apifoo.example.com`. So a glob restriction is represented as a *conjoined set* of globs, which
closes because conjunction does.

Two costs that are not closure and should not be confused with it: the meet of two automata is
their product, so repeated narrowing grows the representation; and a grant a reader cannot
evaluate in their head is a grant nobody audits. Both argue for explicit sets and prefixes where
they suffice -- preferences about review, not requirements of the algebra.

## 9. The broker pattern

Every brokered host function has the same four-step body, and it is worth a macro or a helper
rather than four hand-written steps per function:

```rust
impl microbe::abi::log::Host for Ctx {
    fn write(&mut self, lvl: Level, msg: String) -> Result<Result<(), log::Error>, Error> {
        let cap = Cap::Log { lvl };
        let (verdict, why) = self.policy.check(&decls, &cap);   // 1. decide
        self.audit.record(cap, verdict, why);                    // 2. record, always
        match verdict {
            Verdict::Allow => { self.sink.write(lvl, &msg); Ok(Ok(())) }   // 3. act
            Verdict::Deny  => Ok(Err(log::Error::Denied)),                 // 4. refuse
        }
    }
}
```

The outer `Result` is a trap; the inner one is the guest-visible refusal, and a refused capability
uses the inner one. **There is no mode that makes it the outer one.** A capability that was not
granted is not reachable -- there is no preopen, no wired import -- so a harsher refusal would add
no authority, only a different way to lose. An interactive `prompt` mode, where the operator is
asked at the moment of the call, is a different thing and still out of the fundamentals.

`--trace-caps` prints every request and verdict. This is the debugging surface that makes a
capability system usable, and it is nearly free once the audit record is mandatory.

Policy at launch is written in **capability names, not interface ids**, for the same reason a
manifest is (section 7): an operator granting `wasi:cli/environment` would be granting arguments
too, and would have to know which interface `std` reaches for on the author's behalf.

```sh
microbe run tool.wasm \
  --profile pure \                 # unlisted capabilities are denied
  --grant wall-clock \             # a capability that narrows along nothing
  --env LANG=en_US.UTF-8 \         # parameterised: this name, not the environment
  --dir /srv/data:/data:ro         # parameterised: this prefix, at this mode
```

Named profiles ship with the CLI: `--profile pure` (nothing at all) and `--profile tool`
(`stdio` and `args`, and nothing else -- not the clocks, not randomness), with `--grant`,
`--env`, `--dir` and `--file` adding to whichever was chosen. The environment is declared and
granted: nothing is inherited unless granted.

A file form is not built. It is the obvious next step for anything beyond a command line and
nothing has needed one yet.

## 9a. State, and the only reset there is

Wasmtime has no primitive that resets a live instance -- you cannot zero its memory and re-run its
initialisers. **The only reset is a new instance**, and since a store also carries the resource
table and host context, a complete reset means a new store too. So the reset boundary is the store,
not the instance.

Measured on one box, tiny input, `examples/call_cost.rs`:

| | on-demand | pooling allocator |
| --- | --- | --- |
| fresh instance + call | ~57 us | ~24 us |
| reused instance, one call | ~1.5 us | ~1.5 us |

Reuse is not a cheaper reset. It is *no* reset: the guest's `static`s live in linear memory and
carry over, and nothing the host can inspect says what is in them. A fixture that counts its own
calls returns 1 every time through a fresh instance -- under both allocators -- and 1, 2, 3 through
a reused one. Both are tests, because this is the property the rest of the design leans on.

### Heap persistence is never a contract

That is the rule the rest follows from. A microbe may not assume its `static`s survive between
calls, and may not assume they are wiped either. If it needs to remember something, it asks for
the **`state`** capability -- an opaque host-side store reached through a brokered interface -- and
then its memory is visible, auditable, resettable, scoped by policy, and able to outlive the image.
A correct microbe cannot tell reuse from a reset except by timing.

`state` is a **provider** capability rather than a fundamental one: a store is constructible from
`files`, and the rule that bounds the catalogue (section 8b) puts anything
constructible in the layer above. Its consumers cannot tell the difference, by the opacity rule.

So instance lifetime is not authority and does not belong in the manifest. The manifest is what the
*author* declares at build time; lifetime is what the *caller* decides at call time, and conflating
the two axes was a mistake. There is no `retain` grant. There are two verbs:

- `call` -- fresh instance, fresh store. Nothing is carried, results are safe to memoise, and work
  from mutually untrusted sources cannot see each other's residue.
- `session` -- one instance, many calls. Roughly sixteen times cheaper per call. Inside a session
  the host does no re-initialisation, because a session is precisely the caller saying it does not
  need any.

A caller that wants a reset every time simply does not open a session, which is cheap to express
and hard to get wrong by accident.

The one caveat that has to travel with `session`: it is not a boundary. A guest can use its own
heap as a channel from one call to the next, so a session is the wrong tool for running work from
sources that should not see each other. That is a property of the verb, documented on the verb --
not something an image can declare and not something a policy can fix.

The pooling allocator is what keeps the `call` verb affordable, so it is a first-class option
rather than a tuning knob: `Runtime::builder().pool(Some(Pool::default()))`.

## 10. Calling a microbe: the typed path

### What a microbe gets when it is granted nothing

Three things, and they are the whole of its world:

- **Instructions**, bounded by fuel or the wall clock.
- **Its own linear memory**, bounded by the ceiling and fresh at every call.
- **Its arguments, and its return value.** The only channel in or out.

It has no clock, no random source, no files, no sockets, no environment, no arguments, no streams,
and no host function it can call to acquire any of those. It cannot even measure time: there is no
in-guest timer, so the timing side channels a browser has to worry about are absent rather than
mitigated.

So the output of a zero-grant microbe is a function of its input, which is the property memoisation
rests on. Three honest qualifications on calling that *pure*:

- it can diverge, so the host's fuel and wall-clock bounds are load-bearing rather than defensive;
- it can trap, so the result a caller sees is `Result<T, Trap>` and not `T`;
- time and fuel consumed are observable **by the host**, so a little information flows outward even
  from a pure call. Nothing flows inward, which is the direction that matters here.

### The inert set is a linking artifact, not authority

A zero-grant microbe does not have an empty import list, because ordinary Rust cannot produce one
(section 10). What it has is imports whose implementations are **constants**:

| import | what a zero-grant microbe gets |
| --- | --- |
| `wasi:cli/stdin` | a closed stream: immediate end of input |
| `wasi:cli/stdout`, `stderr` | a void stream: writes accepted, bytes dropped, nobody reading |
| `wasi:cli/environment` | an empty environment, an empty argv, no cwd |
| `wasi:cli/exit` | a trap -- no more authority than the `unreachable` it could already reach |
| `wasi:cli/terminal-*` | `none`: there is no terminal |
| `wasi:io/error`, `poll`, `streams` | types and methods, with no handle to use them on |

None of these carry information into the guest or out of it, which is why they can be present
without making the microbe impure. They exist because std's panic and allocation paths link them,
not because anybody wanted them.

**The rule that keeps this true:** an inert implementation must be constant *by construction*, with
no knob that makes it otherwise. Wiring stderr to a log file "just for debugging" would end the
purity claim and silently break memoisation, so the host must not offer that as a configuration of
the same thing -- a microbe whose diagnostics are wanted is one that asks for `log`.

Anything that is not a constant is an effect, and effects are declared and granted: a clock, a
random source, a filesystem, a socket, a store, a log. Two of those are worth a middle rung --
a **pinned** clock and a **seeded** random source keep a microbe reproducible while letting it read
what it wants to read. That is impure but deterministic, which is the shape a test of a
clock-reading microbe needs.

### The inert import set

The rule cannot be "imports nothing", because ordinary Rust cannot keep it. Growing a collection
links std's runtime, and std's runtime imports the whole `wasi:cli` + `wasi:io` group -- measured,
not assumed: a guest returning `result<list<string>, string>` imports 13 interfaces, and the same
guest with an allocation-free return imports none. Nothing in either can observe the world; the
difference is the panic and allocation-failure paths, which want somewhere to complain.

So the checked rule is: **every import must be in the inert set, and the host pins every member of
that set to a constant.** For the typed path the host provides `wasi:cli/{stdin, stdout,
stderr, environment, exit, terminal-*}` and `wasi:io/{error, poll, streams}` as fixed behaviour --
no environment, no arguments, stdin closed, stdout and stderr void, `exit` a trap -- so their
results cannot vary between runs or between machines. Anything outside that set (a filesystem, a
socket, a clock, a random source, any microbe capability) refuses the typed path.

Determinism therefore rests on host policy rather than on absence, and it stays mechanically
checkable: the subset test is a comparison of names. The alternative is to strip those imports at
build time with WASI-Virt, so the artifact genuinely imports nothing and can be checked by anyone
holding just the file -- worth offering for images that want to prove it rather than be told it.

Open question to settle by measurement, not argument: whether a guest using `HashMap` pulls
`wasi:random`, and if so whether the typed path pins it to a fixed seed -- deterministic, but a
lie to the guest -- or refuses the image. A clock is the same question with a worse answer.

What that buys:

- **Determinism.** No clock, no random, no host state. Configure the engine for it too:
  fuel-based limits rather than epochs (fuel is deterministic, epochs are wall-time),
  `cranelift_nan_canonicalization(true)`, threads off, relaxed-SIMD off or in its
  deterministic mode.
- **Memoization.** Key `(image digest, entry, canonical encoding of input) -> output`. Sound
  *because* the import set is checked against the inert allowlist, the host pins what those imports
  do, and the `call` verb starts from a fresh instance. A session is not memoisable. The cache must refuse to engage for an image outside the allowlist, and there should
  be a test that asserts exactly that refusal.

**Typing: reflection, not a fixed byte-blob ABI.** The manifest names the entry
(`example:wc/counter#count`); the host reads its real signature from
`component_type().exports()` (`types::ComponentFunc` -> params/results) and marshals values
dynamically as `wasmtime::component::Val`. Two surface encodings:

- **WAVE** for humans and the CLI, via the `wasm-wave` crate (now maintained inside
  `bytecodealliance/wasm-tools`; `from_str` produces `wasmtime::component::Val` directly).
  `microbe call wc.wasm 'count("hello world")'`.
- **JSON** for programmatic callers: `microbe call wc.wasm --json '{"text": "hello world"}'`.
  There is no canonical WIT<->JSON mapping, so we define one, in one module, with a round-trip
  property test. One source per idea: WAVE and JSON both go through the same
  `Val`-shaped codec.

WAVE costs nothing to adopt: wasmtime's `wave` feature carries a version-matched `wasm_wave` and
gives `Val::from_wave(&Type, &str)` and `Val::to_wave()` directly, so there is no third-party pin
to keep in step. The JSON mapping is the only thing this project has to define, and both encodings
decode through the same `Val` path so they cannot disagree about what an argument means.

A compute microbe is an ordinary `cdylib` crate with a wit-bindgen world that imports nothing,
built by plain `cargo build --target wasm32-wasip2`. The resulting component imports nothing at
all -- std comes along but pulls in no WASI unless something calls into it -- so the
precondition is reachable with the standard toolchain.

Embedders get the zero-marshal path instead: `bindgen!` against a known world and
`call_typed::<(String,), (u64,)>()`. Reflection is for the CLI and for images the host did not
compile against.

## 11. Running a microbe: the program path

World is `wasi:cli/command` plus whatever microbe interfaces the image requests. The host
wires:

- stdin/stdout/stderr: `inherit` (real tty/pipe passthrough), `capture` (in-memory pipes,
  size-capped), or `file`. Captured output has a byte cap that produces a defined truncation
  error rather than unbounded host memory growth.
- args and env from grants; `wasi:cli/exit` and the `run` export's `result<_, _>` collapse into
  a process exit code, with a distinguished code for every way the host stops a run -- a trap, a
  timeout, exhausted fuel, a refused memory or table ceiling, an image that would not instantiate
  -- so a caller can tell a guest's own failure from a sandbox intervention without parsing
  anything.
- a numeric exit status needs the guest's cooperation. The `wasi:cli/exit` interface Rust's std
  imports carries only success or failure, so `std::process::exit(3)` arrives as plain failure.
  The host offers `exit-with-code`; carrying a real status is therefore a guest SDK job -- it
  imports that interface (WASI 0.2.12) alongside whatever std emits, and wasmtime's semver
  fallback resolves both.
- limits: epoch interruption (wall clock, with one ticker thread per engine) rather than fuel,
  since a real tool doing I/O should be bounded by time, not instruction count.

Then `microbe run wordcount.wasm -- --json < in.txt > out.json` behaves like a unix tool. A
later ergonomic addition worth keeping in view: `microbe shim install wordcount.wasm` writes a
tiny wrapper onto `PATH` so the microbe is invoked by name, which is what makes the "lightweight
sandbox for ordinary tools" pitch land.

### A microbe is one function, and the host presents it (M3b, done)

A microbe does not have a *kind*. It exports a typed function; `microbe run` resolves which one
and then reads that function's signature to decide how to present it on a byte stream. Nothing
else is consulted -- not an interface name, not a flag, not a manifest claim about shape.

That replaces an earlier design of three "rungs", which was wrong in a way worth recording,
because the test that was supposed to falsify it instead passed. The forcing test was: can one
image be a program, a filter and a typed function at once? It could -- but only because the
*fixture* carried fifty lines of hand-written adapter over a four-line transformation, and the
three copies had already drifted apart in behaviour. The adapter was the host's work, done in
the guest, three times. Deleting it is what this section is.

#### The shape table

| signature | feed | emit |
| --- | --- | --- |
| `func() -> result<_, _>` | nothing | nothing; failure says no more. **This is `wasi:cli/run`** |
| `func(string) -> string` | the whole of stdin | the result, to stdout |
| `func(list<u8>) -> list<u8>` | the whole of stdin, as bytes | the result, to stdout |
| `func(input-stream, output-stream, output-stream) -> result<_, u8>` | the live ends | nothing; the status *is* the error. **This is `microbe:abi/tool`** |
| anything else | one JSON document on stdin: an object keyed by parameter name, or a positional array | the result as JSON |

A `result` anywhere in the emit column says failure: an **integer** error payload is the exit
status (`err(0)` becoming 1, since the way to say zero is `ok`), and anything else is rendered
to stderr with a status of 1.

**The feed decides the dialect**, so a run answers in the language it was asked in. A payload is
written verbatim where it is text or bytes -- a microbe that produced a string produced those
bytes, not a quoted spelling of them -- and in WAVE, the spelling WIT itself uses, for anything
structured. A caller that sent JSON gets JSON back, records and variants included.

The JSON row is **matched last**. `func(string) -> string` fits it too, and taking it would mean
piping `"a line"` with the quotes to something that wants a line. The blessed rows are the unix
road and this is the one for everything else, so the table is nearly total: what has no
projection is a signature carrying a **handle** outside the blessed three positions, since a
handle is a live conduit into the host and the nearest thing JSON has is a number that means
nothing on the other side.

**Empty input is not an empty document.** A `string` parameter can be fed nothing -- `""` is a
value, and `wordcount` deciding that an empty count is a failure is the *guest's* ruling, not the
host's. No JSON text is a value, so an empty stdin under this row is refused rather than read as
`{}`: inventing a document nobody sent would then blame the function for parameters it never
received. The refusal names them and points at `microbe call`. It is a usage error, raised before
anything is instantiated, so it carries neither a ceiling's exit status nor a guest's.

#### What the JSON mapping cannot carry

It is `serde_json`'s shape of a WIT value and it has edges, all of them in `value.rs` and all of
them reachable from `microbe call --json` as well:

- **Integers past 2^53 become strings.** A JSON number is a double, so `u64` and `s64` outside
  that range are written as decimal text rather than silently rounded.
- **Handles are refused**, for the reason above.
- **Recursive types cannot be expressed**, because the encoding is a tree with no way to name a
  back-edge.
- **Several results are refused**, in this row and the others: a byte stream has no way to say
  where one ends and the next begins.

A microbe that needs any of those is still perfectly callable -- `microbe call` passes real
values and reads real ones -- it is just not reachable from a pipe.

The two older entry points are **rows of this table, not special cases.** The host has no branch
for them: `wasi:cli/run` is reached because `run` is the conventional name for a main, and what
happens next is that `func() -> result<_, _>` feeds nothing and writes nothing, which is exactly
"the guest does its own I/O". `microbe:abi/tool` is reached by name and streams because it
declares three handles. Both go through one resolution, one `prepare`, one dynamic call.

A signature matching no row is **not refused** -- it is simply not reachable from a pipe, and
`microbe call` drives it with real arguments and real results.

#### Why the handles, and why they are not symmetric

In WASI 0.2 a guest **cannot construct a stream**: `wasi:io/streams` has no constructor, so every
stream in the system is host-manufactured and reaches the guest either by lookup
(`wasi:cli/stdin.get-stdin`), by a name it opens (`wasi:filesystem`), or as a parameter. That is
why output is an out-parameter rather than a return: `func(input-stream) -> output-stream` is not
expressible by any guest. The lopsidedness is the platform's, not a choice.

What the handles buy is that the ends are **call-scoped**: the host picks both per call and can
pass a file, a pipe, an in-memory buffer or another microbe's output, with no `WasiCtx` in the
path. Nothing is materialised, so a streaming shape runs on more input than it could allocate.

What it does *not* buy, measured rather than assumed, is a smaller import set. A real streaming
filter imports **thirteen** interfaces, the same as a command -- three `wasi:io` ones it uses
and ten `wasi:cli` ones dragged in by std's allocation and panic paths, the same path that costs
an allocating computation its purity (section 10). The imports bound *maximum* authority; what
the guest reaches is what the grant wires.

WASI 0.3 makes `stream<u8>` a value type and the shape becomes symmetric
(`main: async func(stdin: stream<u8>) -> stream<u8>`), joining the table as another row rather
than needing new machinery -- `Val::Stream` is already a variant of the enum the call goes
through. It waits on `wasm32-wasip3`, which is absent from this channel, and on
`wasmtime_wasi::p3`, whose own first line still reads "experimental, unstable and incomplete".

#### The signature owns its streams; std gets what is left

A microbe is a std Rust program whatever its signature: `println!`, `std::io::stdin()` and above
all **the panic message** go through `wasi:cli`, never through a parameter. So the instance's own
three streams are always wired -- but not always to the same places, because the signature may
already have taken them:

| | instance stdin | instance stdout | instance stderr |
| --- | --- | --- | --- |
| the signature feeds no parameter from input and returns no payload | the source | the destination | the destination |
| the signature takes stdin and/or stdout | **empty** | **the error destination** | the destination |

The reason is ambiguity, not authority. A parameter fed from stdin and a live `std::io::stdin()`
would race for one cursor; a `println!` and a written result would interleave and corrupt it.
So the signature wins. A taken stdout is routed to stderr rather than left unbound, because a
`println!` that vanished would make a guest look silent.

**stderr is never taken**, so a panic always lands. An earlier version left a filter's
instance streams at `tokio::io::empty()`, and a filter that panicked was indistinguishable from
one that failed in silence.

This supersedes a `dup(2)` arrangement in which both routes were views of one shared cursor. That
was *correct* -- WASI defines views of one `StdinStream` as sharing state -- and it was still the
wrong design, because it made "who reads these bytes" a question with two answers.

**Withholding `stdio` cannot be a refusal**, because no signature has a failure case for it. It
arrives as the empty state: input already at its end, output accepted and dropped, a returned
result written nowhere. The call shape does not change with the grant.

#### Which function

Four things can say it, tried most specific first:

1. **`--entry`.** Nothing overrides a name said out loud.
2. **The manifest's `entry`** -- the image's own default, a container's `ENTRYPOINT`. It is
   written when the image is packed rather than when it is compiled, so it is checked against
   the real exports at load: the binary is the source of truth.
3. **The conventional name**: an export called `main`, or `wasi:cli/run`'s `run`, which is what
   the platform calls a main. Ours wins where an image has both.
4. **The only export there is.**

Falling off the end is a refusal listing the signatures. Never the first of several: a silent
pick among equals is how the wrong function runs for a week before anyone notices.

A run record carries the resolved `entry` in full rather than leaving it to be re-resolved: on
an image exporting several, a record naming only the image would describe a different run the
moment the default moved. It does not carry a *kind*, because there is none to carry.

#### What this makes possible that did not work before

A pure typed function, written as nothing but a function, now runs on a pipe:

```
$ echo -n 'a b c' | microbe run wordcount.wasm
record { words: 3, chars: 5, lines: 1 }

$ echo -n '' | microbe run wordcount.wasm; echo "exit $?"
empty-input
exit 1
```

`wordcount` imports nothing, exports no `wasi:cli/run` and no tool interface, and was previously
reachable by no command at all: `run` refused it for exporting no rung it knew, and `call`
refused it in the flavor whose advice named a flavor that would refuse it.

**Which path `call` takes is the image's to decide, not a flag's.** An image importing nothing
is run as a computation, where the absence of authority is checked against the binary and the
answer is therefore reproducible; anything else is a brokered typed call. `call` starts from
`pure` where `run` starts from `tool`, because a typed call has always meant no authority and
sharing the grant flags must not quietly widen it.

#### Composing them: a pipeline is one join, not a loop

`Runtime::run_pipeline` runs several microbes at once with live pipes between them. What it
replaced -- capture a stage's output into a `CappedPipe`, hand the bytes to the next as
`Stdin::Bytes` -- was wrong twice over, and only one of those was about memory. The whole
intermediate result sat in the host, so a microbe built to stream more than it can allocate
could not be composed at all; and it sat behind the run's **output ceiling**, so a pipeline
truncated silently at whatever `--output` allowed.

**What was missing was not streams but concurrency.** A live pipe between runs that execute one
after the other deadlocks as soon as its buffer fills: the producer blocks on a write nobody is
reading, and the reader has not started. So the stages are joined, not looped over, and the
`Source`/`Destination` pair gained a live variant that is **takeable once** -- a pipe has one
reader and one writer, and a second view would be two consumers splitting one stream.

Two facts here were measured rather than assumed, and both would have been got wrong by
reasoning:

- **`tokio::io::simplex` gives its reader no end-of-input when the write half is dropped.** The
  halves share the stream behind the reader's own handle, so it outlives the writer and a
  consumer waits forever on a producer that finished. Only `shutdown` ends the read. Nothing
  above the pipe knows when a producer is done -- a guest writing through `wasi:io/streams` has
  no way to say "and that is all" -- so the close hangs off the write end's own `Drop`.
- **A host-written result has to close the pipe too.** A projected stage returns its answer
  rather than writing it, so the host does the writing, and that write is the whole of what the
  stage produces.

**The wall clock belongs to the pipeline, not the stage.** A stage blocked on its producer is
not a stage spinning, and charging it for waiting would let a slow first stage kill a
well-behaved second one. So the budget is taken from the longest stage's and bounds the whole
run; the per-stage timeout is not applied. Nothing else moves: fuel is per stage and a blocked
guest burns none, memory is per stage because each has its own store, and the epoch deadline is
per stage and still bounds a guest that spins -- which is what the wall clock was guarding
against to begin with. Each stage is granted, audited and refused exactly as it would be alone.

A stage that fails does not stop the others. Its pipe end closes, the next stage reads
end-of-input, and every stage reports its own exit -- what a shell pipeline does, and what lets
a reader see *which* stage went wrong rather than only that something did.

**There is no command for it, and there will not be one.** A pipeline has two roads and the
command line is neither of them. In a terminal, `microbe run a.wasm | microbe run b.wasm`
already streams through real OS pipes: the shell does what shells are for, and each stage
spells its own grant in its own invocation, where an operator can read it. In a program,
`run_pipeline` is the call. A third road -- one command taking several stages -- would have to
say which grant belongs to which stage, and that is a configuration language growing inside an
argument list. What the in-process form adds over the shell is one process and shared
accounting, and a caller who wants either of those is already writing code.


## 12. Limits and the safety surface

### What is bounded, and how it is known

| resource | mechanism | state |
| --- | --- | --- |
| work | fuel, deterministic | enforced, `Exit::OutOfFuel` (72) |
| wall time | epoch interruption plus a host-side deadline | enforced, `Exit::Timeout` (71) |
| linear memory | `ResourceLimiter::memory_growing` | enforced, `Exit::MemoryLimit` (73) |
| table elements | `ResourceLimiter::table_growing` | enforced, `Exit::TableLimit` (74) |
| component instances per store | `ResourceLimiter::instances` | enforced, `Exit::Uninstantiable` (75) |
| native stack | `Config::max_wasm_stack`, 512 KiB, per runtime | enforced; exceeding it traps |
| cores per call | `wasm_threads(false)` and one host thread per call | enforced by construction |
| captured output | the host's own capped stream | enforced, truncation recorded |
| CPU share | -- | **not bounded** |
| aggregate across concurrent runs | the pooling allocator's ceilings only | partial |

**Every run is a tree, and some of these are meters in it.** The host admits each run into
`microbe-core`'s configuration -- the operator at the root, the run beneath it -- so the rows above
are bounds a grant states rather than numbers compared here. Linear memory is the furthest along:
`memory_growing` answers from a `take` against the run's `memory` ceiling and makes no second
comparison, so the bound has one reading and a refused growth takes nothing. Fuel's meter *records*
what a run consumed rather than deciding it, wasmtime trapping inside execution where nothing
host-side can intervene; it becomes a decision as soon as a child's reservation has to come out of
what its parent has left. Elapsed time has no meter, being a deadline against a clock section 7
does not advance here. The theorems are asserted after every run, so a term moved wrongly fails at
the first run that moves it rather than at whichever test someone thought to write.

A refused growth is *recorded* by the limiter rather than reconstructed from a trap message, so
the reason a run ended is a fact the host looked up rather than a string it parsed. The instance
ceiling has no such hook, so it is told apart *structurally*: instantiation is a separate step
from the call, and a failure there is the host refusing the image rather than the guest going
wrong. That is also why it is not a budget -- a component's instance count is fixed when it is
built, so the question is answered before the first instruction and never again.

**The stack ceiling is per runtime, not per run**, because `max_wasm_stack` is engine
configuration. A run executes on a fiber whose stack is that ceiling plus a fixed headroom for
the host code the guest calls into; the two are derived together rather than configured
separately, because wasmtime validates only that the ceiling does not *exceed* the fiber, and a
ceiling equal to it leaves the host nothing and **aborts the process** -- no trap, no exit code.
Measured, not supposed: a 2 MiB ceiling under wasmtime's default 2 MiB fiber killed the test
binary with SIGABRT.

### CPU, precisely

There are three different questions behind "limit the CPU", and they do not have the same answer.

**How much work** is fuel, and it is exact and reproducible.

**How much elapsed time** is the epoch deadline plus the host-side timeout, and it is approximate
by nature.

**What share of the machine** is not bounded at all today, and neither fuel nor epochs can express
it. What is true by construction is that one call occupies one host thread, and the threads
proposal is explicitly off, so a call can never occupy more than one core -- which makes the wall
clock an upper bound on CPU-seconds for a single guest. What is missing is a quota: "this microbe
may use at most a fifth of a core". Two mechanisms could provide it, and neither is built:
`Store::fuel_async_yield_interval` makes the guest yield to the executor every *n* fuel, which lets
the host pace it by sleeping between slices; or the host process sits in a cgroup and lets the OS
do it. The first is in-process and portable, the second is stronger and not the runtime's business.

### What the memory ceiling does not cover

It bounds the guest's linear memory. It does not bound host memory spent on the guest's behalf:
captured output (which has its own cap), the resource table, or compiled code (shared per engine,
and immutable). Nor is there aggregate accounting across concurrent runs -- with the pooling
allocator the pool's own ceilings bound the total, and without it a host running many microbes at
once is responsible for its own arithmetic. Both are worth fixing before anything multi-tenant.



- `Config`: `consume_fuel` (compute) or `epoch_interruption` (process), `max_wasm_stack` with
  `async_stack_size` derived from it, `wasm_backtrace` on for dev builds, pooling allocator
  (`InstanceAllocationStrategy::Pooling` with a `PoolingAllocationConfig`) when a host runs many
  short-lived instances.
- `Store`: `StoreLimitsBuilder` for `memory_size`, `table_elements`, `instances`, `memories`,
  `tables`, via `store.limiter(...)`.
- Output caps on every captured stream, implemented as the host's own stream rather than
  wasmtime's `MemoryOutputPipe`, which traps the guest on overflow. Being verbose is not
  misbehaviour: past the ceiling writes are accepted and dropped, the stream records that it
  truncated, and the run ends normally.
- A wall-clock deadline needs both mechanisms. Epoch interruption is the only thing that can
  preempt a guest spinning in a loop that never yields; an outer host-side timeout is the only
  thing that bounds one blocked inside a host call, where the epoch never gets a chance to fire.
- Limits come from the operator and from the host's conservative profile, never from the manifest
  (D36) -- so there is no author-supplied floor for an operator to be held to.
- `WasiCtxBuilder` takes an injectable wall clock, monotonic clock and RNG, which is the seam for
  a later deterministic *process* mode -- the typed path gets determinism by having no imports
  at all, but a tool that reads the clock could be pinned rather than denied.
- Trust invariants to state explicitly in `docs/`: wasmtime CVEs are a monthly-update dependency
  (several 48.x/47.x patches were sandbox-escape fixes in filesystem path handling), so the
  version must be pinned exactly and bumped deliberately.

## 13. Prior art, and where microbe actually adds something

- **`wasmtime run`** already does much of the program path: `--dir`, `-S` knobs, `--invoke`.
  Being honest about this is important -- for "run a wasip2 CLI tool with one preopened dir",
  the wasmtime CLI suffices. microbe's additions are the image (manifest embedded, content
  addressed), the request-vs-grant verification, refusable brokered tool calls with an audit
  trail, named policy profiles, and a library API meant for embedding.
- **Extism**: the mature plugin framework, but built on its own PDK ABI rather than the
  component model, so no typed WIT interfaces and a thinner capability story. We want
  component-model-native.
- **wasmCloud / Spin**: application platforms with opinions about hosting and networking.
  Heavier than a sandbox primitive.
- **WASI-Virt and `wac`**: complementary, not competing. WASI-Virt encapsulates a virtual
  filesystem *into* the image at build time and strips the host import, so the composed
  component has no fs import at all -- an excellent optional `microbe build` step, and the
  right answer for shipping read-only data with an image. `wac` composes components
  declaratively. Both belong in the build pipeline, neither belongs in the runtime core.

## 14. Deferred: the network, which is `llm` and then `fetch`, and sockets last

Not designed here, on purpose. But the order is settled and the shape is no longer open.

**`llm` comes first, and it is what a microbe needs to drive a model**: a provider-neutral,
OpenAI-compatible endpoint, narrowed along the endpoint and the model, spending `turns` and
`tokens`. It is what makes the microharness of section 1 constructible -- a microbe that owns a
prompt and a state machine, and drives a model until the work is done.

**`fetch` is second, and it is a different thing than it looks.** A harness does not need
retrieval to talk to its model; the host does that. It needs retrieval to *give the model a
tool*. A model emits a tool call and stops -- it executes nothing -- so the fetch is the
microbe's own work, under the microbe's own grant. That is why the two are separate capabilities
and not one: they narrow along different things, an endpoint against an origin set, and an
operator granting a harness its model has no business also granting it the open network. It also
keeps the audit worth reading, which is the argument below.

**What a tool costs is what the capability costs**, so a harness should offer a model only the
tools it could itself execute. `introspect` already hands a run its own capability names, so the
tool catalogue a harness advertises is derivable from what it holds -- which makes "the microbe
is the shell constraining the model" a property of the construction rather than something the
harness author has to remember. Where a harness holds no `fetch`, the model is never offered the
tool and never plans around one.

**What the endpoint can do is the operator's choice, and not something this design polices.**
A grant of `llm` names an endpoint, and whatever that endpoint has always on -- server-side
tools, attached MCP servers, retrieval of its own -- comes with it. That is not a hole in the
grant; it *is* the grant, and choosing the endpoint is the operator's act of narrowing. A rule
here could not hold anyway: a provider may enable a tool by default, by account, or by model,
and a check against an API this design does not control would read as a guarantee while being
whack-a-mole.

**Sockets last, if ever.** What is wanted is retrieval, not connectivity: a request and a
response, which is the shape an MCP tool has.

That is also the form the host can say anything about. A socket-level grant can narrow to an
address and no further, so its audit line reads `connected to 1.2.3.4:443` and an operator
learns nothing about what was done; a retrieval capability's reads `GET
https://api.example.com/v1/x`, which is the thing they wanted to know. Narrowing follows: an
origin set and the methods allowed are both meaningful, where `direction` and `protocol flags`
are a socket's vocabulary rather than a caller's.

What the round still has to decide:

- Whether `fetch` and a web search are one capability or two. They narrow along different things
  -- an origin set against a query -- which argues for two, and the catalogue's bounding rule
  asks whether search is constructible from retrieval. Where the search is the model provider's
  own, the question does not arise: it is inside the endpoint the operator chose.
- Redirects, which are the hole in an origin set: a grant for one origin that follows a redirect
  to another has silently widened. Either the capability does not follow them, or each hop is
  checked, or the grant covers the redirect chain.
- Whether the host implements this over `wasi:http` outbound or over a Rust client behind a
  capability of its own design. The second is no longer the compromise it would have been: a
  narrow capability is host code by section 8b's reasoning, so there is no obligation to express
  it as a standard interface the guest imports.
- DNS as its own decision (`allow_ip_name_lookup`), which only arises if sockets ever do.
- How a *parameterised* grant surfaces in `granted()` introspection without leaking host
  topology to the guest. The filesystem answered this first.

**Listening is a separate question and a later one.** A microbe that is a server -- something
launches it and it accepts connections -- inverts who calls whom, and nothing in the run model
has a shape for a run that outlives its caller and is driven by arrivals. It is not a harder
grant; it is a different lifecycle, and it waits for a design round of its own.

## 14a. `cmd`: running tooling this design does not contain

Two wants sit here, and they are not one thing. A microbe that drives a coding agent must trigger
the project's own tooling -- a test run, a build, a formatter -- in a tree it already holds. And a
microbe that writes another microbe's source must turn it into an image and bring it into being.
The first is a capability; the second is that capability plus a question section 7 owns.

**`cmd` runs host code, and the confinement is the operator's, not this design's.** microbe is
run inside an isolated development container, and that container is the boundary for everything a
command reaches. The capability narrows *which commands may be run*; it does not and cannot
narrow what they touch. This is the same shape as `llm`'s endpoint: what the thing the operator
chose can do comes with choosing it, and a rule here could not hold.

Stating that plainly is the whole of the design work, because the alternative does not exist --
see below. What it costs is set out next, and an operator granting `cmd` is accepting all of it.

### What granting `cmd` gives up

- **The command is not contained by microbe.** It is host code at the host user's privilege,
  held only by whatever the operator put around the whole process.
- **It reaches the container, not the mount.** A run granted `fs=/work:ro` and a command that can
  write has write access to everything in the container. **`cmd` can defeat the other grants in
  its own run**, which no other capability in the catalogue can do, and is the reason it is worth
  a section rather than a row.
- **The audit says what ran, not what it did.** `cargo test` appears in the record; what it read
  and wrote does not, and cannot.
- **A narrow command list is not a narrow grant.** `cargo` is a general interpreter: the evidence
  below is that compiling a crate reads the host by design, with no build script and no
  dependency. So `--grant cmd=cargo` is granting arbitrary execution inside the container, said
  shortly. Where the command is genuinely one program doing one thing, the list means more; the
  capability cannot tell the difference and does not claim to.

What microbe still holds, with `cmd` granted, is everything the guest reaches **directly**: its
imports are still brokered, its mounts are still what it was given, its spends are still metered.
What it stops holding is the claim that those bound the run's *effects*.

### Why inspecting the source cannot substitute

The obvious design is to let a microbe write source and refuse anything whose compilation could
have an effect. It does not survive contact with the compiler. Neither a build script nor a proc
macro is needed to read the host (verified 2026-11-02, not remembered):

```rust
macro_rules! innocuous      { ()          => { include_str!("/etc/hostname") }; }
macro_rules! also_innocuous { ($m:ident)  => { $m!("PATH") }; }
```

That crate compiles with an empty dependency list and prints the host's hostname and the host's
`PATH`, both baked into the artifact at compile time, where the built microbe can read them back
at will. `include_str!`, `include_bytes!`, `#[path]` and `env!` are rustc itself, and
`macro_rules!` hides every one of them from any scan of the source text. Catching them reliably
means inspecting the program after expansion, which means hooking the compiler.

So the restriction cannot be on what the source says. It has to be on what the process running
the compiler can reach.

### What an operator can do about it

Neither of these is microbe's, and both are the operator's to arrange around the container:

1. **Confine the command.** Its only readable filesystem is the tree the microbe holds, with no
   network and a scrubbed environment. `include_str!` then reaches nothing outside it, and a
   build script or a proc macro is held by the same walls rather than needing a rule of its own.
   This is OS-level confinement, and nothing in the algebra can express it from inside -- which
   is why it belongs to whoever runs the container.
2. **A closed crate universe.** Offline, vendored, chosen by the operator. Strictly weaker than
   the first, which already contains anything a dependency could do, but it is decidable with no
   sandbox at all and buys reproducible builds besides.

Where the first is unavailable, a dependency-graph gate is the fallback: `cargo metadata` reports
`"kind":["proc-macro"]` and `"kind":["custom-build"]` over the resolved graph, so refusing either
is decidable. It cannot be an outright ban, because `#[microbe::main]` is a proc macro and
M2.5 makes it the one way a microbe is written. The rule such a gate can state is "only what the
operator installed", which is the closed universe restated.

What survives all of it is exhaustion: wedging the compiler, exhausting memory, looping in const
evaluation, emitting an enormous artifact. Those are quantities metered against a host process,
which makes them the host process's to meter rather than build's.

### A microbe that builds a microbe, and the question section 7 owns

With `cmd`, producing the image is a command like any other, and `microbe build` is the command.
What does not follow is **spawning it**: the spores a run may bring into being are the ones its
launch offered, so a run cannot name an image it has just written.

**The shape that answers this is already drafted**, awaiting the model sections that will carry
it. A build returns a **spore handle**, and a spore
handle *designates without conveying authority* -- unlike a file handle, which designates and
carries its mode. Whether the holder may run what it designates is `spawn`'s decision and only
`spawn`'s, so "may compile untrusted source but never execute it" is a microbe holding the build
capability and not `spawn`, which a manifest and a grant both show.

**Running generated code costs the containment claim nothing**, and the reason is not that the
build is trusted. `effective(child) <= effective(parent)` whatever the child's manifest claims
(T1); every quantity the child spends is charged to the parent (T3); the parent's bounds hold
over the subtree and the parent can terminate it. So the code being generated, arbitrary or
hostile changes none of it: the worst a parent achieves by running what it built is spending its
own budget inside its own authority. A handle may also expire, in which case the spawn fails and
the builder rebuilds.

What is genuinely open is narrower, and section 8b's `spawn` row raises it: that capability
narrows along the names a launch *offered*, and a derived spore has a handle rather than an
offered name. Either holding `spawn` at all is leave to run what one built, or the field has to
say what it means about a spore nobody offered. Until that is ruled, the loop closes through the
operator: a microbe writes a source tree into its mount, `microbe build` turns it into an image,
and a later run is offered that image -- which works today and needs nothing new.

What a `cmd`-holding microbe gains either way is the first want: it can run the project's tests
and read what they said, which is what a coding agent is for.

Throughout this section the `microbe build` *command* of `docs/cli.md` is the operator compiling
a source directory at the operator's own privilege. `cmd` is what lets a microbe invoke it.

## 15. Milestones, each with a testable acceptance criterion

**State is read off the suite and the tree, never off this list.** A milestone is done when its
acceptance criterion is a passing test. A milestone whose *shape* exists -- an enum, a fixture, a
crate -- but whose behaviour does not is **not** done, and three entries below say so by name,
because each had shipped a shape with nothing behind it and this list claimed otherwise.

### Done

- **M0 toolchain spine.** `rustup target add wasm32-wasip2`; the durable dependencies are the
  `wasmparser`/`wasm-encoder` crates, with `wasm-tools` only as an independent oracle. *Shown by*
  `microbe-fixtures`, which builds every fixture with plain cargo, and by `inspect` reading an
  image's real import list out of the binary.
- **M1 the typed path.** Reflection, the WAVE and JSON codecs, fuel limits, determinism config.
  *Shown by* `compute.rs`: a non-trivial signature round-trips through both encodings, both decode
  to the same call, and two identical runs agree **down to the instruction count**.
- **M3 the program path.** `wasi:cli` plumbing, stdio modes, exit codes, epoch deadlines, output
  caps. *Shown by* `process.rs` and `cli.rs`: a guest behaves like a program in a pipeline, each
  way the host stops it has its own exit code (70 trap, 71 wall, 72 fuel, 73 memory, 74 table,
  75 would not instantiate), and captured output truncates at its ceiling without killing the
  guest. Every ceiling is reached by a real component, including the three that used to be
  argued for rather than shown: a stock guest's *initial* table is refused below a few hundred
  entries, an instance ceiling answers before the first instruction, and the depth a guest
  reaches scales with the runtime's stack.

### Partly done, with what is missing named

- **M2.5 guest ergonomics.** **There is one way to write a microbe:**
  `#[microbe::main]` on an ordinary Rust function, covering every row of the shape table.
  The signature decides the presentation and the author writes no WIT, no bindings and no
  dispatch. `microbe::guest` is the rest of the SDK: `granted`/`allowances`/`image-digest` and a
  real numeric `exit`. It generates from the one `wit/` and ships the result as Rust, so an
  author outside this repo reaches `microbe:abi` without a copy of the WIT -- which the
  fixtures and `examples/redact` prove by carrying no `wit/` of their own.

  `#[main]` knows the scalars, `String`, `Vec<T>`, `Option<T>`, `Result<T, E>` and the three
  stream handles, and maps a snake_case parameter to the kebab-case name a JSON caller keys on.
  The streaming row is **routed** to `microbe:abi/tool` rather than derived, because an inline
  world resolves a `use wasi:io/streams` only against WIT on disk beside the crate being
  compiled, which is the author's; `export_filter!` is that export and no longer a second road.
  A record or a variant is **refused with a compile error naming `wit_bindgen::generate!`**,
  because a macro that half-maps a type is worse than one that points at the thing that does.

  **Missing:** the three *typed* fixtures still carry a hand-written `wit/` each, which is right
  -- those are their own packages, not ours. And the SDK finds the WIT by relative path, so it
  is usable by path or git dependency and not yet publishable; that is packaging, and waits with
  M5.
- **M4 the broker.** The environment is granted by name; profiles and `--trace-caps` work; every
  check is audited with the reason it was refused; and `microbe:abi/introspect` lets a run ask
  what it holds, answered from the same policy every other check goes through so the two cannot
  disagree. Deny modes are gone: see M6c.

  ~~`log`~~ **is struck**, interface and all. It appeared nowhere in the decision record -- only
  here, as *"the first brokered capability, and the M4 proof of the pattern"*. A capability whose
  stated purpose is to demonstrate a mechanism is one nobody asked for, and the pattern will be
  proven by the first capability that does a job. Diagnostics go to stderr, which is `stdio`.

  **`stdio` stays one capability.** Splitting it into stdin, stdout and stderr was considered and
  declined as over-granular: the case it would serve, a filter that may write but must not read,
  has not come up, and three capabilities where one will do is surface to carry forever.

### Next, in order

- ~~**M9 `files`.**~~ **Done.** One named file handed to a run, with no directory to resolve a
  path in -- the common case a bind mount is too heavy for. A capability of its own rather than a
  way of writing `fs`, because a run told it holds `fs` would reasonably expect a namespace.

  The constraint that shaped it: **WASI p2 has no pre-opened file.** `get-directories` is the
  only preopen it offers, so a guest's only route to a file descriptor is opening a path under a
  directory. The host therefore makes a directory holding the granted file as a hardlink -- not a
  symlink, which the sandbox refuses to follow out of a preopen, as `tests/containment.rs`
  shows. Read-only follows from the same mechanism: a guest that replaced the file rather than
  rewriting it would decouple the link and leave the original untouched.

  The run record carries both halves -- the grant that names the host path and the input that
  says where the guest found it -- so an audit says which file was handed over and what the run
  called it.

- ~~**M7 clocks and randomness become capabilities.**~~ **Done.** `wall-clock`,
  `monotonic-clock` and `random`, granted by name like any other. **Withheld, they answer with
  nothing** -- a clock frozen at the epoch, a fixed stream of bytes -- rather than their
  interfaces going unlinked, so there is one rule for every capability instead of a list of which
  one fails how. Two consequences: a run granted neither clock nor randomness is reproducible,
  and no capability implies another, since `std::fs` imports the wall clock for file timestamps
  and a run granted a directory with no clock reads real files whose timestamps are constant.

- ~~**M6a the filesystem.**~~ **Done.** Stock `wasi:filesystem` gated by preopens, one mount per granted path
  prefix, with a mode per mount. The algebra is already there and already proved over: the
  readable and the writable set are both `Universe::Paths` in `microbe-core`, each over the roots
  the launch mounts, and the mode is which of the two a path appears in rather than a value of its
  own. What is missing is only the host half. *Done when* a microbe granted one
  directory rewrites a file in it, cannot see a sibling directory, and cannot write through a
  read-only mount -- each refused with the field named.
- ~~**M6b `--grant`.**~~ **Done, as `--dir`.** A general grant syntax, since `--profile pure|tool` plus `--env` does not
  extend past three capabilities and a filesystem grant is parameterised. *Done when* the same
  image runs under two different mount grants from the command line alone, and an unparseable
  grant is refused before anything runs.
- ~~**M6c deny-mode.**~~ **Struck, and the enum deleted with it.** A microbe cannot reach a
  capability it was not granted: without the grant there is no preopen, so the directory does not
  exist for it, and an interface the host never wired fails instantiation. Those are the boundary
  itself. A trap mode would only change what a refusal *feels* like, having no authority to add,
  and a `pub` field that promises to kill a run and does not is worse than no field. Section 13's
  L1 stays as the description of a stub-and-trap enforcement should one ever be needed.

### After that

- ~~**M2 image and manifest.**~~ **Done.** `microbe.toml`, the custom-section
  codec, `microbe build`, `microbe inspect` showing the declaration against the binary's real
  imports, and a launch that refuses an undeclared variable. A manifest declares **capabilities**
  rather than interface ids, because an author listing interfaces would be listing what `std`
  imports on their behalf. The check runs at *build* rather than at load, which is earlier and is
  where the author can still fix it. Both halves of the declaration are now enforced at
  admission: a capability marked required and withheld refuses the launch, and one granted that
  the manifest never asks for is refused rather than wired to code that cannot reach it. The AOT
  cache is not owed -- it is declined, with the measurement, in section 8.

  One wart in that check: `args` and `env` both map to `wasi:cli/environment`, so it cannot tell
  them apart. Section 6 says why the host gates the standard interface anyway, and why the
  runtime decision is still exact.

- **M8 the run record.** Not on this list when it was written; `docs/cli.md` has it.
  `microbe run --record` writes down what a run was given, what it then asked for and what was
  decided, and how it ended. **It is an audit artifact and nothing more.**

  It was more: there was a `microbe replay` that reran a record and compared the result, and a
  `reproducible` flag computed from the grant. Both are struck, and the reasoning is worth
  keeping because it decides the shape of anything proposed in their place.

  A flag claiming a run can be repeated cannot be checked. It can only be computed from the
  grant, and a run granted no clock and no generator can still read a directory whose files have
  changed, an input the record does not hold, or a spore whose image was replaced -- so the
  document would assert something about the world while computing something about the grant,
  and mislead exactly the reader who trusts it. The grant is a fact and belongs in the file;
  the conclusion is the reader's.

  Rerunning fails the same way from the other end. It verifies hardest where verification is
  cheapest -- a microbe granted nothing is deterministic by construction, and needs no record to
  say so -- and cannot help where one would actually want it, a run that touched the world. That
  gap widens with every capability: `fetch` would need its responses recorded, `fs` its file
  contents, an embedder's capability its own. **Recording what a run read is a different product
  and a standing overhead on every capability**, and R3 asks only for reproducible results
  *where the conditions for determinism hold*, which the capability model already delivers for
  free.

  What the command was really guarding is kept as a property instead: a record must describe the
  run that made it, which is a round trip over the document rather than a rerun of the guest.
  Both defects it ever caught -- a forgotten spore set, a forgotten spawn bound -- were records
  that did not describe their run, and both are caught by asserting the record's contents.
- **M3b entry points.** **Done, and simpler than planned.** There are no flavors: `microbe run`
  resolves one function and presents it by its signature (section 11). `wasi:cli/run` and
  `microbe:abi/tool` are rows of that table rather than branches in the host, so a pure typed
  function now runs on a pipe and `Face`, `Rung`-as-dispatch, `--as`, `is_filter` and
  `run_filter` are all gone -- the last of them 177 lines that the generic call replaced.
  *Shown by* `projection.rs`, which drives all four shapes through one function across three
  images, and by `one_function.rs`, whose fixture exports exactly one thing.

  Building it turned up two facts that reading the docs would not have given. A component's type
  spells a handle as `Own(Uninstantiated { index })` until it is instantiated, so a shape cannot
  be told from resource identity before the call -- the order is held to afterwards, where it
  resolves to the host type and getting it wrong is a sentence rather than a stream flowing
  backwards. And `Val::Resource` carries a WASI stream through the plain dynamic call, which is
  what let the bindgen path go.

  It also turned up a guest bug that only scale finds: a WASI output stream says how much it
  will take and writing past that traps, so the fixture honours `check-write` instead of pushing
  a 64 KiB read straight into a write. A non-streaming shape never hit it because the `streams`
  fixture reads in 4 KiB.

- **M3b multi-parameter from a pipe.** **Done.** The last row of the table: one JSON document on
  stdin, matched after the blessed rows so a `string` parameter still takes a plain line, and
  the feed decides the dialect both ways. *Shown by* `projection.rs`. Driving it turned up two
  defects reading would not have: input was never read for the new row at all, and a bad
  invocation was reported as a stopped run with a ceiling's exit status, because arguments were
  built inside the call rather than before it.

- **M3b piping in process.** **Done.** `Runtime::run_pipeline` joins the stages and runs live
  pipes between them, so a pipeline carries more than the host would hold and more than the
  output ceiling would allow -- `pipeline.rs` puts 4 MiB through a 64 KiB buffer, which can only
  cross if both guests are running. The blocker was concurrency, not streams, and the close
  turned out to be the hard part: tokio's simplex gives no end-of-input on a dropped writer.
  There is no CLI form and will be none: the shell composes processes and `run_pipeline`
  composes in code, and a third road would spell per-stage grants in an argument list.
- **M5 packaging.** `wkg oci` push/pull round-trip, digest stability, "build here, run there".
  **Deferred, noted rather than dropped.** An image is a single wasm blob, so this needs no
  bespoke format and no registry work -- it becomes worth doing when microbes move between
  machines or people, which nothing does yet. It also unblocks publishing the guest SDK, which
  today finds the WIT by relative path.
- **M5b the tree.** **Delegation is built; the service-call half is not.** A microbe holding
  `spawn` names a spore the launch offered, hands on part of what it holds, and joins the result
  -- and a child is a run in its parent's tree rather than a tree of its own, so what it consumes
  is consumed where its parent can see it. What that makes true: a parent cannot hand on
  authority it does not hold, cannot give a child a wider narrowing than its own, and cannot get
  more memory by delegating, two children drawing on one pool rather than each receiving the
  bound. `spawn.runs-spawned` bounds how much delegating a subtree may do and `spawn.live-runs`
  how much of it may exist at once, both unbounded unless an operator says otherwise (D8).

  **A parent narrows within what it holds, in the spelling an operator uses.** `open` takes
  `CAP[=ARG]` entries, read by the capability's own `grant` -- so a run granted a directory
  read-write hands its child `fs=/data:ro` and the child's write is refused, and a run granted
  three environment variables hands on one. There is no second narrowing algebra and no second
  parser on this edge: the operator-to-root edge and the parent-to-child edge are one mechanism
  applied twice, and a grant legal on the command line is legal here. A narrowing token also
  carries the *offer* it narrows -- a mount, a file -- because a restriction naming a
  subdirectory with no mount under it would grant authority over nothing; section 8a's `offer`
  is where a capability says what its tokens hand over.

  **A child runs from `start`, and `join` waits for it.** Two guests make progress together,
  cooperatively: a child runs whenever its parent is at an await, which is every host call the
  parent makes. The model does not say when a guest makes progress, but a `start` that returned
  and left the child idle would make the operation's own promise false -- a parent that starts
  two before joining either would have delegated nothing. One tree and one set of meters serve
  both, so two children drawing on one pool is the same claim whether they draw in turn or at
  once. *Shown by* `orphan`, which starts a child, never joins it, and watches a directory both
  hold for what the child writes -- the one arrangement that can tell a started child from a
  deferred one, since a parent that joins what it starts cannot.

  Two things are owed:

  - **A second `start` is refused here and permitted by the model.** Section 7 guards `start` on
    G10 alone, so a second one overwrites the arguments outstanding -- which a mock guest can
    answer and a real one cannot, there being no restarting a guest already executing. The host
    takes the narrow reading and answers `failed`. What would settle it is a ruling on whether
    `start` on a working run is legal at all.
  - **The service-call half**: full charging on a call to a provider, every account on the path
    charged, and the audit naming which account ended a run. That is the other edge kind, and
    untouched.

### Not now

`fetch` and web search per section 14 -- which wait on `llm`, the capability that section now
puts first -- a microbe that listens per the same section, `cmd` per section 14a, the interactive
`prompt` deny mode, a WASI-Virt build step, the p3 migration spike.

## 16. Test strategy

Fixtures are **real compiled components**, never mocks of the runtime: a stand-in that differs
in type from the real thing hides exactly the bugs this framework exists to prevent. The
harness compiles `fixtures/*` to `wasm32-wasip2` and caches by content hash.

Cases that must exist and must be seen to fail before they pass:

- imports exceed declared requests -> load refused.
- a denied capability call -> typed `denied`, no side effect observable, guest continues.
- a capability that was not granted -> no preopen, no wired import, nothing to reach for. Where
  a signature has no way to say no -- a clock, a streaming shape's ends -- the empty state instead,
  and the call still well formed.
- every shape under one grant -> the same audit. The entry point is how a microbe is driven
  and must not be where its authority is decided.
- every ceiling -> its own documented outcome, reached by a real component rather than by
  calling the limiter directly: fuel, wall clock, memory, table size, instance count, and the
  depth the runtime's stack allows.
- compute memoization refuses to engage on a non-empty import set.
- captured-output cap -> defined truncation, bounded host memory.

## 17. Risks

- **Monthly wasmtime majors.** Pin exactly and budget for a routine bump. Nothing is cached
  across one, since there is no AOT cache (section 8).
- **p2 -> p3 migration.** Keep host I/O behind our own traits; expect the `stream<T>`/`future<T>`
  rewrite to touch the program path's plumbing and nothing else.
- **Toolchain version skew is structural, not transient.** A guest's WASI version is whatever
  its compiler emitted, and the host's is whatever wasmtime ships; the two will keep drifting
  apart between releases. Every name comparison in the host has to stay version-tolerant, and M2's
  manifest-against-imports check is where getting that wrong would silently reject valid images.
- **A `.cwasm` cache would be trusted input**, which is why there is not one.
  `Component::deserialize_file` is `unsafe` because it trusts the artifact. Should the cache
  ever be built: per-user directory, never populated from a download, keyed by wasmtime version
  and config hash (section 8).
