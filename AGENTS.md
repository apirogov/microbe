# Working on microbe

## The check surface

Run all of it, and check the real exit codes. Never pipe `cargo fmt --check` into `head`/`tail`:
that masks the exit code and lets a violation through.

```sh
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
```

`cargo test` builds the fixtures itself, which needs the `wasm32-wasip2` target
(`rustup target add wasm32-wasip2`). Fixtures live in their own workspace under `fixtures/` --
excluded from the root workspace, because they compile for wasm and must never be pulled into a
host-target build.

Compute-heavy measurements run in `--release`. Mixing profiles makes it a different check.

## Layout

`crates/microbe` holds both sides, split by target. On the host it is the runtime another Rust
program embeds, including the image manifest and its custom-section codec; every runtime module
and dependency is `cfg(not(target_arch = "wasm32"))`, so a microbe never compiles wasmtime. On
every target it is the guest SDK, `microbe::guest` and `#[microbe::main]` -- on the host too, so
an editor analysing a microbe for the host still resolves it. It also holds the one copy of the
WIT (`crates/microbe/wit`), inside the crate so the published package carries it.
`crates/microbe-macros` is the `#[main]` proc macro, which Rust requires to be its own crate. The
`microbe` binary is `src/main.rs` behind the `cli` feature: a thin front end that must never
hold logic the library lacks. As a separate target it sees only the library's public API, so the
compiler holds that rule. `crates/microbe-fixtures` builds the test images and is the
one definition of where a fixture comes from, shared by every test crate that needs one.

The manifest was its own crate, on the rule that a file format should not have to link a
runtime. Nothing could use that: the check the manifest exists for reads the binary's real
imports through wasmtime and maps them through the capability registry, so the author-side tool
it was kept separate for cannot be written against the format as it stands.

`crates/microbe-core` is the algebra of authority and the state machine it drives -- sections 4,
5's refusal vocabulary, 6 and 7 -- with the theorems as invariants a property test checks after
every transition. It is **product code and the only copy of it**: `microbe` decides every
capability check here and runs every tree here, rather than holding a second reading of either.

It depends on nothing, and must never depend on wasmtime or on `microbe`. That is not
purity. It is what keeps the theorems checkable at the speed of a data structure, so the state
machine is driven by generated sequences instead of a handful of examples -- and a property test
that needed a runtime would be run rarely enough to stop catching anything.

**When the crate and the prose disagree about a rule, the prose is right and the crate is the
bug report.** What the product owns is the *shape* of the API -- what is a type, what a function
returns, what a caller is handed on a refusal -- and a change there is ordinary work. A change to
what a rule *means* is the model's, and goes through `docs/model/`.

## Conventions

Fixtures are real components compiled by the real toolchain -- there are no mocks of the runtime.
A stand-in that differs in type from a genuine `wasm32-wasip2` component hides exactly the
mismatches this project exists to catch.

Interface names carry versions, and a guest's version comes from whatever toolchain built it. Every
name comparison the host makes treats the `@version` suffix as optional.

`docs/model/` is the model: entities, the algebra of authority, the state machine and the
invariants. It is implementation-free by construction -- if a change to it mentions
a library, the change belongs in the spec instead. `docs/model/DECISIONS.md` is the record of
rulings and is the user's to write. `docs/cli.md` is the command walkthrough -- the fastest way to see the whole thing work.
`docs/spec.md` is THE spec: the requirements and principles the design is held to, the capability
catalogue and what bounds it, the image format, the enforcement layers, and the platform facts the
design rests on. Transient design notes go under
`.claude/superpowers/specs/` and stay uncommitted.
