//! CLI acceptance tests: the command is driven the way a person drives it, as a process, so what
//! is checked here is the actual contract -- stdout, stderr, exit code.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const WORDCOUNT_IFACE: &str = "microbe-fixture:wordcount/counter";
const WORDCOUNT_ENTRY: &str = "microbe-fixture:wordcount/counter#count";

struct Output {
    stdout: String,
    stderr: String,
    code: i32,
}

fn microbe(args: &[&str], stdin: Option<&str>) -> Output {
    microbe_with_env(args, stdin, &[])
}

/// The same, with variables set on the command's OWN environment -- which is what `--pass-env`
/// reads from, and is therefore the only way to drive it the way a person does.
fn microbe_with_env(args: &[&str], stdin: Option<&str>, envs: &[(&str, &str)]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_microbe"))
        .args(args)
        .envs(envs.iter().copied())
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawning microbe");
    if let Some(text) = stdin {
        child.stdin.take().expect("piped stdin").write_all(text.as_bytes()).expect("writing stdin");
    }
    let out = child.wait_with_output().expect("waiting for microbe");
    Output {
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        code: out.status.code().expect("microbe was killed by a signal"),
    }
}

fn path(name: &str) -> String {
    let p: &Path = &microbe_fixtures::fixture(name);
    p.to_string_lossy().into_owned()
}

#[test]
fn inspect_reports_an_image_with_no_authority_to_grant() {
    let out = microbe(&["inspect", &path("wordcount")], None);
    assert_eq!(out.code, 0, "{}", out.stderr);
    // `imports`, not `asks for`: the binary's list is what it could reach, and `asks for` is
    // reserved for a manifest's declaration, which a fixture does not carry.
    assert!(out.stdout.contains("imports   nothing"), "{}", out.stdout);
    assert!(out.stdout.contains("count: func(text: string)"), "{}", out.stdout);
    assert!(out.stdout.contains("sha256:"), "{}", out.stdout);
}

#[test]
fn inspect_lists_the_maximum_authority_of_a_program() {
    let out = microbe(&["inspect", &path("hello")], None);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("runs      wasi:cli/run"), "{}", out.stdout);
    assert!(out.stdout.contains("wasi:cli/stdout@0.2.6"), "{}", out.stdout);
    // The export sits at a different version than the imports, which is exactly why every
    // lookup has to tolerate the suffix.
    assert!(out.stdout.contains("wasi:cli/run@0.2.0"), "{}", out.stdout);
}

#[test]
fn call_takes_wave_arguments_and_prints_a_wave_result() {
    let out = microbe(&["call", &path("wordcount"), WORDCOUNT_ENTRY, "\"one two three\""], None);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "ok({words: 3, chars: 13, lines: 1})\n");
}

/// `--stats` on a pure computation reports what it cost. That path once dropped the count and
/// printed "unmetered" -- on the calls where the number is deterministic and most worth having.
#[test]
fn call_stats_report_the_instructions_a_pure_computation_used() {
    let args = ["call", &path("wordcount"), WORDCOUNT_ENTRY, "\"one two three\"", "--stats"];
    let first = microbe(&args, None);
    assert_eq!(first.code, 0, "{}", first.stderr);
    assert!(!first.stderr.contains("unmetered"), "{}", first.stderr);
    let count = |s: &str| s.split(" instructions").next().map(|p| p.replace("microbe: ", ""));
    let used = count(&first.stderr).expect("an instruction count");
    assert!(used.parse::<u64>().is_ok_and(|n| n > 0), "not a count: {}", first.stderr);
    // Deterministic, which is what makes it a cost measure rather than a diagnostic.
    assert_eq!(count(&microbe(&args, None).stderr), Some(used));
}

#[test]
fn call_takes_json_arguments_and_prints_a_json_result() {
    let out = microbe(
        &[
            "call",
            &path("wordcount"),
            WORDCOUNT_ENTRY,
            "--json",
            r#"{"text": "one two"}"#,
            "--format",
            "json",
        ],
        None,
    );
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "{\"ok\":{\"chars\":7,\"lines\":1,\"words\":2}}\n");
}

#[test]
fn call_brokers_an_image_that_imports_and_grants_it_nothing_by_default() {
    // `call` used to refuse this outright, which left a typed microbe written in ordinary Rust
    // reachable by no command at all: `run` wants an entry point it knows, and every std guest
    // imports `wasi:cli` whether or not it asks. It is now run with its authority brokered.
    //
    // The default is `pure`, not `run`'s `tool`: `call` has always meant a function with no
    // authority, and sharing the grant flags with `run` must not quietly hand it the streams.
    let out = microbe(&["call", "--trace-caps", &path("greet"), "main", "\"x\""], None);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stderr.contains("deny  stdio"), "granted by default: {}", out.stderr);

    // And the guarantee that still holds: an image importing nothing runs as a computation,
    // where the absence of authority is a fact about the binary rather than a grant.
    let pure = microbe(
        &["call", &path("wordcount"), "microbe-fixture:wordcount/counter#count", "\"a b\""],
        None,
    );
    assert_eq!(pure.code, 0, "{}", pure.stderr);
}

#[test]
fn run_behaves_like_a_program_in_a_pipeline() {
    let out = microbe(&["run", &path("hello"), "--", "one", "two"], Some("world"));
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "hello: world");
    assert_eq!(out.stderr.trim(), "args: one,two");
}

#[test]
fn run_with_nothing_granted_reaches_nothing_and_says_so() {
    let out = microbe(
        &["run", "--profile", "pure", "--trace-caps", &path("hello"), "--", "one"],
        Some("world"),
    );
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.is_empty(), "stdout leaked: {}", out.stdout);
    // The trace names what an operator grants by, and what granting it would gate.
    assert!(out.stderr.contains("deny  stdio"), "{}", out.stderr);
    // The real import ids, which is what a capability gates: there is no `wasi:cli/stdio`
    // interface, and a trace naming one would send a reader looking for something that does
    // not exist.
    assert!(out.stderr.contains("wasi:cli/stdout"), "{}", out.stderr);
    assert!(out.stderr.contains("deny  args"), "{}", out.stderr);
    // The exception, and the only one: `args` and `env` share `wasi:cli/environment`, so the id
    // alone cannot say which half this is about.
    assert!(out.stderr.contains("wasi:cli/environment#args"), "{}", out.stderr);
}

#[test]
fn run_grants_one_environment_variable_by_name() {
    let out = microbe(&["run", "--env", "GRANTED=yes", "--trace-caps", &path("hello")], None);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stderr.contains("allow env GRANTED"), "{}", out.stderr);
    assert!(out.stderr.contains("wasi:cli/environment#env"), "{}", out.stderr);
}

/// `--pass-env` grants one variable by name and takes its value from the invoking environment, so
/// a person can forward a variable without retyping its value -- and without forwarding anything
/// else. The guest prints what it can see, which is what proves the value arrived.
#[test]
fn run_passes_one_named_variable_through_from_the_invoking_environment() {
    let out = microbe_with_env(
        &["run", "--pass-env", "FORWARDED", "--capture", &path("env")],
        None,
        &[("FORWARDED", "from-the-shell"), ("NOT_FORWARDED", "stays-here")],
    );
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "FORWARDED=from-the-shell\ntotal: 1\n");
}

/// Naming a variable that is not set is a mistake worth reporting rather than silently granting
/// nothing: the person asked for something the shell cannot supply.
#[test]
fn pass_env_for_a_variable_that_is_not_set_fails_before_the_guest_runs() {
    let out = microbe_with_env(
        &["run", "--pass-env", "DEFINITELY_NOT_SET_HERE", "--capture", &path("env")],
        None,
        &[],
    );
    assert_eq!(out.code, 64, "{}", out.stderr);
    assert!(out.stderr.contains("DEFINITELY_NOT_SET_HERE"), "{}", out.stderr);
    assert!(out.stdout.is_empty(), "the guest ran anyway: {}", out.stdout);
}

#[test]
fn run_reports_each_way_it_stopped_a_guest_with_its_own_exit_code() {
    let timeout = microbe(&["run", "--wall", "200ms", &path("spin")], None);
    assert_eq!(timeout.code, 71);
    assert!(timeout.stderr.contains("wall-clock budget"), "{}", timeout.stderr);

    let fuel = microbe(&["run", "--wall", "30s", "--fuel", "5000000", &path("spin")], None);
    assert_eq!(fuel.code, 72);
    assert!(fuel.stderr.contains("instruction budget"), "{}", fuel.stderr);

    let memory = microbe(&["run", "--memory", "32MiB", "--capture", &path("hog")], None);
    assert_eq!(memory.code, 73);
    assert!(memory.stderr.contains("asked for more than 32.0 MiB"), "{}", memory.stderr);
}

/// A person hands a microbe one directory and it does its job in it -- and the directory next to
/// it, which exists, does not exist for the microbe.
#[test]
fn run_grants_one_directory_and_nothing_beside_it() {
    let root = tempfile::TempDir::new().expect("temp dir");
    let work = root.path().join("work");
    let other = root.path().join("other");
    std::fs::create_dir(&work).unwrap();
    std::fs::create_dir(&other).unwrap();
    std::fs::write(work.join("in.txt"), "granted").unwrap();
    std::fs::write(other.join("secret.txt"), "not granted").unwrap();

    let spec = format!("{}:/work:ro", work.display());
    let got = microbe(
        &["run", "--dir", &spec, "--capture", &path("dir"), "--", "read", "/work/in.txt"],
        None,
    );
    assert_eq!(got.code, 0, "{}", got.stderr);
    assert_eq!(got.stdout, "ok: granted\n");

    let refused = microbe(
        &["run", "--dir", &spec, "--capture", &path("dir"), "--", "read", "/other/secret.txt"],
        None,
    );
    assert_eq!(refused.code, 0, "{}", refused.stderr);
    assert!(refused.stdout.starts_with("denied:"), "{}", refused.stdout);
}

/// Read-only is the default, so a grant that writes has to say so.
#[test]
fn a_directory_is_read_only_unless_the_grant_says_otherwise() {
    let root = tempfile::TempDir::new().expect("temp dir");
    let work = root.path().join("work");
    std::fs::create_dir(&work).unwrap();

    let bare = format!("{}:/work", work.display());
    let out = microbe(
        &["run", "--dir", &bare, "--capture", &path("dir"), "--", "write", "/work/x", "hi"],
        None,
    );
    assert!(out.stdout.starts_with("denied:"), "{}", out.stdout);
    assert!(!work.join("x").exists(), "the write landed anyway");

    let rw = format!("{}:/work:rw", work.display());
    let out = microbe(
        &["run", "--dir", &rw, "--capture", &path("dir"), "--", "write", "/work/x", "hi"],
        None,
    );
    assert_eq!(out.stdout, "ok: written\n", "{}", out.stderr);
    assert_eq!(std::fs::read_to_string(work.join("x")).unwrap(), "hi");
}

/// A directory that is not there is a mistake worth reporting before anything runs, like
/// `--pass-env` for a variable the shell does not have.
#[test]
fn a_dir_grant_naming_no_directory_fails_before_the_guest_runs() {
    let out = microbe(
        &["run", "--dir", "/definitely/not/a/directory:/work", "--capture", &path("dir")],
        None,
    );
    assert_eq!(out.code, 64, "{}", out.stderr);
    assert!(out.stderr.contains("not a directory"), "{}", out.stderr);
    assert!(out.stdout.is_empty(), "the guest ran anyway: {}", out.stdout);
}

/// **The whole loop a person runs: write a microbe, build it, run it.**
///
/// Built into a temporary copy of the example, so the test never writes into the tree and two
/// runs cannot race over the same output.
#[test]
fn an_example_builds_into_an_image_and_runs() {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/redact");
    let tmp = tempfile::TempDir::new().expect("temp dir");
    let src = tmp.path().join("redact");
    copy_dir(&example, &src);
    relocate(&src);

    let built = microbe(&["build", &src.to_string_lossy()], None);
    assert_eq!(built.code, 0, "{}{}", built.stdout, built.stderr);
    let image = src.join("redact.wasm");
    assert!(image.is_file(), "no image: {}", built.stdout);
    let image = image.to_string_lossy().into_owned();

    // `inspect` reads the declaration out of the image, so an operator sees what it asks for
    // before running it.
    let seen = microbe(&["inspect", &image], None);
    assert_eq!(seen.code, 0, "{}", seen.stderr);
    assert!(seen.stdout.contains("microbe   redact 0.1.0"), "{}", seen.stdout);
    // Required is marked, because it is the operator's decision that it changes: this one cannot
    // be run with either capability withheld, and `inspect` is where they find that out.
    assert!(
        seen.stdout.contains("asks for  args (required), env, random, stdio (required)"),
        "{}",
        seen.stdout
    );
    assert!(seen.stdout.contains("$MASK -- default \"[REDACTED]\""), "{}", seen.stdout);

    // And it runs as a Unix tool: input on stdin, patterns as arguments, the declared default
    // supplied for the name the launch did not give.
    let out = microbe(
        &["run", "--capture", &image, "--", "ghp_[a-z0-9]+", "AKIA[0-9A-Z]+"],
        Some("token ghp_abc123 key AKIAEXAMPLE ok"),
    );
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "token [REDACTED] key [REDACTED] ok");
}

/// No pattern is a usage error, not a pass-through: a redactor that silently stops redacting is
/// worse than one that stops.
#[test]
fn the_example_with_no_pattern_fails_instead_of_passing_the_input_through() {
    let image = built_example();
    let out = microbe(&["run", "--capture", &image.1], Some("token ghp_abc123"));
    assert_eq!(out.code, 1, "{}{}", out.stdout, out.stderr);
    assert!(out.stderr.contains("usage: redact PATTERN..."), "{}", out.stderr);
    assert!(!out.stdout.contains("ghp_abc123"), "the input went through: {}", out.stdout);
}

/// A name the manifest never declared is an error, not a silent grant -- otherwise the operator
/// is the declarer and the manifest stops meaning anything.
#[test]
fn a_variable_the_manifest_does_not_declare_is_refused() {
    let image = built_example();
    let out = microbe(
        &["run", "--env", "MASK=#", "--env", "SNEAKY=1", "--capture", &image.1, "--", "a"],
        Some("x"),
    );
    assert_eq!(out.code, 64, "{}{}", out.stdout, out.stderr);
    assert!(out.stderr.contains("SNEAKY is not declared"), "{}", out.stderr);
    assert!(out.stdout.is_empty(), "the guest ran anyway: {}", out.stdout);
}

/// A required name with no value refuses the launch, so a tool never starts half configured.
/// The example's one variable has a default, so this builds it with `MASK` required instead.
#[test]
fn a_required_variable_with_no_value_refuses_the_launch() {
    let image = built_example_with(|toml| {
        toml.replace(r#"MASK = { default = "[REDACTED]" }"#, "MASK = { required = true }")
    });
    let out = microbe(&["run", "--capture", &image.1, "--", "a"], Some("x"));
    assert_eq!(out.code, 64, "{}{}", out.stdout, out.stderr);
    assert!(out.stderr.contains("MASK is required"), "{}", out.stderr);
}

/// Build the example into a temporary directory and hand back its image path, keeping the
/// directory alive for as long as the caller holds the pair.
fn built_example() -> (tempfile::TempDir, String) {
    build_example(None)
}

/// The same, with its `microbe.toml` edited first -- for a rule the example's own manifest does
/// not exercise. The edit must change something, so a manifest that drifted from what the test
/// expects fails here rather than letting the test pass for the wrong reason.
fn built_example_with(edit: impl Fn(String) -> String) -> (tempfile::TempDir, String) {
    build_example(Some(&edit))
}

fn build_example(edit: Option<&dyn Fn(String) -> String>) -> (tempfile::TempDir, String) {
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/redact");
    let tmp = tempfile::TempDir::new().expect("temp dir");
    let src = tmp.path().join("redact");
    copy_dir(&example, &src);
    relocate(&src);
    if let Some(edit) = edit {
        let manifest = src.join("microbe.toml");
        let text = std::fs::read_to_string(&manifest).expect("the copy's manifest");
        let edited = edit(text.clone());
        assert_ne!(edited, text, "the edit changed nothing: the example's manifest drifted");
        std::fs::write(&manifest, &edited).expect("rewriting the copy's manifest");
    }
    let built = microbe(&["build", &src.to_string_lossy()], None);
    assert_eq!(built.code, 0, "{}{}", built.stdout, built.stderr);
    let image = src.join("redact.wasm").to_string_lossy().into_owned();
    (tmp, image)
}

/// Point the copy's SDK dependency back at this tree.
///
/// The example depends on `microbe` by relative path, which is right for a reader who has
/// the repository and wrong for a copy somewhere else -- so the one thing that does not relocate
/// is rewritten to an absolute path. Everything the test is actually about is unaffected.
fn relocate(src: &Path) {
    let sdk = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".")
        .canonicalize()
        .expect("this crate, which is the SDK");
    let manifest = src.join("Cargo.toml");
    let text = std::fs::read_to_string(&manifest).expect("the copy's manifest");
    let text = text.replace("path = \"../../crates/microbe\"", &format!("path = {sdk:?}"));
    std::fs::write(&manifest, text).expect("rewriting the copy's manifest");
}

/// Copy a source tree, skipping anything cargo produced: a `target` directory carries absolute
/// paths from where it was built and would make the copy build the original's artefacts.
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("creating the copy");
    for entry in std::fs::read_dir(from).expect("reading the example") {
        let entry = entry.expect("an entry");
        let name = entry.file_name();
        if name == "target" || name.to_string_lossy().ends_with(".wasm") {
            continue;
        }
        let dest = to.join(&name);
        if entry.file_type().expect("a file type").is_dir() {
            copy_dir(&entry.path(), &dest);
        } else {
            std::fs::copy(entry.path(), &dest).expect("copying a file");
        }
    }
}

/// **A run writes down what it was**, which is what an audit of it reads.
#[test]
fn a_record_says_what_a_run_was_given() {
    let tmp = tempfile::TempDir::new().expect("temp dir");
    let out = tmp.path().join("run.json");

    let run = microbe(
        &[
            "run",
            "--clock-at",
            "1709251200",
            "--seed",
            "42",
            "--record",
            &out.to_string_lossy(),
            "--capture",
            &path("ambient"),
        ],
        None,
    );
    assert_eq!(run.code, 0, "{}", run.stderr);

    let rec: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).expect("the record is JSON");

    // Keyed by capability, the same as `grant.held`, so one capability reads the same in both
    // halves of the document.
    assert_eq!(rec["substitutes"]["wall-clock"]["at"], 1_709_251_200u64, "{rec:#}");
    assert_eq!(rec["substitutes"]["random"]["seed"], 42, "{rec:#}");
    // The digest identifies the image; a name would not, which is why one is required and the
    // other is a label.
    assert!(rec["image"]["digest"].as_str().unwrap().starts_with("sha256:"), "{rec:#}");

    // And the guest really saw the instant the record claims.
    assert!(run.stdout.contains("wall: 1709251200"), "{}", run.stdout);
}

/// **The record states the grant and draws no conclusion from it.**
///
/// It used to carry a `reproducible` flag computed from exactly this. That read as a claim the
/// host cannot make: a run granted no clock can still read a directory whose files change or an
/// input the record does not hold, so derived-from-the-grant was being presented as
/// checkable-against-the-world. What a reader gets instead is the grant, which is a fact.
#[test]
fn a_granted_clock_is_recorded_as_a_grant_and_not_as_a_verdict() {
    let tmp = tempfile::TempDir::new().expect("temp dir");
    let out = tmp.path().join("run.json");

    let run = microbe(
        &[
            "run",
            "--grant",
            "wall-clock",
            "--record",
            &out.to_string_lossy(),
            "--capture",
            &path("ambient"),
        ],
        None,
    );
    assert_eq!(run.code, 0, "{}", run.stderr);

    let rec: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    // Held, under its own name. A capability narrowing along nothing records an empty object,
    // which is how "held, unrestricted" is told from "not held" at all.
    assert_eq!(rec["grant"]["held"]["wall-clock"], serde_json::json!({}), "{rec:#}");
    // And what stood in for what was withheld, which is configuration rather than a claim: the
    // host really did seed that generator with zero.
    assert_eq!(rec["substitutes"]["random"]["seed"], 0, "{rec:#}");
    assert!(rec["substitutes"]["wall-clock"].is_null(), "granted, so nothing stood in");
}

/// Asking what a withheld capability answers with, while granting it, is one question with two
/// answers. Refused rather than quietly preferring one.
#[test]
fn a_substitute_for_a_granted_capability_is_refused() {
    let out = microbe(
        &[
            "run",
            "--grant",
            "wall-clock",
            "--clock-at",
            "1709251200",
            "--capture",
            &path("ambient"),
        ],
        None,
    );
    assert_eq!(out.code, 64, "{}{}", out.stdout, out.stderr);
    assert!(out.stderr.contains("--clock-at"), "{}", out.stderr);
    assert!(out.stdout.is_empty(), "the guest ran anyway: {}", out.stdout);
}

/// **Every flag naming a capability adds to one grant**, so `--grant files=` beside a `--file`
/// is checked rather than replaced. Granted one after the other, the later flag won, and a grant
/// for a file nobody offered was silently dropped instead of refused -- the typo the refusal is
/// for. The run must not start, and the offered file must still be named as what it offers.
#[test]
fn a_file_grant_beside_a_file_flag_is_checked_not_replaced() {
    let tmp = tempfile::TempDir::new().expect("temp dir");
    let offered = tmp.path().join("app.toml");
    let stray = tmp.path().join("secret.key");
    std::fs::write(&offered, "key = value\n").expect("writing the file");
    std::fs::write(&stray, "secret\n").expect("writing the file");
    let (offered, stray) = (offered.to_string_lossy(), stray.to_string_lossy());

    let grant = format!("files={stray}");
    let args = ["run", "--file", &offered, "--grant", &grant, "--capture", &path("dir")];
    let run = microbe(&[&args[..], &["--", "list", "/"]].concat(), None);
    assert_eq!(run.code, 64, "{}{}", run.stdout, run.stderr);
    assert!(run.stdout.is_empty(), "the guest ran anyway: {}", run.stdout);
    let refusal = format!("{stray} is granted on files but this launch does not offer it");
    assert!(run.stderr.contains(&refusal), "{}", run.stderr);
    assert!(run.stderr.contains(&format!("it offers {offered}")), "{}", run.stderr);
}

/// **A record names the file the run was given**, by host path and by where the guest found it.
///
/// Both halves, because either alone is useless to a reader: the host path says which file, and
/// the guest path says what the run called it. The bytes are not copied in -- a record travels,
/// and a file a run was given is not always one to put in it.
#[test]
fn a_record_names_the_file_the_run_was_given() {
    let tmp = tempfile::TempDir::new().expect("temp dir");
    let rec = tmp.path().join("run.json");
    let file = tmp.path().join("app.toml");
    std::fs::write(&file, "key = value\n").expect("writing the file");

    let run = microbe(
        &[
            "run",
            "--file",
            &file.to_string_lossy(),
            "--record",
            &rec.to_string_lossy(),
            "--capture",
            &path("dir"),
            "--",
            "read",
            "/app.toml",
        ],
        None,
    );
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert!(run.stdout.contains("key = value"), "{}", run.stdout);

    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&rec).unwrap()).unwrap();
    assert_eq!(doc["inputs"]["files"][0]["host"], file.to_string_lossy().as_ref(), "{doc:#}");
    assert_eq!(doc["inputs"]["files"][0]["guest"], "/app.toml", "{doc:#}");
    // `inputs` is keyed by capability, so this is `files` the capability and not a field named
    // after it -- the same key the grant uses two lines down.
    // The grant names it too, and the two are different facts: one says it was offered, the
    // other that it was wired.
    assert_eq!(
        doc["grant"]["held"]["files"]["paths"]["names"][0],
        file.to_string_lossy().as_ref(),
        "{doc:#}"
    );
}

/// **A microbe can ask what it holds, and do something different because it asked.**
#[test]
fn a_microbe_asks_what_it_holds_and_degrades_on_purpose() {
    let without = microbe(&["run", "--capture", &path("asks")], None);
    assert_eq!(without.code, 0, "{}", without.stderr);
    assert!(without.stdout.contains("granted: args,stdio"), "{}", without.stdout);
    assert!(without.stdout.contains("at: unknown"), "{}", without.stdout);

    let with = microbe(&["run", "--grant", "wall-clock", "--capture", &path("asks")], None);
    assert_eq!(with.code, 0, "{}", with.stderr);
    assert!(with.stdout.contains("granted: args,stdio,wall-clock"), "{}", with.stdout);
    assert!(!with.stdout.contains("at: unknown"), "{}", with.stdout);
}

/// Asking is not a capability, so it answers under a policy granting nothing -- and nothing in
/// the audit mentions it, there being no check to make.
#[test]
fn asking_needs_no_grant_and_is_never_audited() {
    let out =
        microbe(&["run", "--profile", "pure", "--trace-caps", "--capture", &path("asks")], None);
    assert_eq!(out.code, 0, "{}", out.stderr);
    // Nothing was granted, so nothing reached stdout -- but the run completed, which it could not
    // have if the import had gone unanswered.
    assert!(out.stdout.is_empty(), "stdout leaked: {}", out.stdout);
    assert!(!out.stderr.contains("introspect"), "{}", out.stderr);
}

/// **The walkthrough is the product's front door, so it is checked like one.**
///
/// `docs/cli.md` drifted once already: the labels were renamed and the document went on showing
/// `flavors`, `imports` and `exports` long after the command stopped printing them. Nothing caught
/// it because nothing read the document. This asserts that every label the walkthrough shows is a
/// label the command actually emits -- which is the drift that happened, caught at its own level
/// rather than by diffing whole transcripts, where a digest or a timing would make it noise.
#[test]
fn the_walkthrough_shows_labels_the_command_actually_prints() {
    let doc =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/cli.md"))
            .expect("reading docs/cli.md");

    let inspect = microbe(&["inspect", &path("hello")], None);
    assert_eq!(inspect.code, 0, "{}", inspect.stderr);

    // The labels `inspect` writes at the start of a line, as the document would show them.
    let labels: Vec<&str> = inspect
        .stdout
        .lines()
        .filter(|l| !l.starts_with(' '))
        .filter_map(|l| l.split_whitespace().next())
        .collect();
    assert!(!labels.is_empty(), "inspect printed no labels at all: {}", inspect.stdout);

    // Every label the command emits is one the walkthrough shows, so a renamed label is caught
    // where it was renamed rather than years later by a confused reader.
    for label in &labels {
        assert!(
            doc.contains(&format!("\n{label}")),
            "`inspect` prints {label:?} and docs/cli.md never shows it"
        );
    }

    // And the names it stopped printing are gone from the document. These are the ones it really
    // did stop printing; the drift that prompted this test was exactly their survival.
    for retired in ["flavors", "exports"] {
        assert!(
            !doc.contains(&format!("\n{retired}")),
            "docs/cli.md still shows the retired label {retired:?}; `inspect` now prints {labels:?}"
        );
    }
}

#[test]
fn a_missing_function_fails_before_anything_runs() {
    let out = microbe(&["call", &path("wordcount"), &format!("{WORDCOUNT_IFACE}#nope")], None);
    assert_eq!(out.code, 64);
    assert!(out.stderr.contains("exports no function \"nope\""), "{}", out.stderr);
}

#[test]
fn an_interface_named_without_its_package_does_not_resolve() {
    // Matching tolerates a missing `@version` and nothing else, so a bare interface name is a
    // different name. Worth pinning: it is the kind of thing a reader assumes works.
    let out = microbe(&["call", &path("wordcount"), "counter#count", "\"x\""], None);
    assert_eq!(out.code, 64);
    assert!(out.stderr.contains("exports no interface \"counter\""), "{}", out.stderr);
}

#[test]
fn a_filter_runs_from_the_command_line_like_any_other_tool() {
    // Rung 2 through the front door: the operator types the same command as for a program and
    // the shape of the image decides how it is driven. Nothing about the invocation says which.
    let out = microbe(&["run", &path("filter")], Some("shout this"));
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert_eq!(out.stdout, "SHOUT THIS");
    assert!(out.stderr.contains("shouted 10 bytes"), "{}", out.stderr);
}

#[test]
fn inspect_says_which_function_run_would_drive_and_how() {
    // Not "what kind of image is this" -- there are no kinds. Which function resolution lands
    // on, and what its own signature says to do with it.
    let filter = microbe(&["inspect", &path("filter")], None);
    assert_eq!(filter.code, 0, "{}", filter.stderr);
    assert!(filter.stdout.contains("runs      microbe:abi/tool"), "{}", filter.stdout);
    assert!(filter.stdout.contains("three ends"), "{}", filter.stdout);

    // The control: a different signature must be described differently.
    let program = microbe(&["inspect", &path("hello")], None);
    assert_eq!(program.code, 0, "{}", program.stderr);
    assert!(program.stdout.contains("runs      wasi:cli/run"), "{}", program.stdout);
    assert!(program.stdout.contains("its own reading and writing"), "{}", program.stdout);
}

/// **A record says which function was driven**, not just which image.
///
/// An image may export several, and resolution picks a default. A record naming only the image
/// would describe a different run from the one that happened the moment the default moved or
/// the image gained an export.
#[test]
fn a_run_records_the_function_it_drove() {
    let dir = tempfile::tempdir().unwrap();
    let record = dir.path().join("run.json");
    let record = record.to_string_lossy().into_owned();

    let run = microbe(&["run", "--record", &record, &path("filter")], Some("quiet"));
    assert_eq!(run.code, 0, "{}", run.stderr);
    let text = std::fs::read_to_string(&record).unwrap();
    assert!(text.contains("\"entry\": \"microbe:abi/tool@0.1.0#run\""), "{text}");

    // The control, without which the line above proves nothing: a different image with a
    // different shape must be recorded differently rather than taking a default spelling.
    let other = dir.path().join("other.json");
    let other = other.to_string_lossy().into_owned();
    let run = microbe(&["run", "--record", &other, &path("hello")], Some("quiet"));
    assert_eq!(run.code, 0, "{}", run.stderr);
    let text = std::fs::read_to_string(&other).unwrap();
    assert!(text.contains("\"entry\": \"wasi:cli/run"), "{text}");
}

#[test]
fn an_image_that_names_no_default_says_so_rather_than_guessing() {
    // `derived` exports two functions, calls neither `main` and carries no manifest entry.
    // Picking the first would run the wrong one silently, so the refusal says how to choose
    // and lists what there is to choose from.
    let out = microbe(&["run", &path("derived")], None);
    assert_ne!(out.code, 0);
    assert!(out.stderr.contains("--entry"), "{}", out.stderr);
    assert!(out.stderr.contains("func("), "it lists the signatures: {}", out.stderr);
}

#[test]
fn a_pure_function_is_runnable_as_a_command_without_being_written_as_one() {
    // `wordcount` imports nothing and was written as a typed function only -- no `wasi:cli/run`,
    // no filter, no adapter. Its signature is `string -> result<_, _>`, so the host can present
    // it on a pipe, and its declared failure becomes a status.
    let ok = microbe(&["run", &path("wordcount")], Some("a b c"));
    assert_eq!(ok.code, 0, "{}", ok.stderr);
    assert!(ok.stdout.contains("words: 3"), "{}", ok.stdout);

    // The error arm: an `err` goes to stderr and makes the run fail, rather than being printed
    // as though it were the answer.
    let bad = microbe(&["run", &path("wordcount")], Some(""));
    assert_eq!(bad.code, 1, "{}", bad.stderr);
    assert_eq!(bad.stdout, "", "a failure must not reach stdout");
    assert!(bad.stderr.contains("empty-input"), "{}", bad.stderr);
}

/// One function, reached two ways from the command line, with the environment in both.
///
/// This replaces a test that drove one image through three hand-written faces. The `greet`
/// fixture now exports exactly one function and no adapter: `run` presents it as a command
/// because its signature says `string -> string`, and `call` reaches the same function by name
/// with a real argument. Neither is a different kind of microbe.
#[test]
fn one_function_is_reached_both_ways_from_the_command_line() {
    let projected = microbe(&["run", "--env", "GREETING=hi", &path("greet")], Some("world\n"));
    assert_eq!(projected.code, 0, "{}", projected.stderr);
    assert_eq!(projected.stdout, "hi, world!");

    let named =
        microbe(&["call", "--env", "GREETING=hi", &path("greet"), "main", "\"world\""], None);
    assert_eq!(named.code, 0, "{}", named.stderr);
    assert_eq!(named.stdout.trim(), "\"hi, world!\"");
}

/// The grant reaches both routes the same way.
#[test]
fn a_withheld_variable_is_withheld_whichever_route_is_taken() {
    // No `--env`, so GREETING is never granted and the guest falls back to its own default.
    // Both routes still run: the capability is withheld, not the interface.
    let projected = microbe(&["run", &path("greet")], Some("world\n"));
    assert_eq!(projected.code, 0, "{}", projected.stderr);
    assert_eq!(projected.stdout, "hello, world!");

    let named = microbe(&["call", &path("greet"), "main", "\"world\""], None);
    assert_eq!(named.code, 0, "{}", named.stderr);
    assert_eq!(named.stdout.trim(), "\"hello, world!\"");
}

/// `--entry` names a function the image really exports, or it is refused.
#[test]
fn asking_for_an_entry_an_image_does_not_have_is_refused() {
    let out = microbe(&["run", "--entry", "microbe:abi/tool#run", &path("hello")], None);
    assert_ne!(out.code, 0);
    assert!(out.stderr.contains("does not export"), "{}", out.stderr);
    // And it says what there is instead, so the next command is obvious.
    assert!(out.stderr.contains("wasi:cli/run"), "{}", out.stderr);
}

/// `--entry` reaches a function resolution would not have picked.
#[test]
fn an_entry_can_be_named_past_the_default() {
    // `wordcount` exports several and defaults to none, so naming one is the only way in.
    let out = microbe(
        &["call", &path("wordcount"), "microbe-fixture:wordcount/counter#count", "\"a b\""],
        None,
    );
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("words: 2"), "{}", out.stdout);
}

/// `microbe capabilities` is the registry listing itself, so it cannot drift from what the
/// host brokers. The control is a capability that takes an argument, which must show it.
#[test]
fn the_capability_list_comes_from_the_registry() {
    let out = microbe(&["capabilities"], None);
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stdout.contains("--grant stdio"), "{}", out.stdout);
    assert!(out.stdout.contains("--grant env=NAME"), "{}", out.stdout);
    assert!(out.stdout.contains("wasi:cli/environment#env"), "{}", out.stdout);
}

/// The generic grant flag reaches a capability that narrows, not just the bare ones.
#[test]
fn the_grant_flag_takes_an_argument_when_the_capability_does() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("note.txt"), "seen").unwrap();
    let spec = format!("fs={}:/work:ro", dir.path().display());
    let out = microbe(
        &[
            "run",
            "--grant",
            &spec,
            "--dir",
            &format!("{}:/work:ro", dir.path().display()),
            "--trace-caps",
            &path("dir"),
            "--",
            "/work",
        ],
        None,
    );
    assert_eq!(out.code, 0, "{}", out.stderr);
    assert!(out.stderr.contains("allow fs"), "{}", out.stderr);

    // The control: a capability name the host does not broker is refused, and says what it has.
    let bad = microbe(&["run", "--grant", "telepathy", &path("hello")], None);
    assert_ne!(bad.code, 0);
    assert!(bad.stderr.contains("no such capability"), "{}", bad.stderr);
}

/// **A capability the image says it cannot run without refuses the launch when it is withheld.**
///
/// `redact` marks `stdio` required, because a filter with no input has nothing to filter. The
/// operator finds out before anything starts rather than from an empty result.
#[test]
fn withholding_a_required_capability_is_refused_and_names_it() {
    let image = built_example();
    // `args` granted, so `stdio` is the one required capability withheld.
    let out =
        microbe(&["run", "--profile", "pure", "--grant", "args", &image.1, "--", "a"], Some("x"));
    assert_ne!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert!(out.stderr.contains("stdio is required by this image"), "{}", out.stderr);
    assert!(out.stderr.contains("does not grant it"), "{}", out.stderr);
}

/// And the other direction: **granting what the image never asks for is refused**, not wired up
/// to code that cannot reach it.
#[test]
fn granting_what_the_image_never_asks_for_is_refused_and_names_it() {
    let image = built_example();
    let out = microbe(&["run", "--grant", "wall-clock", &image.1, "--", "a"], Some("x"));
    assert_ne!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert!(out.stderr.contains("wall-clock is granted"), "{}", out.stderr);
    assert!(out.stderr.contains("never asks for it"), "{}", out.stderr);
}

/// **A profile is narrowed by the manifest, and an explicit grant is not.** The default profile
/// hands a tool `args`; built here with a manifest that never asks for it, the plain run would be
/// refused for holding one without the narrowing. This is the case that says the two are
/// different: the same capability is fine as sugar and refused as an instruction.
#[test]
fn the_profile_is_bounded_by_the_manifest_but_an_explicit_grant_is_not() {
    let image = built_example_with(|toml| toml.replace("args   = { required = true }\n", ""));

    // Sugar: `tool` would grant `args`, the manifest does not ask for it, so it is trimmed and
    // the run is admitted. The guest then sees no arguments and says so itself -- its usage
    // error, exit 1, which is the proof it ran rather than being refused at admission (64).
    let sugar = microbe(&["run", "--capture", &image.1, "--", "ghp_[a-z0-9]+"], Some("x"));
    assert_eq!(sugar.code, 1, "{}{}", sugar.stdout, sugar.stderr);
    assert!(sugar.stderr.contains("usage: redact PATTERN..."), "{}", sugar.stderr);

    // Instruction: the same capability, asked for by name, is refused.
    let asked = microbe(&["run", "--grant", "args", &image.1, "--", "ghp_[a-z0-9]+"], Some("x"));
    assert_eq!(asked.code, 64, "{}{}", asked.stdout, asked.stderr);
    assert!(asked.stderr.contains("args is granted"), "{}", asked.stderr);
}

/// **`--spore` offers and `--grant spawn` allows**, and the command has to wire both.
///
/// Driven through the command rather than only the library because that is a different path to
/// a run -- `microbe run` reaches the guest by projection -- and a capability that works one way
/// in and not the other is the command and the library disagreeing about what a grant means.
/// Which is exactly what happened: the offer reached only one of the three paths, and nothing
/// but a case here would have noticed.
#[test]
fn run_offers_a_spore_and_grants_the_spawning_of_it() {
    let out = microbe(
        &[
            "run",
            "--grant",
            "spawn",
            "--spore",
            &format!("hello={}", path("hello")),
            "--capture",
            &path("nursery"),
            "--",
            "1",
            "hello",
            "stdio",
        ],
        None,
    );
    assert_eq!(out.code, 0, "{}{}", out.stdout, out.stderr);
    assert!(out.stdout.contains("child 1(0) said: hello:"), "{}", out.stdout);
}

/// And offering is not granting: the same launch without `--grant spawn` cannot delegate at all.
#[test]
fn an_offered_spore_is_not_reachable_without_the_capability() {
    let out = microbe(
        &[
            "run",
            "--spore",
            &format!("hello={}", path("hello")),
            "--capture",
            &path("nursery"),
            "--",
            "1",
            "hello",
            "stdio",
        ],
        None,
    );
    assert!(out.stdout.contains("open 1 denied: spawn"), "{}{}", out.stdout, out.stderr);
}

/// **A record says which spores the run was offered**, by the name the guest named them with.
///
/// A launch input like a file: it says what existed to be spawned, where the grant says whether
/// the run could spawn at all. A record missing it would describe a microbe that delegates as
/// one that had nothing to delegate to.
#[test]
fn a_run_that_spawned_records_its_spores() {
    let tmp = tempfile::TempDir::new().expect("temp dir");
    let rec = tmp.path().join("run.json");

    let run = microbe(
        &[
            "run",
            "--grant",
            "spawn",
            "--spore",
            &format!("hello={}", path("hello")),
            "--record",
            &rec.to_string_lossy(),
            "--capture",
            &path("nursery"),
            "--",
            "1",
            "hello",
            "stdio",
        ],
        None,
    );
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert!(run.stdout.contains("child 1(0) said: hello:"), "{}", run.stdout);

    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&rec).unwrap()).unwrap();
    // Under `spawn`, the capability that offered them -- not a section named after the thing.
    assert_eq!(doc["inputs"]["spawn"][0]["name"], "hello", "{doc:#}");
    assert_eq!(doc["inputs"]["spawn"][0]["path"], path("hello"), "{doc:#}");
    // And the spawn itself is in the call log, which is what an audit of a delegating run reads.
    let spawned = doc["audit"].as_array().unwrap().iter().any(|e| e["cap"] == "spawn:hello");
    assert!(spawned, "the spawn is not in the audit: {doc:#}");
}

/// **A bound on delegating is recorded**, so an audit of a run that was refused a second spawn
/// shows what refused it rather than leaving the refusal unexplained.
#[test]
fn a_bound_on_spawning_is_recorded() {
    let tmp = tempfile::TempDir::new().expect("temp dir");
    let rec = tmp.path().join("run.json");

    let run = microbe(
        &[
            "run",
            "--grant",
            "spawn",
            "--spawns",
            "1",
            "--spore",
            &format!("hello={}", path("hello")),
            "--record",
            &rec.to_string_lossy(),
            "--capture",
            &path("nursery"),
            "--",
            "2",
            "hello",
            "stdio",
        ],
        None,
    );
    assert_eq!(run.code, 0, "{}{}", run.stdout, run.stderr);
    assert!(run.stdout.contains("child 1(0) said:"), "the first is allowed: {}", run.stdout);
    assert!(run.stdout.contains("exhausted: spawn.runs-spawned"), "{}", run.stdout);

    let doc: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&rec).unwrap()).unwrap();
    assert_eq!(doc["limits"]["spawns"], 1, "{doc:#}");
    // Both attempts are in the call log, with the second refused.
    let rows: Vec<&serde_json::Value> =
        doc["audit"].as_array().unwrap().iter().filter(|e| e["cap"] == "spawn:hello").collect();
    assert_eq!(rows.len(), 2, "{doc:#}");
    assert_eq!(rows[0]["verdict"], "allow", "{doc:#}");
    assert_eq!(rows[1]["verdict"], "deny", "{doc:#}");
}
