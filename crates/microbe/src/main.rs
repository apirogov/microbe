//! The `microbe` command: a thin front end over the `microbe` library, built with the `cli` feature.
//!
//! Everything here is argument parsing and presentation. Any decision worth making -- what an
//! image is allowed to reach, how a value is decoded, why a run stopped -- belongs to the
//! library, so that a program embedding microbe gets exactly what this command gets.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use microbe::manifest::Manifest;

use clap::{Parser, Subcommand, ValueEnum};
use microbe::caps::{self, file_from, mount_from};
use microbe::policy::Verdict;
use microbe::process::Offers;
use microbe::{
    ComputeRequest, Entry, Exit, Image, Limits, Policy, ProcessRequest, Runtime, SporeOffer, Stdin,
    Stdout, TypedRequest, value,
};
// The host speaks wasmtime's error type, which is anyhow-compatible in everything but the trait
// path. Using it here too keeps one error type across the whole project.
use wasmtime::Result;
use wasmtime::error::{Context as _, bail, format_err};

#[derive(Parser)]
#[command(
    name = "microbe",
    version,
    about = "Run WebAssembly components as sandboxed executables under brokered authority",
    long_about = "A microbe image is one WebAssembly component. This command decides what it can \
                  reach: nothing is ambient -- no clock, no files, no streams, not even an \
                  environment variable -- unless a grant says so. What is withheld answers with \
                  nothing: no preopens, an empty environment, a clock frozen at the epoch."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build a microbe from a source directory: compile it, then stamp its manifest into it.
    ///
    /// The directory holds `Cargo.toml` and `microbe.toml` side by side. What comes out is one
    /// `.wasm` file that is both a plain component and a microbe image.
    Build {
        /// The source directory. Defaults to the current one.
        #[arg(default_value = ".")]
        dir: PathBuf,
        /// Where to write the image. Defaults to `<name>.wasm` beside the manifest.
        #[arg(long, short)]
        out: Option<PathBuf>,
        /// Compile without optimisation, for a faster edit-run loop.
        #[arg(long)]
        debug: bool,
    },

    /// Show what an image is: its identity, its maximum authority, and what it can do.
    Inspect { image: PathBuf },

    /// List the capabilities this host brokers, and how a grant of each is spelled.
    ///
    /// Asked of the registry rather than written down, so it cannot drift from what the host
    /// really offers -- including a capability an embedder added that this command never
    /// heard of.
    Capabilities,

    /// Call a typed function with no authority at all.
    ///
    /// Refused unless the image imports nothing, which is what makes the answer reproducible.
    Call {
        image: PathBuf,
        /// `interface#function`, or just `function` for a root export. The version is optional.
        entry: String,
        /// One WAVE-encoded value per parameter, in order: 'count("hello")' takes '"hello"'.
        args: Vec<String>,
        /// Read a single JSON value instead: an object keyed by parameter name, or an array.
        #[arg(long, value_name = "JSON")]
        json: Option<String>,
        /// How to print the result.
        #[arg(long, value_enum, default_value_t = Format::Wave)]
        format: Format,
        /// Report instructions consumed and elapsed time on stderr.
        #[arg(long)]
        stats: bool,
        #[command(flatten)]
        grants: GrantArgs,
        #[command(flatten)]
        limits: LimitArgs,
    },

    /// Run an image as a program or a filter, with granted streams, arguments and environment.
    Run {
        image: PathBuf,
        /// Which function to drive, as `interface#function`. Left out, the image's manifest
        /// decides, then an export called `main`, then the only export there is.
        #[arg(long, value_name = "ENTRY")]
        entry: Option<String>,
        #[command(flatten)]
        grants: GrantArgs,
        /// Write a record of the run: what ran, what it was given, and whether it can be run
        /// again to the same effect.
        #[arg(long, value_name = "FILE")]
        record: Option<PathBuf>,
        /// Capture the guest's output instead of letting it share this terminal.
        #[arg(long)]
        capture: bool,
        #[command(flatten)]
        limits: LimitArgs,
        /// Arguments for the guest, after `--`.
        #[arg(last = true)]
        args: Vec<String>,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Wave,
    Json,
}

/// Everything a grant is made of.
///
/// Shared by every command that runs a guest, because the authority question does not change
/// with the entry point: a typed function is granted, audited and bounded exactly as a program
/// is. One definition, so a capability cannot be reachable from one command and not another --
/// which it was, when `call` had no grant flags at all and a typed microbe with imports could
/// therefore not be run.
#[derive(clap::Args, Clone)]
struct GrantArgs {
    /// What to start from. `tool` gives streams and arguments; `pure` gives nothing. The
    /// default is the command's: `run` starts from `tool`, `call` from `pure`.
    #[arg(long, value_enum)]
    profile: Option<Profile>,
    /// Grant a capability, as `CAP` or `CAP=ARG`. Repeatable. `microbe capabilities` lists
    /// what this host brokers and what each takes. Withheld, each answers with nothing: no
    /// preopens, an unset name, a clock frozen at an instant you choose.
    #[arg(long = "grant", value_name = "CAP[=ARG]")]
    grant: Vec<String>,
    /// Grant and set an environment variable, as `NAME=VALUE`. Repeatable.
    #[arg(long = "env", value_name = "NAME=VALUE")]
    env: Vec<String>,
    /// Grant one variable and take its value from this command's own environment. Repeatable.
    #[arg(long = "pass-env", value_name = "NAME")]
    pass_env: Vec<String>,
    /// Grant a directory, as `HOST[:GUEST][:ro|rw]`. Repeatable. The guest sees `GUEST`, or
    /// the host path's own last component under `/`, and nothing of where it really is.
    #[arg(long = "dir", value_name = "HOST[:GUEST][:ro|rw]")]
    dir: Vec<String>,
    /// Grant one file, as `HOST[:GUEST]`. Repeatable. Read-only: somewhere to write is a
    /// directory, which is `--dir`. The guest sees `GUEST`, or `/` and the file's own name,
    /// and nothing beside it.
    #[arg(long = "file", value_name = "HOST[:GUEST]")]
    file: Vec<String>,
    /// Offer a spore this run may spawn, as `NAME=PATH`. Repeatable. Offering is not granting:
    /// a run still needs `--grant spawn`, and can then name only what was offered here.
    #[arg(long = "spore", value_name = "NAME=PATH")]
    spore: Vec<String>,
    /// What a WITHHELD wall clock reports, as seconds since the epoch. Refused together with
    /// `--grant wall-clock`, which would be two answers to one question.
    #[arg(long, value_name = "EPOCH_SECONDS")]
    clock_at: Option<u64>,
    /// What a WITHHELD generator is seeded from. Refused together with `--grant random`.
    #[arg(long, value_name = "N")]
    seed: Option<u64>,
    /// Report every capability check and its verdict on stderr.
    #[arg(long)]
    trace_caps: bool,
}

#[derive(Clone, Copy, ValueEnum)]
enum Profile {
    Pure,
    Tool,
}

#[derive(clap::Args)]
struct LimitArgs {
    /// Linear memory ceiling, e.g. 64MiB.
    #[arg(long, value_name = "SIZE", value_parser = parse_size)]
    memory: Option<usize>,
    /// Wall-clock budget, e.g. 5s or 200ms.
    #[arg(long, value_name = "DURATION", value_parser = parse_duration)]
    wall: Option<Duration>,
    /// Instruction budget. Deterministic, unlike the wall clock.
    #[arg(long, value_name = "N")]
    fuel: Option<u64>,
    /// Byte ceiling on each captured output stream, e.g. 16MiB.
    #[arg(long, value_name = "SIZE", value_parser = parse_size)]
    output: Option<usize>,
    /// How many runs this one may spawn, cumulatively over its whole subtree. A budget: it does
    /// not come back when a child ends, so a chain of depth k costs k however few are alive.
    #[arg(long, value_name = "N")]
    spawns: Option<u64>,
    /// How many runs may be alive at once beneath this one, counting it. A ceiling: a slot comes
    /// back when a run ends. Because a parent outlives its children this bounds depth too.
    #[arg(long = "live-runs", value_name = "N")]
    live_runs: Option<u64>,
}

impl LimitArgs {
    fn resolve(&self) -> Limits {
        let mut limits = Limits::default();
        if let Some(memory) = self.memory {
            limits.memory = memory;
        }
        if let Some(wall) = self.wall {
            limits.wall = wall;
        }
        if self.fuel.is_some() {
            limits.fuel = self.fuel;
        }
        if let Some(output) = self.output {
            limits.output = output;
        }
        // Silence stays unbounded (D8) rather than taking a default, as it does for fuel: a tree
        // nobody bounded is the normal case, and an operator who wants one bounds it.
        if self.spawns.is_some() {
            limits.spawns = self.spawns;
        }
        if self.live_runs.is_some() {
            limits.live_runs = self.live_runs;
        }
        limits
    }
}

fn parse_size(text: &str) -> Result<usize, String> {
    // `ByteSize`'s parse error is already a message.
    let size: bytesize::ByteSize = text.parse()?;
    usize::try_from(size.as_u64()).map_err(|_| format!("{text} does not fit in memory"))
}

fn parse_duration(text: &str) -> Result<Duration, String> {
    humantime::parse_duration(text).map_err(|e| e.to_string())
}

fn main() {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => std::process::exit(code),
        Err(err) => {
            eprintln!("microbe: {err:#}");
            std::process::exit(64);
        }
    }
}

fn run(cli: Cli) -> Result<i32> {
    let runtime = Runtime::new().context("starting the runtime")?;
    match cli.command {
        Command::Build { dir, out, debug } => build(&runtime, &dir, out.as_deref(), debug),

        Command::Inspect { image } => {
            let manifest = microbe::manifest::extract(&std::fs::read(&image)?).ok();
            let image = load(&runtime, &image)?;
            inspect(&runtime, &image, manifest.as_ref())?;
            Ok(0)
        }
        Command::Capabilities => {
            // Built rather than assumed: "what does this host broker" is a question about a
            // host, and asking the default catalogue instead would answer for a different one
            // the moment anybody adds a capability.
            let runtime = Runtime::new()?;
            let registry = runtime.registry();
            for cap in registry.iter() {
                let spelled = match cap.syntax() {
                    Some(arg) => format!("--grant {}={arg}", cap.name()),
                    None => format!("--grant {}", cap.name()),
                };
                println!("{:<34} {}", spelled, cap.about());
                println!("{:<34} gates {}", "", cap.gates().join(", "));
            }
            Ok(0)
        }
        Command::Call { image, entry, args, json, format, stats, grants, limits } => {
            let path = image;
            let manifest = microbe::manifest::extract(&std::fs::read(&path)?).ok();
            let image = load(&runtime, &path)?;
            let argv0 = stem(&path);
            call(
                &runtime,
                &image,
                CallArgs {
                    entry,
                    args,
                    json,
                    format,
                    stats,
                    grants,
                    limits: limits.resolve(),
                    argv0,
                    manifest,
                },
            )
        }
        Command::Run { image, entry, grants, record, capture, limits, args } => {
            let path = image;
            let manifest = microbe::manifest::extract(&std::fs::read(&path)?).ok();
            let image = load(&runtime, &path)?;
            let argv0 = stem(&path);
            process(
                &runtime,
                &image,
                RunArgs {
                    argv0,
                    grants,
                    entry,
                    record,
                    capture,
                    limits: limits.resolve(),
                    args,
                    manifest,
                },
            )
        }
    }
}

fn load(runtime: &Runtime, path: &Path) -> Result<Image> {
    runtime.load_file(path).with_context(|| format!("loading {}", path.display()))
}

/// One reactor for every flavor. Wasmtime's WASI implementation is built on tokio, and inherited
/// stdio needs its blocking pool, so this is multi-threaded even for a single call.
fn reactor() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format_err!("{e}"))
        .context("starting the async reactor")
}

/// Compile a source directory for `wasm32-wasip2` and stamp its manifest into the result.
///
/// Cargo does the compiling, because it is already the thing that knows how: a microbe is an
/// ordinary Rust program and the only unusual part is the target. What this adds is the manifest,
/// and the check that the binary does not ask for more than the manifest declared -- caught here,
/// at build time, rather than at someone else's launch.
fn build(runtime: &Runtime, dir: &Path, out: Option<&Path>, debug: bool) -> Result<i32> {
    let manifest_path = dir.join("microbe.toml");
    let text = std::fs::read_to_string(&manifest_path)
        .with_context(|| format!("reading {}", manifest_path.display()))?;
    let manifest = Manifest::from_toml(&text).map_err(|e| format_err!("{manifest_path:?}: {e}"))?;

    let profile = if debug { "debug" } else { "release" };
    let mut cargo = std::process::Command::new(std::env::var("CARGO").unwrap_or("cargo".into()));
    cargo.current_dir(dir).args(["build", "--target", TARGET]);
    if !debug {
        cargo.arg("--release");
    }
    let status = cargo.status().with_context(|| "running cargo")?;
    if !status.success() {
        bail!("cargo failed to build {}", dir.display());
    }

    // A `bin` crate keeps its package name; a `cdylib` gets the crate name with underscores.
    // Both are legitimate microbes, so accept either spelling rather than dictating the shape.
    let built = dir.join("target").join(TARGET).join(profile);
    let stem = manifest.microbe.name.clone();
    let candidates = [
        built.join(format!("{stem}.wasm")),
        built.join(format!("{}.wasm", stem.replace('-', "_"))),
    ];
    let component = candidates
        .iter()
        .find(|p| p.is_file())
        .ok_or_else(|| format_err!("built nothing called {stem}.wasm in {}", built.display()))?;

    let bytes = std::fs::read(component)?;

    // The check the manifest exists for, made where the author can still fix it. Imports are read
    // from the binary, so a manifest that claims less than the code does is caught here and a
    // manifest that claims more is the author's business -- declaring is not acquiring.
    let compiled = runtime.load(&bytes).context("the component cargo produced is not loadable")?;
    // Asked of this host's registry, so a capability an embedder added is covered too.
    let registry = runtime.registry();
    let undeclared = manifest.undeclared(compiled.imports(), |i, d| registry.covers(i, d));
    if !undeclared.is_empty() {
        bail!(
            "{} imports {} interface(s) its manifest does not request:\n  {}\n\
             add them to [requests].capabilities, or stop importing them",
            component.display(),
            undeclared.len(),
            undeclared.join("\n  ")
        );
    }

    let image = microbe::manifest::embed(&bytes, &manifest).map_err(|e| format_err!("{e}"))?;
    let out = out.map(Path::to_path_buf).unwrap_or_else(|| dir.join(format!("{stem}.wasm")));
    std::fs::write(&out, &image).with_context(|| format!("writing {}", out.display()))?;

    println!("built     {}", out.display());
    println!(
        "requests  {} capability/ies, {} variable(s)",
        manifest.requests.capabilities.len(),
        manifest.requests.env.len()
    );
    Ok(0)
}

const TARGET: &str = "wasm32-wasip2";

fn presentation(p: &microbe::shape::Projection) -> String {
    use microbe::shape::Feed;
    match p.feed {
        Feed::Nothing => "it does its own reading and writing, like a unix command".into(),
        Feed::Text => "stdin is its argument, its result is stdout".into(),
        Feed::Bytes => "stdin is its argument as bytes, its result is stdout".into(),
        Feed::Streams => "it is handed its three ends and streams through them".into(),
        Feed::Json => "stdin is a JSON object of its parameters, its result is JSON".into(),
    }
}

fn inspect(runtime: &Runtime, image: &Image, manifest: Option<&Manifest>) -> Result<()> {
    println!("image     sha256:{}", image.digest_hex());

    // What the author declared, where there is a manifest. This is the line an operator reads
    // before running something: the binary's import list is the ceiling, and the manifest is what
    // the author says they need of it.
    if let Some(m) = manifest {
        println!("microbe   {} {}", m.microbe.name, m.microbe.version);
        // Required is marked and optional is not, because the two are different questions for
        // whoever is about to grant: withholding an optional one leaves a working microbe with
        // less of itself, and withholding a required one means there is no run to have.
        let caps: Vec<String> = m
            .requests
            .capabilities
            .iter()
            .map(|(c, r)| if r.required { format!("{c} (required)") } else { c.clone() })
            .collect();
        println!(
            "asks for  {}",
            if caps.is_empty() { "nothing".to_string() } else { caps.join(", ") }
        );
        for (name, req) in &m.requests.env {
            let note = match (&req.default, req.required) {
                (_, true) => "required".to_string(),
                (Some(d), _) => format!("default {d:?}"),
                _ => "optional".to_string(),
            };
            println!("            ${name} -- {note}");
        }
    }

    // The binary's own import list, which is the ceiling whatever a manifest says. Always called
    // `imports`, so that `asks for` means a declaration and nothing else.
    match image.imports() {
        [] => println!("imports   nothing -- there is no authority to grant it"),
        imports => {
            println!("imports   {} interfaces (its maximum authority)", imports.len());
            for name in imports {
                println!("            {name}");
            }
        }
    }

    let funcs = runtime.exported_funcs(image);
    if funcs.is_empty() {
        println!("offers    nothing callable");
        return Ok(());
    }
    // What a bare `microbe run` would do: which function it resolves to, and how that
    // function's own signature says to present it. Worked out here rather than left to the
    // reader, because an image exporting several makes the choice a real one.
    match microbe::entry::resolve(runtime, image, manifest, None) {
        Ok(entry) => {
            let how = runtime
                .signature(image, &entry)
                .ok()
                .and_then(|s| microbe::shape::project(&s))
                .map_or_else(
                    || "named arguments -- `microbe call` drives it".to_string(),
                    |p| presentation(&p),
                );
            println!("runs      {entry} -- {how}");
        }
        // The refusal already says what is missing and lists the exports, so shortening it
        // would only make the reader run `run` to find out.
        Err(why) => println!("runs      nothing by default -- {why}"),
    }
    let mut current: Option<&str> = None;
    for func in &funcs {
        let iface = func.interface.as_deref();
        if iface != current {
            match iface {
                Some(name) => println!("  {name}"),
                None => println!("  (root)"),
            }
            current = iface;
        }
        println!("    {}", func.render());
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
struct CallArgs {
    entry: String,
    args: Vec<String>,
    json: Option<String>,
    format: Format,
    stats: bool,
    grants: GrantArgs,
    limits: Limits,
    argv0: String,
    manifest: Option<Manifest>,
}

/// Rung 3: a typed function, by name.
///
/// **Which path is the image's to decide, not a flag's.** An image that imports nothing is run
/// as a pure computation -- the absence of authority is checked against the binary, so the
/// answer is reproducible and there is nothing to broker. Any other image is run with its
/// authority brokered, exactly as `run` brokers it. Ordinary Rust cannot hold to an empty
/// import set, so a typed microbe written normally takes the second path, and before it had
/// neither: `run` refused it for exporting no entry point either rung knew, and `call` refused
/// it for importing something.
fn call(runtime: &Runtime, image: &Image, spec: CallArgs) -> Result<i32> {
    let CallArgs { entry, args, json, format, stats, grants, limits, argv0, manifest } = spec;
    let entry = Entry::parse(&entry)?;
    let signature = runtime.signature(image, &entry)?;

    let args = match json {
        Some(text) => {
            if !args.is_empty() {
                bail!("--json replaces the positional WAVE arguments; pass one or the other");
            }
            let parsed: serde_json::Value =
                serde_json::from_str(&text).map_err(|e| format_err!("parsing --json: {e}"))?;
            value::args_from_json(&signature, &parsed)?
        }
        None => value::args_from_wave(&signature, &args)?,
    };

    let started = std::time::Instant::now();
    // Both paths report the instructions they consumed. The compute path once kept only its
    // results, so `--stats` said "unmetered" for exactly the calls it is most useful on.
    let (results, run, fuel_used) = if image.imports().is_empty() {
        let req = ComputeRequest { entry, args, limits: limits.clone() };
        let out = reactor()?.block_on(runtime.call(image, req))?;
        (out.results, None, out.fuel_used)
    } else {
        // `pure` by default: `call` has always meant a function with no authority, and a
        // typed microbe that needs some should have to say so rather than inherit `run`'s.
        let run = grants.request(
            runtime,
            Profile::Pure,
            manifest.as_ref(),
            &limits,
            Invocation { argv0, args: Vec::new(), capture: false },
        )?;
        let out =
            reactor()?.block_on(runtime.run_typed(image, TypedRequest { entry, args, run }))?;
        let fuel_used = out.run.fuel_used;
        (out.results, Some(out.run), fuel_used)
    };
    let elapsed = started.elapsed();

    if let Some(run) = &run {
        grants.trace(runtime, &run.audit);
        // A call that did not return has no results to print, and saying why beats printing
        // nothing.
        if run.exit != Exit::Ok {
            report_stop(&run.exit, &limits);
            return Ok(run.exit.code());
        }
    }

    match format {
        Format::Wave => {
            for text in value::results_to_wave(&results)? {
                println!("{text}");
            }
        }
        Format::Json => println!("{}", value::results_to_json(&results)?),
    }

    if stats {
        let fuel = fuel_used.map(|f| f.to_string()).unwrap_or_else(|| "unmetered".to_string());
        eprintln!("microbe: {fuel} instructions, {:.1?}", elapsed);
    }
    Ok(0)
}

/// The image's own name, which is what a guest sees as argv[0].
fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "microbe".into())
}

/// Everything `run` was asked for, before any of it has been turned into a request.
///
/// One struct rather than eleven arguments: the grant-shaped flags belong together, and a caller
/// that has to keep four `&[String]` in the right order is one typo from granting the wrong thing.
struct RunArgs {
    argv0: String,
    grants: GrantArgs,
    entry: Option<String>,
    record: Option<PathBuf>,
    capture: bool,
    limits: Limits,
    args: Vec<String>,
    /// What the image declares, where it carries a manifest. An image without one is still
    /// runnable: the manifest adds a declaration to check against, it is not what makes a
    /// component a microbe.
    manifest: Option<Manifest>,
}

/// What this invocation is, as distinct from what it may reach.
///
/// Separate from `GrantArgs` because the two answer different questions and a reader should not
/// have to tell them apart by eye: this is who is being called and how its output is handled,
/// that is what it is allowed to touch.
struct Invocation {
    /// argv[0] as the guest sees it.
    argv0: String,
    args: Vec<String>,
    /// Capture standard output rather than letting it through to the terminal.
    capture: bool,
}

impl GrantArgs {
    /// Turns the flags into the authority half of a run.
    ///
    /// One translation from a grant to a [`ProcessRequest`], shared by every command that runs
    /// a guest. Two copies of this would be two answers to "what does `--dir` mean", and the
    /// one the operator did not read would be the one that ran.
    fn request(
        &self,
        runtime: &Runtime,
        default_profile: Profile,
        manifest: Option<&Manifest>,
        limits: &Limits,
        call: Invocation,
    ) -> Result<ProcessRequest> {
        let Invocation { argv0, args, capture } = call;
        let GrantArgs {
            profile,
            grant: bare,
            env,
            pass_env,
            dir: dirs,
            file: file_specs,
            spore: spore_specs,
            clock_at,
            seed,
            trace_caps: _,
        } = self;
        // Loaded here rather than at the call site, so every command that runs a guest offers
        // spores the same way -- the same reason this function exists at all.
        let mut spores = Vec::new();
        for spec in spore_specs {
            let (name, path) = spec
                .split_once('=')
                .ok_or_else(|| format_err!("--spore takes NAME=PATH, got {spec:?}"))?;
            let image = runtime
                .load_file(Path::new(path))
                .with_context(|| format!("--spore {name}={path}"))?;
            let bytes = std::fs::read(path).with_context(|| format!("reading {path}"))?;
            let manifest = microbe::manifest::extract(&bytes).ok();
            spores.push(SporeOffer {
                name: name.to_string(),
                image,
                manifest,
                path: path.to_string(),
            });
        }
        let (clock_at, seed) = (*clock_at, *seed);
        let profile = profile.unwrap_or(default_profile);
        let manifest = manifest.cloned();
        let limits = limits.clone();

        let registry = runtime.registry();

        // **A profile is sugar, and the manifest bounds it.** `tool` means "the usual set for a
        // command-line tool", which is a guess about this image made before reading it -- and
        // where the image says what it asks for, the manifest is the maximum an operator may
        // hand over. Without this, `microbe run` of a filter that never asked for `args` is
        // refused at admission for holding one, the convenience having handed over exactly what
        // the declaration exists to keep out.
        //
        // An explicit `--grant` is not narrowed. That is an instruction rather than a guess, so
        // naming a capability the image never declared is a mistake the operator hears about
        // instead of one quietly undone.
        let asks =
            |c: &str| manifest.as_ref().is_none_or(|m| m.requests.capabilities.contains_key(c));
        let mut policy = Policy::pure();
        if matches!(profile, Profile::Tool) {
            if asks(microbe::policy::STDIO) {
                policy = policy.with_stdio();
            }
            if asks(microbe::policy::ARGS) {
                policy = policy.with_args();
            }
        }

        // `--grant CAP[=ARG]`, repeatable, and the capability reads its own argument. A profile is
        // sugar for a set of these, so this adds to whichever one was chosen.
        //
        // Nothing here knows what any capability is: the registry says which exist, and each says
        // what it takes. A host with a capability this binary never heard of grants it the same way.
        let mut tokens: BTreeMap<String, Vec<String>> = BTreeMap::new();
        // Granted with no argument, so not narrowed at all -- a later flag must not narrow it.
        let mut unnarrowed: BTreeSet<String> = BTreeSet::new();
        for spec in bare.iter() {
            let (cap, arg) = match spec.split_once('=') {
                Some((cap, arg)) => (cap, Some(arg.to_string())),
                None => (spec.as_str(), None),
            };
            if registry.get(cap).is_none() {
                bail!(
                    "--grant {cap}: no such capability. This host brokers {}.",
                    registry.names().join(", ")
                );
            }
            if arg.is_none() {
                unnarrowed.insert(cap.to_string());
            }
            tokens.entry(cap.to_string()).or_default().extend(arg);
        }

        // A granted variable is named on the command line, so the grant and the value arrive
        // together and nothing leaks in from this process's environment by accident.
        let mut candidates = Vec::new();
        let mut keys = Vec::new();
        for entry in env {
            let (name, value) = entry
                .split_once('=')
                .ok_or_else(|| format_err!("--env takes NAME=VALUE, got {entry:?}"))?;
            keys.push(name.to_string());
            candidates.push((name.to_string(), value.to_string()));
        }
        for name in pass_env {
            match std::env::var(name) {
                Ok(value) => {
                    keys.push(name.clone());
                    candidates.push((name.clone(), value));
                }
                Err(_) => bail!("--pass-env {name}: not set in this environment"),
            }
        }
        // What a manifest declares, and the rules about it, are the library's -- see
        // `microbe::declared`. The command passes the manifest and the names it was asked to
        // grant; it does not re-implement the declaration, or an embedding program would get a
        // sandbox the command enforces and the library does not.
        //
        // A grant still has to name what it hands over, including the names the manifest supplies a
        // DEFAULT for: the library resolves those into the environment, and a value resolved and then
        // refused would be a default that does nothing. A default is the author configuring their own
        // program, not the author claiming authority -- the operator can still override it with
        // `--env`, and a declared name with no default is granted only if the operator passes one.
        if let Some(m) = &manifest {
            for (name, req) in &m.requests.env {
                if req.default.is_some() && !keys.iter().any(|k| k == name) {
                    keys.push(name.clone());
                }
            }
        }

        // A substitute answers for a capability that was WITHHELD, so asking for both is asking the
        // same question twice and getting two answers. Refused rather than silently preferring one.
        for (flag, cap, given) in [
            ("--clock-at", microbe::policy::WALL_CLOCK, clock_at.is_some()),
            ("--seed", microbe::policy::RANDOM, seed.is_some()),
        ] {
            if given && bare.iter().any(|b| b == cap) {
                bail!(
                    "{flag} says what a withheld {cap} answers with, and --grant {cap} says it is \
                     not withheld. Pass one."
                );
            }
        }

        // A file grant names exactly one file, so the grant is the set of those names and there is
        // no mode: `--file` is read-only, and somewhere to write is `--dir`.
        let files = file_specs.iter().map(|s| file_from(s)).collect::<Result<Vec<_>>>()?;

        // A directory grant is parameterised, so it carries its own value the way `--env` does: the
        // grant and what it names arrive together and nothing is inferred from the surroundings.
        // Each directory at its own mode: the grant carries a read set and a write set, so
        // `--dir a:ro --dir b:rw` says exactly that and the audit shows exactly that.
        let mounts = dirs.iter().map(|d| mount_from(d)).collect::<Result<Vec<_>>>()?;

        // **One grant per capability, from every flag that names it.** `--env`, `--file` and
        // `--dir` each grant what they offer, and `--grant` can name more of the same capability.
        // Granting them one after another let the later flag replace the earlier one, so
        // `--file a --grant files=b` silently dropped `b` instead of refusing it as a file this
        // launch never offered -- the typo the refusal exists to catch.
        let implied = [
            (microbe::caps::ENV, keys),
            (
                microbe::caps::FILES,
                files.iter().map(|f| f.host_path.to_string_lossy().into_owned()).collect(),
            ),
            (
                microbe::caps::FS,
                mounts
                    .iter()
                    .map(|m| {
                        let mode = if m.mode.writes() { "rw" } else { "ro" };
                        format!("{}:{mode}", m.host_path.to_string_lossy())
                    })
                    .collect(),
            ),
        ];
        for (cap, more) in implied {
            if !more.is_empty() && !unnarrowed.contains(cap) {
                tokens.entry(cap.to_string()).or_default().extend(more);
            }
        }
        for (cap, args) in &tokens {
            policy = policy.granting_in(registry, cap, args)?;
        }

        // `--capture` is about OUTPUT. It used to empty stdin as well, which made a filter under it
        // read nothing and write nothing -- caught the first time a story piped input through a
        // captured run. Input is inherited either way, so a pipeline behaves the same with and
        // without it.
        let out_mode = if capture { Stdout::Capture } else { Stdout::Inherit };
        let stdin = Stdin::Inherit;

        let request = ProcessRequest {
            argv0,
            args,
            manifest: manifest.clone(),
            // Each capability's own, under its own key -- the command names them, the library
            // does not.
            offers: Offers::default()
                .with(caps::SPORES, spores)
                .with(caps::VARS, candidates)
                .with(caps::MOUNTS, mounts)
                .with(caps::OFFERED_FILES, files)
                // A stand-in for a withheld capability is launch data like any other, so it
                // travels under that capability's own key rather than in a struct of its own.
                .with(caps::CLOCK_AT, clock_at.unwrap_or(0))
                .with(caps::SEED, seed.unwrap_or(0)),
            stdin,
            stdout: out_mode.clone(),
            stderr: out_mode,
            // Overwritten by whatever drives the run, which reads it off the entry's signature.
            taken: Default::default(),
            limits: limits.clone(),
            policy,
        };

        Ok(request)
    }

    /// Reports every capability check and its verdict, when asked to.
    fn trace(&self, runtime: &Runtime, audit: &[microbe::policy::AuditEntry]) {
        if !self.trace_caps {
            return;
        }
        let registry = runtime.registry();
        for entry in audit {
            let verdict = match entry.verdict {
                Verdict::Allow => "allow",
                Verdict::Deny => "deny",
            };
            // The capability spelled its own subject when it made the request and its own list
            // of what it gates, so there is nothing per-capability here: a trace shows a
            // capability this binary never heard of exactly as well as a built-in one.
            let gates =
                registry.get(entry.cap.name).map(|c| c.gates().join(", ")).unwrap_or_default();
            eprintln!("microbe: {verdict:<5} {:<28} {gates}", entry.cap.render());
        }
    }
}

fn process(runtime: &Runtime, image: &Image, spec: RunArgs) -> Result<i32> {
    let RunArgs { argv0, grants, entry, record, capture, limits, args, manifest } = spec;
    let request = grants.request(
        runtime,
        Profile::Tool,
        manifest.as_ref(),
        &limits,
        Invocation { argv0, args, capture },
    )?;

    // Which function, by the four layers in `microbe::entry`. What is then *done* with it
    // is read off its signature inside `run_projected`, so there is nothing to decide here: a
    // command and a filter differ in what they declare, not in how they are reached.
    let entry = microbe::entry::resolve(runtime, image, manifest.as_ref(), entry.as_deref())?;

    // The request is moved into the run, so keep what the record needs of it.
    let for_record = record.is_some().then(|| request.clone());
    let outcome = reactor()?.block_on(runtime.run_projected(image, &entry, request))?;

    if let (Some(path), Some(req)) = (record.as_deref(), for_record.as_ref()) {
        let rec = microbe::record::RunRecord::of(
            runtime.registry(),
            format!("sha256:{}", image.digest_hex()),
            entry.to_string(),
            manifest.as_ref(),
            req,
            &outcome,
        );
        let text = serde_json::to_string_pretty(&rec).map_err(|e| format_err!("{e}"))?;
        std::fs::write(path, text + "\n").with_context(|| format!("writing {}", path.display()))?;
    }

    if capture {
        std::io::stdout().write_all(&outcome.stdout).map_err(|e| format_err!("{e}"))?;
        std::io::stderr().write_all(&outcome.stderr).map_err(|e| format_err!("{e}"))?;
        if outcome.stdout_truncated || outcome.stderr_truncated {
            eprintln!(
                "microbe: output truncated at {}",
                bytesize::ByteSize::b(limits.output as u64)
            );
        }
    }

    grants.trace(runtime, &outcome.audit);

    report_stop(&outcome.exit, &limits);

    Ok(outcome.exit.code())
}

/// Say why we stopped it, when we stopped it. A guest's own failure needs no commentary.
///
/// Shared by every rung, because every rung can hit a ceiling and an operator should not get a
/// different account of the same stop depending on which entry point was driven.
fn report_stop(exit: &Exit, limits: &Limits) {
    match exit {
        Exit::Ok | Exit::Failed | Exit::Code(_) => {}
        Exit::Timeout => eprintln!(
            "microbe: stopped -- the wall-clock budget of {} ran out",
            humantime::format_duration(limits.wall)
        ),
        Exit::OutOfFuel => eprintln!("microbe: stopped -- the instruction budget ran out"),
        Exit::TableLimit => eprintln!("microbe: stopped -- it grew a table past its ceiling"),
        Exit::MemoryLimit => eprintln!(
            "microbe: stopped -- it asked for more than {}",
            bytesize::ByteSize::b(limits.memory as u64)
        ),
        Exit::Uninstantiable(message) => {
            eprintln!("microbe: refused -- the image does not fit this run's ceilings: {message}")
        }
        Exit::Trap(message) => eprintln!("microbe: it trapped -- {message}"),
    }
}
