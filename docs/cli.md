# The `microbe` command

A thin front end over the `microbe` library. Every decision it makes -- what an image may reach, how a
value is decoded, why a run stopped -- is the library's, so an embedding program gets the same
behaviour.

Build the command and the example images:

```sh
cargo build -p microbe --features cli
cargo build --manifest-path fixtures/Cargo.toml --target wasm32-wasip2 --release
export PATH="$PWD/target/debug:$PATH"
W=fixtures/target/wasm32-wasip2/release
```

## `microbe build` -- a source directory becomes a microbe

A microbe is an ordinary Rust program. What makes it a microbe is a `microbe.toml` beside its
`Cargo.toml`, declaring what it needs -- and a build that stamps that declaration into the image,
so the two travel together and cannot be separated.

`examples/redact/` is the whole of one:

```rust
// src/lib.rs -- one annotated function, no WIT and no bindings.
use regex::{NoExpand, Regex};

#[microbe::main]
fn redact(input: String) -> Result<String, String> {
    let patterns: Vec<String> = std::env::args().skip(1).collect();
    if patterns.is_empty() {
        return Err("usage: redact PATTERN...".into());
    }
    let mask = std::env::var("MASK").unwrap_or_else(|_| "[REDACTED]".into());
    let mut text = input;
    for pattern in &patterns {
        let re = Regex::new(pattern).map_err(|e| e.to_string())?;
        text = re.replace_all(&text, NoExpand(&mask)).into_owned();
    }
    Ok(text)
}
```

The signature is the whole of the interface. `string` in means the host feeds it stdin; `string`
out means the host writes the result to stdout; the `err` reaches stderr with a nonzero exit. Its
arguments are ordinary `std::env::args()`. The author wrote none of that down, and the same image
is callable by name through `microbe call` without a second entry point.

```toml
# microbe.toml
[microbe]
name    = "redact"
version = "0.1.0"

[requests.capabilities]
stdio  = { required = true }   # no input to redact without it
args   = { required = true }   # and no pattern without it
env    = {}                    # only for MASK, which has a default
random = {}                    # regex seeds its hash maps; withheld, the seed is fixed

[requests.env]
MASK = { default = "[REDACTED]" }
```

A capability is **optional unless it says otherwise** -- `log = {}` is a microbe that logs if it
is given the chance and works if it is not. Marking one required says the opposite: there is no
useful run without it, so a launch that withholds it is refused before anything starts rather
than after the first call comes back empty.

One command builds it:

```
$ microbe build examples/redact
built     examples/redact/redact.wasm
requests  4 capability/ies, 1 variable(s)
```

Capabilities are declared in the same words a grant uses -- `stdio`, `env`, `fs` -- not as
interface ids. An author listing interfaces would be listing things they never named: a stock Rust
guest imports `wasi:io/poll` and five `terminal-*` interfaces because `std` does, and their
versions come from whatever toolchain built it. **The build refuses an image that imports more
than its manifest declares**, so that mismatch is caught where the author can still fix it. That
is where `random` above came from -- left out, the build names the import `regex` brought in:

```
$ microbe build examples/redact
microbe: examples/redact/target/wasm32-wasip2/release/redact.wasm imports 1 interface(s) its manifest does not request:
  wasi:random/insecure-seed@0.2.6
add them to [requests].capabilities, or stop importing them
```

## `microbe inspect` -- what is this image, and what could it reach?

Imports are read out of the binary, so what it prints is a real upper bound on the image's
authority, not a declaration that might be wrong.

```
$ microbe inspect $W/microbe_fixture_wordcount.wasm
image     sha256:7031c720da91ef17e6c3858c0547296d8884cf6f117429a739f304772c6adb8a
imports   nothing -- there is no authority to grant it
runs      microbe-fixture:wordcount/counter@0.1.0#count -- stdin is its argument, its result is stdout
  microbe-fixture:wordcount/counter@0.1.0
    count: func(text: string) -> result<record { words: u32, chars: u32, lines: u32 }, variant { empty-input, too-long }>
```

```
$ microbe inspect $W/microbe-fixture-hello.wasm
image     sha256:227842135f284abaaa8189430afeb3f80517d33f6368e722f5f8f59b1f23b15b
imports   13 interfaces (its maximum authority)
            wasi:cli/environment@0.2.6
            wasi:cli/exit@0.2.6
            ...
runs      wasi:cli/run@0.2.0#run -- it does its own reading and writing, like a unix command
  wasi:cli/run@0.2.0
    run: func() -> result<_, _>
```

## `microbe call` -- a typed function, by name

The shape a microbe composes through. The signature comes from the binary, so arguments can be
checked and decoded for a function the command has never seen.

**Which path is the image's to decide, not a flag's.** An image that imports nothing is run as a
pure computation: the absence of authority is checked against the binary, so the answer is
reproducible and there is nothing to broker. Any other image is run with its authority brokered,
exactly as `run` brokers it, and takes the same grant flags. That matters because ordinary Rust
cannot hold to an empty import set -- growing a `Vec` links std's runtime, which imports the
whole of `wasi:cli` -- so a typed microbe written normally takes the second path.

`call` starts from `--profile pure`, not `run`'s `tool`: a typed function has always meant no
authority here, and a microbe that needs some has to say so.

```
$ microbe call $W/microbe_fixture_wordcount.wasm \
    'microbe-fixture:wordcount/counter#count' '"the quick brown fox"' --stats
ok({words: 4, chars: 19, lines: 1})
microbe: 2323 instructions, 21.4ms
```

JSON on both ends, for programmatic callers:

```
$ microbe call $W/microbe_fixture_wordcount.wasm 'microbe-fixture:wordcount/counter#count' \
    --json '{"text":"one\ntwo"}' --format json
{"ok":{"chars":7,"lines":2,"words":2}}
```

A typed `err` is a value, not a failure -- the call succeeded and returned it:

```
$ microbe call ... '""' --format json
{"err":{"empty-input":null}}
```

The `@version` is optional in an entry point, so
`microbe-fixture:wordcount/counter#count` resolves the same as
`microbe-fixture:wordcount/counter@0.1.0#count`. The package part is **not** optional: a bare
`counter#count` does not resolve, because matching drops the version suffix and nothing else.

## `microbe run` -- a program in a pipeline

Streams are inherited by default, so a microbe behaves like any other tool:

```
$ echo -n world | microbe run $W/microbe-fixture-hello.wasm -- one two
args: one,two
hello: world
```

The same image, granted nothing. It runs; it just cannot reach anything:

```
$ echo -n world | microbe run --profile pure --trace-caps $W/microbe-fixture-hello.wasm -- one
microbe: deny  stdio                        wasi:cli/stdin, wasi:cli/stdout, wasi:cli/stderr
microbe: deny  args                         wasi:cli/environment#args
microbe: deny  wall-clock                   wasi:clocks/wall-clock
microbe: deny  monotonic-clock              wasi:clocks/monotonic-clock
microbe: deny  random                       wasi:random/random, wasi:random/insecure, wasi:random/insecure-seed
```

Each line is one capability, by the name a grant uses, and the interfaces it gates.

The environment is not ambient. A variable is granted by name, and the grant and the value arrive
together:

```
$ echo -n world | microbe run --env GREETING=hi --trace-caps $W/microbe-fixture-hello.wasm
args:
hello: world
microbe: allow stdio                        wasi:cli/stdin, wasi:cli/stdout, wasi:cli/stderr
microbe: allow args                         wasi:cli/environment#args
microbe: allow env GREETING                 wasi:cli/environment#env
microbe: deny  wall-clock                   wasi:clocks/wall-clock
microbe: deny  monotonic-clock              wasi:clocks/monotonic-clock
microbe: deny  random                       wasi:random/random, wasi:random/insecure, wasi:random/insecure-seed
```

Use `--pass-env NAME` to grant one variable and take its value from the invoking environment.

Where an image carries a manifest, the declared names are the whole universe and `inspect` shows
them before anything runs:

```
$ microbe inspect examples/redact/redact.wasm
image     sha256:8f1d074c2c729cd84b443b7e3329e6f550eef5281f8a5f0d5ade627b9ea9dece
microbe   redact 0.1.0
asks for  args (required), env, random, stdio (required)
            $MASK -- default "[REDACTED]"
imports   14 interfaces (its maximum authority)
            ...
runs      main -- stdin is its argument, its result is stdout
    main: func(input: string) -> result<string, string>

$ echo 'export GITHUB_TOKEN=ghp_R8x2KqLm4ZpT7vNw9YbC3dFh6JsA1eUo5iGk' | \
    microbe run examples/redact/redact.wasm -- 'ghp_[A-Za-z0-9]{36}'
export GITHUB_TOKEN=[REDACTED]
```

A name the manifest never declared is an error rather than a silent grant -- otherwise the
operator would be the declarer and the file would stop meaning anything:

```
$ echo x | microbe run --env MASK=# --env SNEAKY=1 examples/redact/redact.wasm -- x
microbe: SNEAKY is not declared by redact: its manifest names MASK
```

A declared name marked `required` with no value refuses the launch the same way, so a tool never
starts half configured -- `MASK = { required = true }` with no `--env MASK` would say
`MASK is required by redact and was not supplied`. What the program itself refuses comes back as
its own error, the way any tool's does:

```
$ echo x | microbe run examples/redact/redact.wasm
usage: redact PATTERN...
```

Several microbes compose the way several programs do -- `microbe run a.wasm | microbe run
b.wasm`, with the shell holding the pipe. There is no `microbe pipeline` command and there will
not be one: a single command over several stages would have to say which grant belongs to which
stage, which is a configuration language growing inside an argument list, and the shell already
gives each stage an invocation of its own to spell its grant in. A program that wants the
stages in one process, sharing one accounting, calls `Runtime::run_pipeline` instead.

## A filter is run the same way

Not every microbe is a program. One can instead export `microbe:abi/tool`, whose `run` takes the
three streams as arguments rather than looking them up:

```
run: func(stdin: input-stream, stdout: output-stream, stderr: output-stream) -> result<_, u8>
```

Nothing about the command line changes. The shape of what the image exports decides how it is
driven, there is no flag that overrides it, and `inspect` says which:

```
$ microbe inspect $W/microbe_fixture_filter.wasm
image     sha256:97e4534d1175f5abcba92ad429ed1337332b0ea6c30d9e57b9da9157da7a5d30
imports   13 interfaces (its maximum authority)
            ...
runs      microbe:abi/tool@0.1.0#run -- it is handed its three ends and streams through them
  microbe:abi/tool@0.1.0
    run: func(stdin: own<resource>, stdout: own<resource>, stderr: own<resource>) -> result<_, u8>

$ echo -n 'shout this' | microbe run $W/microbe_fixture_filter.wasm
SHOUT THISshouted 10 bytes
```

Two things it buys, and one it does not.

It **streams**: the guest pulls and pushes a chunk at a time, so a filter runs on more input than
it could ever allocate. And its streams are **handed in per call**, so the host can wire either
end to anything -- a file, a pipe, bytes in memory, eventually another microbe's output -- with
nothing bound into the instance beforehand.

A filter is also still a std Rust program, so `println!`, `std::io::stdin` and its panic message
still work -- but **the handles own the streams**. Input belongs to the stdin handle, so
`std::io::stdin` reads nothing, and a `println!` goes to stderr so it cannot corrupt what the
filter writes to stdout. This fixture reads five bytes through the handle, then tries
`std::io::stdin` for the rest:

```
$ echo -n 'HEAD-and-the-tail' | microbe run $W/microbe_fixture_chatter.wasm
handle read: "HEAD-"
std::io::stdin read: ""
handle-stderr
eprintln
```

Two routes to one input would race for one read position, so the signature wins. stderr is
never taken, so a panic message always lands.

What it does not buy is less authority. The import list above says thirteen, the same as a
program's, because Rust's own runtime reaches for `wasi:cli` whatever the guest asked for. The
grant is what decides, as always: under `--profile pure` the filter still runs, reads end of
input immediately and writes nowhere, because a signature with no failure case gets the empty
state rather than a refusal.

## One function, however you reach it

A microbe is one typed function. It is not a program *or* a filter *or* a function -- those are
*presentations* the host puts on a function, chosen by reading its signature, and the guest
writes none of them. The `greet` fixture is the whole of a microbe:

```rust
#[microbe::main]
fn greet(name: String) -> String {
    let greeting = std::env::var("GREETING").unwrap_or_else(|_| "hello".into());
    format!("{greeting}, {}!", name.trim_end())
}
```

No `fn main`, no filter implementation, no adapter, and no WIT -- the macro derives the world
from the Rust signature, and the export is always called `main` because that is the name entry
resolution looks for. `inspect` says what the host will do with it:

```
$ microbe inspect $W/microbe_fixture_greet.wasm
image     sha256:c20ecf80bfef2222d1e7a0e5644864f82c7a5baf78114ec6b4904a11e836941b
imports   13 interfaces (its maximum authority)
            ...
runs      main -- stdin is its argument, its result is stdout
    main: func(name: string) -> string
```

Two routes to the same function, under the same grant:

```
$ printf 'world\n' | microbe run --env GREETING=hi $W/microbe_fixture_greet.wasm
hi, world!

$ microbe call --env GREETING=hi $W/microbe_fixture_greet.wasm main '"world"'
"hi, world!"
```

Withhold the variable and both still run, each seeing the name unset rather than an error --
the capability is withheld, not the interface, so the guest's own default shows through:

```
$ printf 'world\n' | microbe run $W/microbe_fixture_greet.wasm
hello, world!
```

### The shapes

Which presentation applies is read off the signature, and nothing else is consulted. The two
older entry points are rows of this table rather than special cases:

| signature | what `microbe run` does |
|---|---|
| `func() -> result<_, _>` | nothing: it reads and writes for itself. *This is `wasi:cli/run`.* |
| `func(string) -> string` | stdin is the argument, the result is stdout |
| `func(list<u8>) -> list<u8>` | the same, as bytes |
| `func(input-stream, output-stream, output-stream) -> result<_, u8>` | handed its three ends, streaming. *This is `microbe:abi/tool`.* |
| anything else | stdin is one JSON document of its parameters, the result is JSON |

A `result` in any of them says failure: an integer error *is* the exit status, and anything
else is written to stderr with a status of 1. So a pure typed function, written as nothing but
a function, runs on a pipe:

```
$ echo -n 'a b c' | microbe run $W/microbe_fixture_wordcount.wasm
{words: 3, chars: 5, lines: 1}

$ echo -n '' | microbe run $W/microbe_fixture_wordcount.wasm; echo "exit $?"
empty-input
exit 1
```

A signature the blessed rows cannot fit takes the last one, so multi-parameter functions are
reachable too:

```
$ echo '{"text":"hi","times":3}' | microbe run --entry 'microbe:derived/api#shout' derived.wasm
["HI","HI","HI"]

$ echo '["hi",2]' | microbe run --entry 'microbe:derived/api#shout' derived.wasm
["HI","HI"]
```

**The JSON row is matched last**, so `func(string) -> string` still takes a plain line rather
than demanding `"a line"` with quotes -- and the feed decides the dialect, so a text-fed
function answers in WAVE and a JSON-fed one answers in JSON:

```
$ echo -n 'a b c' | microbe run --entry 'microbe:derived/api#measure' derived.wasm
{words: 3, chars: 5}
```

**Empty stdin is not an empty document.** A `string` parameter can be fed nothing, because `""`
is a value; no JSON text is, so this is refused rather than read as `{}` and blamed on the
function for the parameters it never received:

```
$ microbe run --entry 'microbe:derived/api#shout' derived.wasm < /dev/null
microbe: `microbe:derived/api#shout` takes 2 parameters -- `text`, `times`, and nothing arrived
on stdin. Pipe a JSON object keyed by parameter name -- or a positional array -- or name the
arguments with `microbe call`.
[exit 64]
```

That is a usage error, raised before anything is instantiated, so it carries neither a ceiling's
exit status nor a guest's.

**What is still not reachable from a pipe** is a signature carrying a handle outside the blessed
three positions, several results, a recursive type, or an integer past 2^53 that must stay exact
-- all edges of the JSON mapping, shared with `microbe call --json`. `microbe call` drives those
with real values.

### Choosing, where there is a choice

An image exporting several functions has to say which one `microbe run` drives. Four things can,
most specific first:

1. `--entry 'interface#function'` on the command line.
2. The image manifest's `entry` -- its own default, like a container's `ENTRYPOINT`. It is
   checked against the real exports at load, because the binary is the source of truth.
3. An export called `main`, or `wasi:cli/run`'s `run`, which is what the platform calls `main`.
   Ours wins where an image has both.
4. The only export there is.

Falling off the end is a refusal that lists the signatures, never a silent pick among equals.

### Where the annotation stops

`#[microbe::main]` covers every row of the table, the streaming one included -- it knows
the scalars, `String`, `Vec<T>`, `Option<T>`, `Result<T, E>` and the three stream handles, and it
maps a snake_case parameter to the kebab-case name a JSON caller keys on.

A record or a variant is where it stops. Those want a `wit_bindgen::generate!` of their own, and
the macro says so with a compile error rather than approximating -- a macro that half-works is
worse than one that points at the thing that does.

## `--dir` -- a directory, and nothing beside it

A grant names a host directory, what the guest calls it, and what may be done in it. The guest
learns nothing of where the directory really is: it sees the name it was given and no path above
it.

```
$ mkdir -p /tmp/demo/work /tmp/demo/other
$ echo 'hello from the host' > /tmp/demo/work/in.txt
$ echo 'not granted'         > /tmp/demo/other/secret.txt

$ microbe run --dir /tmp/demo/work:/work:ro $W/microbe-fixture-dir.wasm -- read /work/in.txt
ok: hello from the host
```

The directory next to it exists, and does not exist for the microbe:

```
$ microbe run --dir /tmp/demo/work:/work:ro $W/microbe-fixture-dir.wasm -- read /other/secret.txt
denied: absent
```

**Read-only is the default**, so a grant that writes has to say so:

```
$ microbe run --dir /tmp/demo/work:/work $W/microbe-fixture-dir.wasm -- write /work/out.txt hi
denied: access

$ microbe run --dir /tmp/demo/work:/work:rw $W/microbe-fixture-dir.wasm -- write /work/out.txt hi
ok: written
```

**Each directory carries its own mode.** A grant holds the set that may be read and the set that
may be written, so a source tree in and an output directory out is one grant:

```
$ microbe run --dir /tmp/demo/src:/src:ro --dir /tmp/demo/out:/out:rw --trace-caps \
    $W/microbe-fixture-dir.wasm -- write /out/copy.txt data
ok: written
microbe: allow stdio                        wasi:cli/stdin, wasi:cli/stdout, wasi:cli/stderr
microbe: allow args                         wasi:cli/environment#args
microbe: allow fs /tmp/demo/src ro          wasi:filesystem/types, wasi:filesystem/preopens
microbe: allow fs /tmp/demo/out rw          wasi:filesystem/types, wasi:filesystem/preopens
microbe: deny  wall-clock                   wasi:clocks/wall-clock
microbe: deny  monotonic-clock              wasi:clocks/monotonic-clock
microbe: deny  random                       wasi:random/random, wasi:random/insecure, wasi:random/insecure-seed
```

A mount is checked against the grant before it is opened, so asking to write where only reading is
granted is refused outright -- the run does not get a read-only directory as a consolation, because
it said what it would do and may not do it.

### What a mount contains

**The mount is the namespace, not a view onto a larger one.** Measured rather than assumed:

| attempt | answer |
| --- | --- |
| a symlink inside the mount pointing to a sibling | **resolves** -- the control, or the rest would mean nothing |
| a symlink inside the mount pointing *out* of it | refused |
| `/work/../secret.txt` | refused |
| the host path of a file outside the mount | not a name the guest has |

Containment is `cap-std`'s capability-based directory handle, not path checking in this
repository, and `crates/microbe/tests/containment.rs` is where it is held to it.

**Read-only means every way of changing it** -- writing, removing, creating a directory, renaming
-- each refused, with read-write permitting each as the control. The tests check the directory
afterwards rather than the refusal message, since an operation that answers *denied* and mutates
anyway would satisfy any test that only read the answer.

There is no mode that makes a refusal harsher. A run that was not granted a directory has no
preopen for it, so the directory does not exist as far as it is concerned, and a run reaching for
an interface the host never wired fails to instantiate at all. Both are the boundary rather than a
reaction to crossing it.

## `--file` -- one file, with no directory around it

A bind mount is heavy for the common case of handing a microbe a config file: granting the
directory grants everything beside it. `--file` grants the file.

```
$ microbe run --file /etc/myapp/app.toml $W/microbe-fixture-dir.wasm -- read /app.toml
ok: key = value

$ microbe run --file /etc/myapp/app.toml $W/microbe-fixture-dir.wasm -- list /
ok: app.toml                      # its real neighbours are not there
```

`files` is **its own capability**, not a way of writing `fs`: a run told it holds `fs` would
reasonably expect to open a path, and this has no namespace to open one in. `granted()` says
`files`, and a run can hold one without the other.

**Read-only, always.** Somewhere to write is a directory, which is `--dir`. The reason is
mechanical: WASI has no pre-opened file, so the host makes a directory holding the granted file
as a **hardlink** -- and a guest that *replaced* the file rather than rewriting it, by writing a
temporary and renaming over it, would leave the original untouched while believing it had
written. A hardlink rather than a symlink because a symlink out of a preopened directory is
refused by the sandbox, as the containment tests show.

Where the file is on a different filesystem from the host's temporary directory, no hardlink can
be made and the run sees a copy taken at launch. The command says so when that happens, because
a copy is a snapshot and that is a different promise.

**A grant for a file nobody passed in is refused.** `--file` offers a file *and* grants it;
`--grant files=HOST` grants without offering, which is how a launch hands over one of several
files it passed in. The two have to agree, because a grant naming a file no `--file` passed in can
never apply to anything:

```
$ microbe run --file /etc/myapp/app.toml --grant files=/etc/myapp/secret.key tool.wasm
microbe: /etc/myapp/secret.key is granted on files but this launch does not offer it: it offers /etc/myapp/app.toml
```

That is the same answer `--env` gives for a variable the image never declared, and for the same
reason: a grant that covers nothing is a typo, and failing silently is worse than failing.

A run record names the file by host path and by where the guest found it, so an audit says which
file was handed over. The bytes are not copied in: a record travels, and a file a run was given
is not always one to put in it.

## `--grant` -- the one grant flag

`--grant CAP` or `--grant CAP=ARG`, repeatable. A profile is sugar for a set of these, and
`--grant` adds to whichever one was chosen. The capability reads its own argument, so this one
flag covers every capability the host brokers, including one an embedder added.

**`--spore NAME=PATH` offers a spore this run may spawn**, and `--grant spawn` lets it. The two
are separate on purpose, as `--file` and `files` are: offering says what exists, granting says
whether this run may reach it.

```
$ microbe run --grant spawn --spore fmt=formatter.wasm agent.wasm
```

The microbe names `fmt` and hands on part of what it holds; a name nobody offered comes back
`unknown-spore`, and a capability the parent does not hold comes back `denied` rather than
being handed over.

**A parent narrows what it hands on, in this same spelling.** What it passes to `open` is
`CAP[=ARG]`, read by the capability that owns the argument -- so a run granted a directory
read-write can hand its child the same directory read-only, and the child's write is refused
while its read goes on working:

```
$ microbe run --grant spawn --dir /srv/work:rw --grant fs=/srv/work:rw \
    --spore scan=scanner.wasm agent.wasm
```

and the agent hands on `fs=/srv/work:ro`. Asking for more than it holds -- `:rw` where it holds
`:ro`, or a path outside what it was given -- is `denied` naming the capability, rather than
quietly handed over as less than was asked for.

**A host path is absolute, and resolved before it becomes authority.** The token here is the
*guest's*, and path authority is ordered by prefix, so `/srv/work/../elsewhere` would read as
lying under `/srv/work` if it were taken at its word -- as would a symlink inside the granted
directory, which the sandbox stops the guest following and does not stop the host preopening.
Both are resolved at every edge, by the same parser the grant and the offer share, so one
directory has one spelling and a child cannot name its way out of what it was handed. A relative
path is refused where it is written, since it names a different directory depending on where the
command was run from. A child is **a run inside its parent's**, so what it spends is spent out of
its parent's allowance -- two children share one memory ceiling rather than each receiving it,
and `--fuel`, `--memory` and the spawn bounds hold over the whole subtree. That is the point: a
microbe cannot get more by delegating than it was given.

**Where the image carries a manifest, both directions are checked before anything runs.** A
capability it marked required and this launch does not grant:

```
$ microbe run --profile pure --grant args redact.wasm -- x
microbe: stdio is required by this image, and this launch does not grant it
```

and a capability granted that the image never asks for:

```
$ microbe run --grant wall-clock redact.wasm -- x
microbe: wall-clock is granted but this image never asks for it, so nothing would use it
```

The second is the same answer `--env` and `--file` give, for the same reason: authority wired in
for code that never asked for it reaches nothing, so saying so beats doing it. The first is the
one that is new -- it is the image's own claim that there is no useful run without this, and an
operator withholding it gets told rather than getting a program with nothing to reach.

**A profile is narrowed by the manifest; an explicit `--grant` is not.** `--profile tool` means
"the usual set for a tool", which is a guess made before reading the image, so it hands over only
what the image also asks for -- otherwise the default launch of a filter that never wanted `args`
would be refused for holding one. `--grant` is an instruction rather than a guess, so it is
refused instead of quietly trimmed.

`microbe capabilities` is the registry listing itself -- not a list written down beside it, so
it cannot drift from what is really offered:

```
$ microbe capabilities
--grant stdio                      the standard streams. Withheld, input is at its end and output goes nowhere
                                   gates wasi:cli/stdin, wasi:cli/stdout, wasi:cli/stderr
--grant args                       the command-line arguments. Withheld, the list is empty
                                   gates wasi:cli/environment#args
--grant env=NAME                   one environment variable, by name. Withheld, the name is simply unset
                                   gates wasi:cli/environment#env
--grant fs=HOST[:GUEST][:ro|rw]    a directory and everything under it. Withheld, there are no preopens at all
                                   gates wasi:filesystem/types, wasi:filesystem/preopens
--grant files=HOST[:GUEST]         one file, by path, with nothing beside it. Read-only. Withheld, it is not there
                                   gates wasi:filesystem/types, wasi:filesystem/preopens
--grant wall-clock                 the time of day. Withheld, a clock stopped at an instant the operator chooses
                                   gates wasi:clocks/wall-clock
--grant monotonic-clock            elapsed time. Withheld, a clock that never advances
                                   gates wasi:clocks/monotonic-clock
--grant random                     entropy. Withheld, the same bytes every run, from a seed the operator chooses
                                   gates wasi:random/random, wasi:random/insecure, wasi:random/insecure-seed
--grant spawn=NAME                 spawning offered spores, each holding no more than this run does. Costs runs-spawned and live-runs
                                   gates microbe:abi/spawn
```

`--env`, `--dir` and `--file` remain, and grant as well as offer: two of them carry something a
grant does not -- `--env NAME=VALUE` supplies the value, `--dir HOST:GUEST` names the place in
the guest -- so they are the flags for *handing something over*, where `--grant` is the flag for
*allowing* it.

**What is withheld answers with nothing.** For most capabilities there is nothing to hand over: no
streams are wired, the environment is an empty list, there are no preopens. A clock answers
whatever you do, so a withheld one is frozen at the epoch, and a withheld generator is a fixed
stream of bytes. One rule, rather than a list of which capability fails in which way.

```
$ microbe run --profile tool $W/microbe-fixture-ambient.wasm
wall: 0
monotonic: 0
random: 10011767297622359521      # the same number every run
socket: PermissionDenied
cwd: NotFound
cwd-name: /

$ microbe run --profile tool --grant wall-clock --grant monotonic-clock --grant random \
    $W/microbe-fixture-ambient.wasm
wall: 1795729101
monotonic: 4869
random: 13884753114292922609      # a different one each time
socket: PermissionDenied
cwd: NotFound
cwd-name: /
```

The last three lines are what no grant reaches: there is no network capability, so a socket is
refused; with no directory granted there is no working directory to open; and the working
directory's name is `/`, not the host directory the command was started from.

Two things follow. A run granted neither clock nor randomness is **reproducible** -- the
determinism the compute flavour gets by having no imports at all, reached through the same door.
And **no capability implies another**: `std::fs` imports the wall clock for file timestamps, but a
run granted a directory and no clock reads real files whose timestamps are simply constant.

### What it answers with is yours to choose

The constant is launch configuration, not part of the grant -- the grant says a capability is
withheld, these say what the run sees instead, exactly as `--env NAME=VALUE` supplies a value for
a name the grant allows.

```
$ microbe run --clock-at 1709251200 --seed 42 $W/microbe-fixture-ambient.wasm
wall: 1709251200
monotonic: 0
random: 1476067696826189616      # the same, for that seed, forever
socket: PermissionDenied
cwd: NotFound
cwd-name: /
```

Asking what a *withheld* capability answers with while also granting it is one question with two
answers, so it is refused rather than quietly preferring one:

```
$ microbe run --grant wall-clock --clock-at 1709251200 report.wasm
microbe: --clock-at says what a withheld wall-clock answers with, and --grant wall-clock says it
         is not withheld. Pass one.
```

## `--record` -- what the run was

```
$ microbe run --clock-at 1709251200 --seed 42 --record run.json report.wasm
```

```json
{
  "image": { "digest": "sha256:121195de66f5...", "name": "report", "version": "0.1.0" },
  "entry": "wasi:cli/run@0.2.0#run",

  "grant": { "held": {
    "args": {}, "stdio": {},
    "fs": { "read": { "paths": ["/srv/in"] }, "write": { "paths": [] } }
  } },
  "inputs":      { "args": ["--brief"], "env": { "TZ": "UTC" }, "stdio": { "stdin": "inherit" } },
  "substitutes": {
    "wall-clock": { "at": 1709251200 },
    "monotonic-clock": { "frozen": true },
    "random": { "seed": 42 }
  },
  "limits":      { "memory": 67108864, "wall_ms": 5000, "output": 16777216 },

  "outcome": { "exit": "ok", "stdout_sha256": "ff7dc214..." },
  "audit": [
    { "cap": "stdio", "verdict": "allow" },
    { "cap": "wall-clock", "verdict": "deny", "reason": "not granted" }
  ]
}
```

`grant` is read off the grant itself rather than written out field by field, so every capability
the run held appears under its own name with its narrowing in its own field names -- including
one an embedder added that this command has never heard of. A capability that narrows along
nothing has an empty object, which is how "held, unrestricted" is told from "not held".

`inputs` and `substitutes` are keyed the same way, by capability name, so one capability reads
the same in both halves: `grant.held["fs"]` is what a run was allowed to reach and
`inputs["fs"]` is what was there to reach. The difference is where the text comes from. `grant`
is derived, because a grant describes itself; what a capability was handed does not describe
itself, so each capability is asked how its own offer reads -- and may answer *nothing*, which
is how a capability holding a credential keeps it out of a file people pass around.

Each value says what kind of thing it is -- `paths` here, `names` elsewhere -- because a path
is a prefix and a name is not, and a reader that could not tell them apart would not know
whether `/etc` meant the directory or everything under it.

The split is what an audit reads: `grant`, `inputs`, `substitutes` and `limits` are what the run
was **given**, `audit` is **what it then asked for and what was decided**, and `outcome` is how it
ended. A field that is none of those does not belong in the file. An empty one is left out rather
than written as null, so a record of a run that was given nothing is short.

`entry` is the function that was driven, written out in full rather than left to be re-resolved:
an image can export several, and a record naming only the image would describe a different run
the moment the default moved. It is not a *kind* of run, because a microbe does not have one --
what the host did with that function was read off its own signature.

**The digest is the identity and the name is a label.** Nothing stops an author rebuilding with
changes and keeping `0.1.0`, so the name is what the image calls itself and anything matching a
record to an image matches on the digest. Docker makes the same split: a registry resolves
`name:tag` to a digest, tags move, and a deployment that wants the same bytes pins the digest.

**The record states facts and draws no conclusions.** It carries no verdict about whether the
run could be repeated, and the omission is deliberate. Such a flag can only be computed from the
grant, and derived-from-the-grant is not the same as checkable-against-the-world: a run granted
no clock and no generator can still read a directory whose files have changed since, an input
the record does not hold, or a spore whose image was replaced. Asserting the second while
computing the first misleads exactly the reader who trusts it. The grant is in the file; what
follows from it is the reader's to decide.

What a run *read* is likewise recorded as a mode and never as bytes -- `inputs.stdio.stdin`
says `empty`, `bytes`, `inherit` or `pipe`. Capturing the bytes would make a record a thing people
cannot pass around, and would need doing again for every capability that reaches the world.

## Asking what you hold

A microbe can ask, through `microbe:abi/introspect`, and branch on the answer. Without it the only
way to discover authority is to try and read the failure -- so a well-written microbe could not
degrade *on purpose*, which is what the design asks of it.

```
$ microbe run $W/microbe-fixture-asks.wasm
granted: args,stdio
digest: d5e83f08ac096262
allows elapsed: 5000
allows fuel: unbounded
allows memory: 67108864
at: unknown -- no wall-clock, so this report is not timestamped

$ microbe run --grant wall-clock $W/microbe-fixture-asks.wasm
granted: args,stdio,wall-clock
digest: d5e83f08ac096262
allows elapsed: 5000
allows fuel: unbounded
allows memory: 67108864
at: 1795729114
```

The `allows` lines are what it is **held to**, which is how a microbe that knows its own floor
stops on its first instruction instead of dying halfway -- a manifest cannot ask for a quantity,
so the claim has to live with the party that can check it. The defaults above are a 5-second
wall clock, no instruction budget and 64 MiB; set them and it sees the new bounds:

```
$ microbe run --memory 32MiB --wall 3s --fuel 5000000 $W/microbe-fixture-asks.wasm
granted: args,stdio
digest: d5e83f08ac096262
allows elapsed: 3000
allows fuel: 5000000
allows memory: 33554432
at: unknown -- no wall-clock, so this report is not timestamped
```

`elapsed` is **how long the run may take, not when it must be finished by** -- a duration, never
an instant, so no reading of it says what day it is. These are bounds rather than balances, which
is why they tell no time at all: a bound is a constant and two reads of it agree. A *balance* on
`elapsed` would be a monotonic clock reachable without the capability; that is accepted for when
it is built, and it waits for the caller that wants it.

It is **not itself a capability**: there is nothing to grant, because knowing you were not given a
clock is not a clock. So it is answered under a policy that grants nothing, it never appears in
its own list, and no audit row mentions it.

The host answers from the same policy every other check goes through, so what a run is *told* and
what it is *refused* cannot disagree -- there is no second list to keep in step.

### Writing a microbe that asks

One dependency and one annotation, whatever shape the microbe is:

```toml
microbe = { path = "crates/microbe" }
```

Inside the function, ordinary Rust reaches whatever the grant allows -- `println!` the granted
streams, `std::env::var` the granted environment, `std::fs` the granted directories. The SDK adds
what a grant cannot: asking what one holds, rather than discovering it by failing.

```rust
#[microbe::main]
fn report(input: String) -> String {
    if !microbe::guest::holds("wall-clock") {
        eprintln!("no clock, so this report is not timestamped");
    }
    if microbe::guest::allowance("memory").is_some_and(|b| b < 64 << 20) {
        microbe::guest::exit(3);     // a real status; `std::process::exit` loses the number
    }
    input
}
```

A streaming microbe is the same annotation on the signature that takes the three handles:

```rust
use microbe::guest::{InputStream, OutputStream};

#[microbe::main]
fn shout(stdin: InputStream, stdout: OutputStream, stderr: OutputStream) -> Result<(), u8> { .. }
```

The SDK generates from the one `wit/`, in `crates/microbe/wit`, so there is no copy to drift. A microbe
whose signature is not the streaming one exports no `microbe:abi/tool`: the unused half costs an
import that `wit-component` drops.

## Exit codes

A guest's own exit passes through. A run the host stopped gets its own code, so a caller can tell
the difference without parsing anything.

| Code | Meaning |
| --- | --- |
| 0 | the guest succeeded |
| 1 | the guest failed (WASI 0.2 carries no number of its own; see `docs/spec.md`) |
| 64 | the command itself failed -- bad arguments, a refused image, a missing entry point |
| 70 | the guest trapped |
| 71 | the wall-clock budget ran out |
| 72 | the instruction budget ran out |
| 73 | it asked for more memory than its ceiling |
| 74 | it asked for a table larger than its ceiling |
| 75 | the image does not fit this run's ceilings, so it never started |

```
$ microbe run --wall 200ms $W/microbe-fixture-spin.wasm; echo $?
microbe: stopped -- the wall-clock budget of 200ms ran out
71

$ microbe run --wall 30s --fuel 5000000 $W/microbe-fixture-spin.wasm; echo $?
microbe: stopped -- the instruction budget ran out
72

$ microbe run --memory 32MiB --capture $W/microbe-fixture-hog.wasm; echo $?
allocated 8 MiB
allocated 16 MiB
allocated 24 MiB
memory allocation of 8388608 bytes failed
note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace
microbe: stopped -- it asked for more than 32.0 MiB
73
```

## Limits

`--memory 64MiB`, `--wall 5s`, `--fuel N`, `--output 16MiB` apply to both `call` and `run`.

`--spawns N` and `--live-runs N` bound delegation, and hold over the whole subtree rather than
over one run: `--spawns` is a budget that does not come back when a child ends, so a chain of
depth *k* costs *k*; `--live-runs` is a ceiling that does, and because a parent outlives its
children it bounds depth as well as breadth. Both unbounded when unsaid, which is the normal
case -- a tree nobody bounded is what you get unless you ask.

```
$ microbe run --grant spawn --spawns 1 --spore hello=hello.wasm nursery.wasm -- 2 hello stdio
child 1(0) said: hello:
open 2 exhausted: spawn.runs-spawned
```

Fuel is the deterministic bound -- the same program stops at the same instruction every time --
and the wall clock is the wall clock. `--output` caps a captured stream: past the ceiling writes
are dropped and the truncation is reported, rather than the guest being killed for being verbose.

Three more ceilings are the library's rather than the command's, because no flag has needed them
yet. Table size and instance count are per run (`Limits`); recursion depth is per runtime
(`Runtime::builder().stack(..)`), because wasmtime sets the stack on the engine and every run on
one runtime is held to the same depth. The instance ceiling is an **admission check**: a
component's instance count is fixed when it is built, so the answer comes before the first
instruction and the run never starts -- exit 75, not a trap.
