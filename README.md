# microbe

Small sandboxed programs that declare what they need, and get nothing else.

A microbe is a WebAssembly component (WASI 0.2) with a manifest built into it. The manifest
declares the capabilities and environment variables the program may use. When it runs, the host
grants only what the manifest declares and the operator passes. Files, clocks, randomness and
the environment are all closed by default. A capability that is withheld returns nothing rather
than crashing the program.

> **Experimental.** The API, the manifest format and the command line will change between
> releases.

## Write one

```sh
cargo install microbe --features cli
rustup target add wasm32-wasip2
```

A microbe is one annotated function, and it behaves like any other Unix tool: stdin is its
`input`, `Ok` goes to stdout, `Err` goes to stderr with a nonzero exit, and its arguments are
`std::env::args()`. This one masks every match of the patterns it is given, such as API tokens
in a log, before the text goes anywhere else.

```toml
# Cargo.toml
[lib]
crate-type = ["cdylib"]

[dependencies]
microbe = "0.0.1"
regex = "1"
```

```rust
// src/lib.rs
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

The manifest says what it may touch: its streams and arguments, which it cannot work without,
and one optional environment variable.

```toml
# microbe.toml
[microbe]
name    = "redact"
version = "0.1.0"

[requests.capabilities]
stdio  = { required = true }
args   = { required = true }
env    = {}
random = {}  # regex seeds its hash maps; without it the seed is fixed

[requests.env]
MASK = { default = "[REDACTED]" }
```

`microbe build` compiles it and stamps the manifest into the image. It refuses the build if the
binary imports more than the manifest declares. Leave out the `random` line above and the build
names the import that `regex` brought in:

```console
$ microbe build .
microbe: ./target/wasm32-wasip2/release/redact.wasm imports 1 interface(s) its manifest does not request:
  wasi:random/insecure-seed@0.2.6
add them to [requests].capabilities, or stop importing them
```

With it, the build succeeds:

```console
$ microbe build .
built     ./redact.wasm
requests  4 capability/ies, 1 variable(s)
```

## Run it

Pipe a file in, pass patterns as arguments, and pipe the result on:

```console
$ cat deploy.log
deploy started by ci
export GITHUB_TOKEN=ghp_R8x2KqLm4ZpT7vNw9YbC3dFh6JsA1eUo5iGk
aws configure set aws_access_key_id AKIAIOSFODNN7EXAMPLE
deploy finished

$ microbe run redact.wasm -- 'ghp_[A-Za-z0-9]{36}' 'AKIA[0-9A-Z]{16}' < deploy.log
deploy started by ci
export GITHUB_TOKEN=[REDACTED]
aws configure set aws_access_key_id [REDACTED]
deploy finished

$ cat deploy.log | microbe run --env 'MASK=****' redact.wasm -- 'ghp_\w+' 'AKIA\w+' | grep aws
aws configure set aws_access_key_id ****
```

Mistakes come back the way they would from any tool, on stderr with a nonzero exit:

```console
$ microbe run redact.wasm < deploy.log
usage: redact PATTERN...

$ microbe run redact.wasm -- 'ghp_[' < deploy.log
regex parse error:
    ghp_[
        ^
error: unclosed character class
```

A launch that breaks the manifest is refused before the program starts:

```console
$ microbe run --env HOME=/root redact.wasm -- x < deploy.log
microbe: HOME is not declared by redact: its manifest names MASK

$ microbe run --profile pure --grant stdio redact.wasm -- x < deploy.log
microbe: args is required by this image, and this launch does not grant it
```

`microbe inspect` shows what an image asks for before you run it:

```console
$ microbe inspect redact.wasm
image     sha256:be8b945a...
microbe   redact 0.1.0
asks for  args (required), env, random, stdio (required)
            $MASK -- default "[REDACTED]"
imports   14 interfaces (its maximum authority)
...
runs      main -- stdin is its argument, its result is stdout
```

`microbe run --help` lists every grant (`--env`, `--dir`, `--file`, ...) and every limit
(`--memory`, `--wall`, `--fuel`).

## Embed it

To run microbes from your own Rust program, depend on `microbe` without the `cli` feature:

```rust
use microbe::{Policy, ProcessRequest, Runtime, Stdin, Stdout, entry, manifest};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let bytes = std::fs::read("redact.wasm")?;
    let rt = Runtime::new()?;
    let image = rt.load(&bytes)?;
    let manifest = manifest::extract(&bytes)?;
    let main = entry::resolve(&rt, &image, Some(&manifest), None)?;

    let request = ProcessRequest {
        manifest: Some(manifest),
        args: vec!["ghp_[A-Za-z0-9]{36}".into()],
        policy: Policy::pure().with_stdio().with_args(),
        stdin: Stdin::Bytes(b"token: ghp_R8x2KqLm4ZpT7vNw9YbC3dFh6JsA1eUo5iGk".to_vec()),
        stdout: Stdout::Capture,
        ..Default::default()
    };
    let out = rt.run_projected(&image, &main, request).await?;
    assert_eq!(out.stdout_utf8(), "token: [REDACTED]");
    Ok(())
}
```

## Crates

`microbe` is the one you depend on, both to write a microbe and to embed the runtime. Built for
wasm it is only the SDK, so a microbe never compiles the runtime. The other two are its
internals: `microbe-macros` is the `#[microbe::main]` macro (Rust requires a proc macro to be its
own crate), and `microbe-core` holds the authority rules the runtime enforces.

## License

AGPL-3.0-or-later
