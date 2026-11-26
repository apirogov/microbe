//! The capabilities a microbe host brokers, one implementation each.
//!
//! Each is the whole of its capability: its name, what it gates, what a grant of it narrows
//! along, how an operator spells one, what a run asks of it and how what was allowed reaches
//! the guest. Nothing outside this module knows that `env` has names or that `fs` has a mode.
//!
//! Read one of these to learn how to add a tenth: there are nine here.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use crate::capability::Key;
use microbe_core::grant::{CapDecl, Restriction};
use microbe_core::shape::{Universe, Val};
use wasmtime::Result;
use wasmtime::error::{Context as _, bail};
use wasmtime_wasi::FsPerms;

use crate::capability::{Cap, Capability, Decided, Declared, Wiring};
use crate::policy::Mode;
use crate::ungranted;

/// The guest's standard streams.
pub struct Stdio;

/// `stdio`'s name, for a caller that grants it by name.
pub const STDIO: &str = "stdio";

impl Capability for Stdio {
    fn name(&self) -> &'static str {
        STDIO
    }

    fn about(&self) -> &'static str {
        "the standard streams. Withheld, input is at its end and output goes nowhere"
    }

    fn interfaces(&self) -> &'static [&'static str] {
        &["wasi:cli/stdin", "wasi:cli/stdout", "wasi:cli/stderr"]
    }

    fn requests(&self, _cx: &Declared<'_>) -> Vec<Cap> {
        vec![Cap::bare(STDIO)]
    }

    /// Wires the instance's own three streams, which every rung reaches: `println!`,
    /// `std::io::stdin` and the panic message all go through `wasi:cli` whatever the entry
    /// point was. A rung that also passes stream handles opens them onto these same ends.
    fn wire(&self, decided: &[Decided], cx: &mut Wiring<'_>) -> Result<()> {
        if !decided.iter().all(Decided::allowed) {
            // The builder's own defaults are already end-of-input and accept-and-drop, so the
            // empty state needs no wiring: there is nothing to hand over.
            return Ok(());
        }
        *cx.streams = Some(crate::process::wire_streams(cx.builder, cx.run));
        Ok(())
    }

    /// Where the run's input came from: `empty`, `bytes`, `inherit` or `pipe`.
    ///
    /// **The mode and never the bytes.** `empty` and `bytes` could each be reproduced -- the
    /// caller holds the bytes it passed -- and the other two could not: the host's own stdin is
    /// whatever was there, and a pipe is a conduit whose bytes are gone once taken. `bytes` is
    /// withheld for the different reason output is a digest: a record travels, and what a run
    /// read is not always something to copy into it.
    ///
    /// Saying which it was costs nothing, and it is the fact that decides whether anything read
    /// back out of this record could mean the same thing twice.
    fn input(&self, run: &crate::ProcessRequest) -> Option<serde_json::Value> {
        Some(serde_json::json!({
            "stdin": match run.stdin {
                crate::process::Stdin::Empty => "empty",
                crate::process::Stdin::Bytes(_) => "bytes",
                crate::process::Stdin::Inherit => "inherit",
                crate::process::Stdin::Pipe(_) => "pipe",
            }
        }))
    }
}

/// The guest's command-line arguments.
pub struct Args;

pub const ARGS: &str = "args";

impl Capability for Args {
    fn name(&self) -> &'static str {
        ARGS
    }

    fn about(&self) -> &'static str {
        "the command-line arguments. Withheld, the list is empty"
    }

    fn interfaces(&self) -> &'static [&'static str] {
        &["wasi:cli/environment"]
    }

    fn gates(&self) -> &'static [&'static str] {
        &["wasi:cli/environment#args"]
    }

    fn requests(&self, _cx: &Declared<'_>) -> Vec<Cap> {
        vec![Cap::bare(ARGS)]
    }

    fn wire(&self, decided: &[Decided], cx: &mut Wiring<'_>) -> Result<()> {
        if !decided.iter().all(Decided::allowed) {
            return Ok(());
        }
        let mut argv = Vec::with_capacity(cx.run.args.len() + 1);
        argv.push(cx.run.argv0.clone());
        argv.extend(cx.run.args.iter().cloned());
        cx.builder.args(&argv);
        Ok(())
    }

    fn input(&self, run: &crate::ProcessRequest) -> Option<serde_json::Value> {
        (!run.args.is_empty()).then(|| serde_json::json!(run.args))
    }
}

/// The environment, narrowed to the names a run may read.
pub struct Env;

pub const ENV: &str = "env";
/// The variables this launch offers, by name and value. The grant narrows which names a run may
/// read, never their values.
pub const VARS: Key<Vec<(String, String)>> = Key::new(ENV);
/// `env`'s one narrowing field: which variable names a run may read.
pub const ENV_NAMES: &str = "names";

impl Env {
    /// This run's environment, resolved against whatever the image declares.
    ///
    /// **The one place the rule lives**, called from all three of `env`'s methods rather than
    /// computed once by the host and handed over in a field named after this capability. It is
    /// a walk over a handful of names, and the alternative was `Declared` and `Wiring` each
    /// carrying an answer only `env` ever read.
    fn resolved(
        run: &crate::ProcessRequest,
    ) -> std::result::Result<crate::declared::Environment, crate::declared::Violation> {
        let offered = run.offers.get(VARS).cloned().unwrap_or_default();
        crate::declared::environment(run.manifest.as_ref(), &offered)
    }

    /// The same, for the two phases that run after [`Capability::declare`] has already refused
    /// a launch the manifest does not admit. Nothing is left to fail by then.
    fn offered(run: &crate::ProcessRequest) -> Vec<(String, String)> {
        Env::resolved(run).map(|e| e.offered).unwrap_or_default()
    }

    /// A request to read one variable, by name.
    pub fn of(name: impl Into<String>) -> Cap {
        let name = name.into();
        Cap::on(ENV, ENV_NAMES, Val::Names(BTreeSet::from([name.clone()])), name)
    }
}

impl Capability for Env {
    fn name(&self) -> &'static str {
        ENV
    }

    fn about(&self) -> &'static str {
        "one environment variable, by name. Withheld, the name is simply unset"
    }

    fn syntax(&self) -> Option<&'static str> {
        Some("NAME")
    }

    fn interfaces(&self) -> &'static [&'static str] {
        &["wasi:cli/environment"]
    }

    fn gates(&self) -> &'static [&'static str] {
        &["wasi:cli/environment#env"]
    }

    /// The universe is the names that *exist* for this run, which the image declares. It
    /// matters for a grant that names `env` and no field: an unstated field is top, and top
    /// here is every declared name rather than every name imaginable.
    fn declare(&self, cx: &Declared<'_>) -> Result<CapDecl> {
        let env = Env::resolved(cx.run).map_err(|v| wasmtime::Error::msg(v.to_string()))?;
        Ok(CapDecl {
            fields: BTreeMap::from([(
                ENV_NAMES.to_string(),
                Universe::Names(env.declared.into_iter().collect()),
            )]),
            spends: BTreeMap::new(),
        })
    }

    fn grant(&self, tokens: &[String]) -> Result<Restriction> {
        if tokens.is_empty() {
            // Unnarrowed: every name the image declared, and no wider. The operator who
            // trusts the declaration should not have to retype it.
            return Ok(Restriction::default());
        }
        let names: BTreeSet<String> = tokens.iter().cloned().collect();
        Ok(Restriction::from([(ENV_NAMES.to_string(), Val::Names(names))]))
    }

    fn requests(&self, cx: &Declared<'_>) -> Vec<Cap> {
        Env::offered(cx.run).into_iter().map(|(key, _)| Env::of(key)).collect()
    }

    fn wire(&self, decided: &[Decided], cx: &mut Wiring<'_>) -> Result<()> {
        for ((key, value), d) in Env::offered(cx.run).iter().zip(decided) {
            if d.allowed() {
                cx.builder.env(key, value);
            }
        }
        Ok(())
    }

    /// The environment as the guest got it, by name and value. The audit says which of them
    /// the grant then allowed.
    ///
    /// **Resolved, not offered.** It read the launch's own list, so a name the manifest supplied
    /// a default for reached the guest and was absent from the document about the run -- and
    /// made the claim four lines up, that one helper is called from all of `env`'s methods,
    /// false by one.
    ///
    /// This and [`Args::input`] are the two that record values rather than references to them;
    /// `stdin` records a mode and `stdout` a digest, both on the stated grounds that a record
    /// travels. An environment and an argv are both places a credential turns up. Whether either
    /// should keep doing this is the operator's question, and an open one.
    fn input(&self, run: &crate::ProcessRequest) -> Option<serde_json::Value> {
        let vars = Env::offered(run);
        (!vars.is_empty()).then(|| serde_json::json!(vars.into_iter().collect::<BTreeMap<_, _>>()))
    }
}

/// The filesystem, narrowed along the directories it reaches and what may be done in them.
pub struct Fs;

pub const FS: &str = "fs";
/// The directories this launch hands over. A grant narrows *which* of them may be reached and
/// at what mode; this is what is handed over -- including the guest-visible path, which the
/// grant is forbidden to narrow by and so cannot carry.
pub const MOUNTS: Key<Vec<crate::Mount>> = Key::new(FS);
/// Which directories may be read, as path prefixes: a prefix stands for its whole subtree.
pub const FS_READ: &str = "read";
/// Which may be written. A writable directory is in **both** sets, since writing a file one
/// cannot read is not a thing anyone wants and splitting them would invite it.
pub const FS_WRITE: &str = "write";

impl Fs {
    /// A request to reach one directory at one mode.
    ///
    /// Reading demands the path of `read`; writing demands it of **both**, so a directory
    /// granted read-only refuses the write while the read it was granted goes on working. A
    /// field a demand does not mention is demanded at bottom, which fits any grant.
    pub fn of(path: impl Into<String>, mode: Mode) -> Cap {
        let path = path.into();
        let mut demands = BTreeMap::from([(FS_READ.to_string(), Val::paths([path.clone()]))]);
        if mode.writes() {
            demands.insert(FS_WRITE.to_string(), Val::paths([path.clone()]));
        }
        let m = if mode.writes() { "rw" } else { "ro" };
        Cap { name: FS, demands, subject: Some(format!("{path} {m}")) }
    }
}

impl Capability for Fs {
    fn name(&self) -> &'static str {
        FS
    }

    fn about(&self) -> &'static str {
        "a directory and everything under it. Withheld, there are no preopens at all"
    }

    fn syntax(&self) -> Option<&'static str> {
        Some("HOST[:GUEST][:ro|rw]")
    }

    fn interfaces(&self) -> &'static [&'static str] {
        &["wasi:filesystem/types", "wasi:filesystem/preopens"]
    }

    /// **Both fields' universe is the directories the launch mounts** (D60), and it was the host
    /// filesystem root -- a universe nobody chose, whose top was the whole machine, read and
    /// write.
    ///
    /// The same set for both, because **the universe says what exists and the grant says how much
    /// of it is held**. Which directories are writable is authority, so it belongs to the
    /// restriction; putting it in the universe instead would make `write /data` *not a value*
    /// where the launch mounted `/data` read-only, and a parent handing that on would be told its
    /// grant is malformed when what is true is that it asked past what it holds. Those are
    /// section 5's two different words.
    ///
    /// A launch with no mounts declares an empty universe, whose top is its bottom -- which is
    /// the control `tests/universes.rs` checks every capability against.
    fn declare(&self, cx: &Declared<'_>) -> Result<CapDecl> {
        let roots: BTreeSet<String> = cx
            .run
            .offers
            .get(MOUNTS)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|m| m.host_path.to_string_lossy().into_owned())
            .collect();
        Ok(CapDecl {
            fields: BTreeMap::from([
                (FS_READ.to_string(), Universe::Paths(roots.clone())),
                (FS_WRITE.to_string(), Universe::Paths(roots)),
            ]),
            spends: BTreeMap::new(),
        })
    }

    /// **Both fields are always written, and the writable set may be empty.** Inside a capability
    /// that is present, a field the restriction does not mention is top, so a grant listing only
    /// `read` would be granting write over every mounted directory. Bottom is the empty set, and
    /// "nothing is writable" has to say so out loud.
    ///
    /// This is a rule this capability keeps rather than one the algebra enforces, which is what
    /// D60 costs where the thing being narrowed is authority and not a set the launch handed
    /// over. What it guards is now bounded by the mounts: it used to be the whole filesystem.
    /// Every token carries a path and a mode, so a restriction read off tokens has both halves
    /// filled by construction, and the only way to a silent `write` is to build a `Restriction`
    /// by hand.
    fn grant(&self, tokens: &[String]) -> Result<Restriction> {
        if tokens.is_empty() {
            bail!(
                "--grant fs needs a directory: `--grant fs=/path[:/guest][:ro|rw]`. The token \
                 that narrows the grant is the token that mounts the directory, so a grant \
                 without one reaches nothing and is a typo rather than a wish."
            );
        }
        let (mut read, mut write) = (Vec::new(), Vec::new());
        for token in tokens {
            let mount = parse_dir(token)?;
            let path = mount.host_path.to_string_lossy().into_owned();
            if mount.mode.writes() {
                write.push(path.clone());
            }
            read.push(path);
        }
        Ok(Restriction::from([
            (FS_READ.to_string(), Val::paths(read)),
            (FS_WRITE.to_string(), Val::paths(write)),
        ]))
    }

    /// The mounts those same tokens name, read by the same parser as the restriction.
    fn offer(&self, tokens: &[String], into: &mut crate::process::Offers) -> Result<()> {
        let mut mounts = into.get(MOUNTS).cloned().unwrap_or_default();
        for token in tokens {
            mounts.push(mount_from(token)?);
        }
        into.put(MOUNTS, mounts);
        Ok(())
    }

    /// The host path is what the grant is checked against. A guest path is a label the host
    /// chose for someone else's directory, so it could not be narrowed by.
    fn requests(&self, cx: &Declared<'_>) -> Vec<Cap> {
        let run = cx.run;
        run.offers
            .get(MOUNTS)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|m| Fs::of(m.host_path.to_string_lossy().into_owned(), m.mode))
            .collect()
    }

    fn wire(&self, decided: &[Decided], cx: &mut Wiring<'_>) -> Result<()> {
        let mounts = cx.run.offers.get(MOUNTS).cloned().unwrap_or_default();
        for (mount, d) in mounts.iter().zip(decided) {
            if !d.allowed() {
                continue;
            }
            let perms = match mount.mode {
                Mode::Read => FsPerms::ReadOnly,
                Mode::ReadWrite => FsPerms::ReadWrite,
            };
            cx.builder
                .preopened_dir(&mount.host_path, &mount.guest_path, perms)
                .with_context(|| format!("preopening {}", mount.host_path.display()))?;
        }
        Ok(())
    }

    /// The two paths and the mode -- never what is inside. A record stays a document about a
    /// run rather than a copy of what the run could see.
    fn input(&self, run: &crate::ProcessRequest) -> Option<serde_json::Value> {
        let mounts = run.offers.get(MOUNTS)?;
        (!mounts.is_empty()).then(|| {
            mounts
                .iter()
                .map(|m| {
                    serde_json::json!({
                        "host": m.host_path.to_string_lossy(),
                        "guest": m.guest_path,
                        "mode": if m.mode.writes() { "rw" } else { "ro" },
                    })
                })
                .collect()
        })
    }
}

/// Named files, handed over one at a time, with no directory to resolve a path in.
///
/// Narrower than [`Fs`] and deliberately so: most microbes that "need a file" need exactly
/// this, and granting a directory to pass one config file hands over everything beside it.
pub struct Files;

pub const FILES: &str = "files";
/// The files this launch hands over, each with the name the guest will see it under.
pub const OFFERED_FILES: Key<Vec<crate::FileMount>> = Key::new(FILES);
/// Which files, by host path. A set rather than a prefix: a file is named, not reached into.
pub const FILES_PATHS: &str = "paths";

impl Files {
    /// A request for one named file.
    ///
    /// The demand is the exact path and the grant is a set of them. `Val::paths` would read a
    /// path as a prefix, which is the one thing a file grant must not be: granting
    /// `/etc/app.toml` must not grant `/etc/app.toml/anything`.
    pub fn of(path: impl Into<String>) -> Cap {
        let path = path.into();
        Cap::on(
            FILES,
            FILES_PATHS,
            Val::Names(BTreeSet::from([path.clone()])),
            format!("{path} (file, ro)"),
        )
    }
}

impl Capability for Files {
    fn name(&self) -> &'static str {
        FILES
    }

    fn about(&self) -> &'static str {
        "one file, by path, with nothing beside it. Read-only. Withheld, it is not there"
    }

    fn syntax(&self) -> Option<&'static str> {
        Some("HOST[:GUEST]")
    }

    fn interfaces(&self) -> &'static [&'static str] {
        // The directory the host synthesises around the file is a preopen like any other, so a
        // guest that reaches a granted file imports both of these.
        &["wasi:filesystem/types", "wasi:filesystem/preopens"]
    }

    /// A name set rather than a path prefix set: any absolute path may be named, and nothing
    /// is reached into. `Universe::Names` compares by membership, which is what naming means.
    ///
    /// **The universe is the files this launch offers**, exactly as `env`'s is the names the
    /// image declared. It was the empty set, which made every `files` grant wider than what the
    /// capability declared -- invisible for as long as nothing compared the two, since `permits`
    /// reads the universe only where a restriction is silent, and caught the moment admission
    /// began checking a grant against the declarations.
    fn declare(&self, cx: &Declared<'_>) -> Result<CapDecl> {
        let universe: BTreeSet<String> = cx
            .offers()
            .get(OFFERED_FILES)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|f| f.host_path.to_string_lossy().into_owned())
            .collect();
        Ok(CapDecl {
            fields: BTreeMap::from([(FILES_PATHS.to_string(), Universe::Names(universe))]),
            spends: BTreeMap::new(),
        })
    }

    fn grant(&self, tokens: &[String]) -> Result<Restriction> {
        if tokens.is_empty() {
            bail!("--grant files needs a file: `--grant files=/path[:/guest]`");
        }
        let named: BTreeSet<String> = tokens
            .iter()
            .map(|t| Ok(parse_file(t)?.host_path.to_string_lossy().into_owned()))
            .collect::<Result<_>>()?;
        Ok(Restriction::from([(FILES_PATHS.to_string(), Val::Names(named))]))
    }

    /// The files those same tokens name, read by the same parser as the restriction.
    fn offer(&self, tokens: &[String], into: &mut crate::process::Offers) -> Result<()> {
        let mut files = into.get(OFFERED_FILES).cloned().unwrap_or_default();
        for token in tokens {
            files.push(file_from(token)?);
        }
        into.put(OFFERED_FILES, files);
        Ok(())
    }

    /// The demand is the exact path and the grant is a set of them. `Val::paths` would read a
    /// path as a prefix, which is the one thing a file grant must not be: granting
    /// `/etc/app.toml` must not grant `/etc/app.toml/anything`.
    fn requests(&self, cx: &Declared<'_>) -> Vec<Cap> {
        let run = cx.run;
        run.offers
            .get(OFFERED_FILES)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|f| Files::of(f.host_path.to_string_lossy().into_owned()))
            .collect()
    }

    fn wire(&self, decided: &[Decided], cx: &mut Wiring<'_>) -> Result<()> {
        let offered = cx.run.offers.get(OFFERED_FILES).cloned().unwrap_or_default();
        let keep: Vec<_> = offered
            .iter()
            .zip(decided)
            .filter(|(_, d)| d.allowed())
            .map(|(f, _)| f.clone())
            .collect();
        let dirs = crate::process::synthesise(&keep, cx.builder)?;
        cx.keep
            .extend(dirs.into_iter().map(|d| Box::new(d) as Box<dyn std::any::Any + Send + Sync>));
        Ok(())
    }

    /// Where the file came from and what the guest calls it, with the contents left where they
    /// are -- the same choice [`Fs::input`] makes about a directory.
    fn input(&self, run: &crate::ProcessRequest) -> Option<serde_json::Value> {
        let files = run.offers.get(OFFERED_FILES)?;
        (!files.is_empty()).then(|| {
            files
                .iter()
                .map(|f| {
                    serde_json::json!({
                        "host": f.host_path.to_string_lossy(),
                        "guest": f.guest_path,
                    })
                })
                .collect()
        })
    }
}

/// What a withheld wall clock reports. Unoffered is the epoch.
fn clock_at(run: &crate::ProcessRequest) -> u64 {
    run.offers.get(CLOCK_AT).copied().unwrap_or(0)
}

/// What a withheld generator is seeded from. Unoffered is zero.
fn seed(run: &crate::ProcessRequest) -> u64 {
    run.offers.get(SEED).copied().unwrap_or(0)
}

/// Reading the time of day: *when* a run is.
pub struct WallClock;

pub const WALL_CLOCK: &str = "wall-clock";
/// What a withheld wall clock reports, as seconds since the epoch. Absent is the epoch --
/// recognisable as *nobody chose this* rather than plausible as a real instant, which is what a
/// default for an unchosen value should look like.
pub const CLOCK_AT: Key<u64> = Key::new(WALL_CLOCK);

impl Capability for WallClock {
    fn name(&self) -> &'static str {
        WALL_CLOCK
    }

    fn about(&self) -> &'static str {
        "the time of day. Withheld, a clock stopped at an instant the operator chooses"
    }

    fn interfaces(&self) -> &'static [&'static str] {
        &["wasi:clocks/wall-clock"]
    }

    fn requests(&self, _cx: &Declared<'_>) -> Vec<Cap> {
        vec![Cap::bare(WALL_CLOCK)]
    }

    /// A clock answers whatever you do, so the empty state is a value rather than a missing
    /// interface -- see [`crate::ungranted`] for why that is the rare case and not the pattern.
    fn wire(&self, decided: &[Decided], cx: &mut Wiring<'_>) -> Result<()> {
        if !decided.iter().all(Decided::allowed) {
            let at = Duration::from_secs(clock_at(cx.run));
            cx.builder.wall_clock(ungranted::FixedWallClock(at));
        }
        Ok(())
    }

    fn substitute(&self, run: &crate::ProcessRequest) -> Option<serde_json::Value> {
        (!run.policy.grant().holds_cap(WALL_CLOCK))
            .then(|| serde_json::json!({ "at": clock_at(run) }))
    }
}

/// Measuring elapsed time.
///
/// Two capabilities rather than one, because they leak different things: a wall clock says when
/// the run is happening, a monotonic clock only how long something took.
pub struct MonotonicClock;

pub const MONOTONIC_CLOCK: &str = "monotonic-clock";

impl Capability for MonotonicClock {
    fn name(&self) -> &'static str {
        MONOTONIC_CLOCK
    }

    fn about(&self) -> &'static str {
        "elapsed time. Withheld, a clock that never advances"
    }

    fn interfaces(&self) -> &'static [&'static str] {
        &["wasi:clocks/monotonic-clock"]
    }

    fn requests(&self, _cx: &Declared<'_>) -> Vec<Cap> {
        vec![Cap::bare(MONOTONIC_CLOCK)]
    }

    fn wire(&self, decided: &[Decided], cx: &mut Wiring<'_>) -> Result<()> {
        if !decided.iter().all(Decided::allowed) {
            cx.builder.monotonic_clock(ungranted::FrozenMonotonicClock);
        }
        Ok(())
    }

    /// It takes no value: every instant a frozen clock could report makes the same claim, that
    /// no time passed. So the record says *that* it stood still and nothing more.
    fn substitute(&self, run: &crate::ProcessRequest) -> Option<serde_json::Value> {
        (!run.policy.grant().holds_cap(MONOTONIC_CLOCK))
            .then(|| serde_json::json!({ "frozen": true }))
    }
}

/// Drawing entropy.
pub struct Random;

pub const RANDOM: &str = "random";
/// What a withheld generator is seeded from. Absent is a seed of nothing, for the same reason
/// [`CLOCK_AT`] defaults to the epoch.
pub const SEED: Key<u64> = Key::new(RANDOM);

impl Capability for Random {
    fn name(&self) -> &'static str {
        RANDOM
    }

    fn about(&self) -> &'static str {
        "entropy. Withheld, the same bytes every run, from a seed the operator chooses"
    }

    fn interfaces(&self) -> &'static [&'static str] {
        &["wasi:random/random", "wasi:random/insecure", "wasi:random/insecure-seed"]
    }

    fn requests(&self, _cx: &Declared<'_>) -> Vec<Cap> {
        vec![Cap::bare(RANDOM)]
    }

    fn wire(&self, decided: &[Decided], cx: &mut Wiring<'_>) -> Result<()> {
        if !decided.iter().all(Decided::allowed) {
            let seed = seed(cx.run);
            cx.builder.secure_random(ungranted::seeded_random(seed));
            cx.builder.insecure_random(ungranted::seeded_random(seed));
            cx.builder.insecure_random_seed(u128::from(seed));
        }
        Ok(())
    }

    fn substitute(&self, run: &crate::ProcessRequest) -> Option<serde_json::Value> {
        (!run.policy.grant().holds_cap(RANDOM)).then(|| serde_json::json!({ "seed": seed(run) }))
    }
}

/// `HOST[:GUEST][:ro|rw]`, read right to left so a host path may contain a colon until the two
/// optional parts are claimed. Read-only by default: a grant that writes should have to say so.
pub fn parse_dir(spec: &str) -> Result<crate::Mount> {
    let mut rest = spec;
    let mut mode = Mode::Read;
    let mut guest: Option<String> = None;

    if let Some((head, tail)) = rest.rsplit_once(':') {
        match tail {
            "ro" => {
                mode = Mode::Read;
                rest = head;
            }
            "rw" => {
                mode = Mode::ReadWrite;
                rest = head;
            }
            _ if !head.is_empty() => {
                guest = Some(tail.to_string());
                rest = head;
            }
            _ => {}
        }
    }
    if guest.is_none()
        && let Some((head, tail)) = rest.rsplit_once(':')
        && !head.is_empty()
    {
        guest = Some(tail.to_string());
        rest = head;
    }

    if rest.is_empty() {
        bail!("takes HOST[:GUEST][:ro|rw], got {spec:?}");
    }
    let host_path = resolve(std::path::Path::new(rest))?;
    // Default guest path: the host directory's own name at the root, so nothing of the host's
    // layout above it reaches the guest.
    let guest_path = guest.unwrap_or_else(|| {
        let name = host_path.file_name().map(|s| s.to_string_lossy().into_owned());
        format!("/{}", name.unwrap_or_else(|| "mnt".into()))
    });
    Ok(crate::Mount { host_path, guest_path, mode })
}

/// `HOST[:GUEST]`. The guest path defaults to the file's own name at the root, so nothing of
/// where the file really lives travels with it.
pub fn parse_file(spec: &str) -> Result<crate::FileMount> {
    let (host, guest) = match spec.rsplit_once(':') {
        Some((h, g)) if !h.is_empty() => (h, Some(g.to_string())),
        _ => (spec, None),
    };
    if host.is_empty() {
        bail!("takes HOST[:GUEST], got {spec:?}");
    }
    let host_path = resolve(std::path::Path::new(host))?;
    let guest_path = guest.unwrap_or_else(|| {
        let name = host_path.file_name().map(|s| s.to_string_lossy().into_owned());
        format!("/{}", name.unwrap_or_else(|| "file".into()))
    });
    Ok(crate::FileMount { host_path, guest_path })
}

/// The one spelling of a host path, so a grant and an offer cannot name one directory two ways.
///
/// **This is where a child could otherwise widen what its parent handed on.** `Universe::Paths`
/// orders textually -- `shape.rs`'s `under` is a prefix test -- so `/work/../vault` *starts with*
/// `/work/` and passes a narrowing check against it, and `is_dir()` then opens the real target.
/// On the delegation edge the token is written by the guest, so a run holding `/work` could name
/// its way out of it; measured, a child read and wrote under a directory its parent never held.
/// A symlink inside the granted directory is the same escape by another spelling: `cap-std` stops
/// the *guest* following a link out of a preopen, and does not stop the *host* opening a
/// symlinked path as a new preopen.
///
/// Both close here, by resolving every host path the same way at every edge. Canonicalising
/// settles `..` and the symlink together; where the path is not there, a lexical walk settles
/// `..` alone, which is all that is left to settle -- authority may name a directory that does
/// not exist, and no offer can be made of one.
///
/// **This is the host half of a division section 4 states.** A path carrying `.`, `..`, a
/// trailing slash or no leading `/` is not a value of the path shape at all, so `microbe-core`
/// refuses a grant holding one at admission and names the field -- a backstop no capability can
/// forget, and the whole of what an algebra that cannot see a filesystem is able to do. The
/// symbolic link is the half only a host can close, and this function is where it closes: a
/// capability that builds a path value from anything but a [`crate::Mount`] has gone around it.
fn resolve(p: &std::path::Path) -> Result<std::path::PathBuf> {
    if !p.is_absolute() {
        bail!(
            "{}: a host path must be absolute. A relative one names a different directory \
             depending on where the command was run from, and a grant has to mean one thing",
            p.display()
        );
    }
    Ok(p.canonicalize().unwrap_or_else(|_| {
        use std::path::Component;
        let mut out = std::path::PathBuf::from("/");
        for c in p.components() {
            match c {
                Component::ParentDir => {
                    out.pop();
                }
                Component::Normal(s) => out.push(s),
                _ => {}
            }
        }
        out
    }))
}

/// The same spec, as something to actually hand over: the directory has to be there.
///
/// **A grant and an offer are checked differently, and this is the line between them.** Authority
/// may name a directory that does not exist -- a grant is what a run would be permitted if it
/// were there, and a launch that grants `/srv/data` on a machine without one has granted nothing
/// and broken nothing. An *offer* is a promise to hand something over, so an absent directory is
/// a mistake worth refusing before anything runs.
pub fn mount_from(spec: &str) -> Result<crate::Mount> {
    let mount = parse_dir(spec)?;
    if !mount.host_path.is_dir() {
        bail!("{}: not a directory", mount.host_path.display());
    }
    Ok(mount)
}

/// The same line for a single file: authority may name one that is not there, an offer may not.
pub fn file_from(spec: &str) -> Result<crate::FileMount> {
    let file = parse_file(spec)?;
    if !file.host_path.is_file() {
        bail!("{}: not a file. A directory is a mount.", file.host_path.display());
    }
    Ok(file)
}

/// Spawning another microbe, and handing it part of what this run holds.
///
/// **The one capability the incubator cannot answer any other way.** Section 3 lets how a
/// capability is answered change without a grant being rewritten; this one is excepted, because
/// its four operations dispatch to transitions of the model's own -- `open` to admission,
/// `start` and `join` to the transitions of those names, `close` to termination. There is
/// nothing here for an implementation to decide differently.
///
/// It narrows along **which spores a run may bring into being**, and spends along two
/// dimensions, `spawn.runs-spawned` and `spawn.live-runs`.
///
/// The field used to be absent, on the argument that the offered set already bounds what can be
/// spawned. It does not bound this: the offered set is the same for every run in the tree, so it
/// says what exists and not which of them *this* run may name. Between it and what the run holds
/// there was no way to say "this child may spawn `fmt` and not `deploy`", and handing on `spawn`
/// was all or nothing over the whole offered set. `files` is the same arrangement -- a finite set
/// the launch offers -- and has a field for the same reason.
pub struct Spawn;

pub const SPAWN: &str = microbe_core::quantity::SPAWN;
/// Which of the offered spores a run may bring into being. Unstated is top: every name it was
/// offered, which is what a plain `--grant spawn` means.
pub const SPAWN_NAMES: &str = microbe_core::quantity::SPAWN_NAMES;
/// The spores this launch offers: a loaded image and the declaration that travels with it,
/// neither of which a grant could hold.
pub const SPORES: Key<Vec<crate::SporeOffer>> = Key::new(SPAWN);

impl Capability for Spawn {
    fn name(&self) -> &'static str {
        SPAWN
    }

    fn about(&self) -> &'static str {
        "spawning offered spores, each holding no more than this run does. Costs runs-spawned \
         and live-runs"
    }

    fn interfaces(&self) -> &'static [&'static str] {
        &["microbe:abi/spawn"]
    }

    fn syntax(&self) -> Option<&'static str> {
        Some("NAME")
    }

    /// The universe is the spores this launch offers, exactly as `files`' is the files it
    /// offers: a grant naming one the launch never offered narrows within a universe that has no
    /// such name in it, which admission refuses rather than letting it cover nothing in silence.
    fn declare(&self, cx: &Declared<'_>) -> Result<microbe_core::grant::CapDecl> {
        let universe: BTreeSet<String> = cx
            .run
            .offers
            .get(SPORES)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .map(|s| s.name.clone())
            .collect();
        Ok(microbe_core::grant::CapDecl {
            fields: std::collections::BTreeMap::from([(
                SPAWN_NAMES.to_string(),
                Universe::Names(universe),
            )]),
            spends: std::collections::BTreeMap::from([
                (
                    microbe_core::quantity::RUNS_SPAWNED.to_string(),
                    microbe_core::quantity::Kind::Budget,
                ),
                (
                    microbe_core::quantity::LIVE_RUNS.to_string(),
                    microbe_core::quantity::Kind::Ceiling,
                ),
            ]),
        })
    }

    /// Which spores this grant names. No token is every spore the launch offered, which is what
    /// `--grant spawn` on its own has always meant.
    fn grant(&self, tokens: &[String]) -> Result<Restriction> {
        if tokens.is_empty() {
            return Ok(Restriction::default());
        }
        Ok(Restriction::from([(
            SPAWN_NAMES.to_string(),
            Val::Names(tokens.iter().cloned().collect()),
        )]))
    }

    /// **Nothing is decided at launch.** Every other capability asks its questions before the
    /// guest starts, because what it is about -- a variable, a mount, a stream -- is known then.
    /// A spawn is asked for while the run is going, against a spore it names then, so the
    /// decision is `transition::open`'s at the moment of the call and there is nothing to decide
    /// here. The grant still gates it: a run that does not hold `spawn` is refused by the model
    /// at the first `open`.
    fn requests(&self, _cx: &Declared<'_>) -> Vec<Cap> {
        Vec::new()
    }

    /// What the run was given to spawn, by the name it would name them with.
    ///
    /// An input and not a grant, like a file: this says what existed to be spawned, and the
    /// grant says whether the run could spawn at all. The path says which image it was and the
    /// bytes are not copied in -- so the image there may have changed since, exactly as a
    /// granted file may have.
    fn input(&self, run: &crate::ProcessRequest) -> Option<serde_json::Value> {
        let spores = run.offers.get(SPORES)?;
        (!spores.is_empty()).then(|| {
            spores.iter().map(|s| serde_json::json!({ "name": s.name, "path": s.path })).collect()
        })
    }
}
