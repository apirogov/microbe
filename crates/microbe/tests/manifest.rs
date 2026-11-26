//! The manifest as a file format: what a person writes, what an image carries, and the surgery
//! that puts one inside the other.

use microbe::manifest::{Manifest, SECTION, embed, extract};

const SOURCE: &str = r#"
[microbe]
name    = "redact"
version = "0.1.0"

[requests.capabilities]
stdio = { required = true }
env = {}

[requests.env]
REDACT = { required = true }
MASK = { default = "***" }
"#;

#[test]
fn a_manifest_is_what_the_file_says() {
    let m = Manifest::from_toml(SOURCE).expect("parsing");
    assert_eq!(m.microbe.name, "redact");
    assert_eq!(m.declared(), ["env", "stdio"], "declared, whichever way each is marked");
    assert_eq!(m.required(), ["stdio"], "and only one of them cannot be withheld");
    assert!(m.requests.env["REDACT"].required);
    assert_eq!(m.requests.env["MASK"].default.as_deref(), Some("***"));
    assert!(!m.requests.env["MASK"].required);
}

/// **A manifest cannot ask for a quota** (D36), so a file that tries is refused rather than
/// quietly ignored: ignoring it would let an author believe they had set a limit.
#[test]
fn a_manifest_asking_for_a_quota_is_refused() {
    let with_limits = format!("{SOURCE}\n[defaults.limits]\nmemory = \"16GiB\"\n");
    let e = Manifest::from_toml(&with_limits).expect_err("a quota request must not parse");
    let said = format!("{e}");
    // Names the offending key and what was expected instead. Asserting only that "limits" appears
    // would pass on the echoed source line without the refusal ever naming anything.
    assert!(said.contains("unknown field `defaults`"), "unhelpful error: {said}");
    assert!(said.contains("expected `microbe` or `requests`"), "unhelpful error: {said}");
}

/// **A misspelled `required` is refused rather than read as optional.** The default is the
/// permissive answer, so a typo here would silently hand an author the opposite of what they
/// wrote -- and they would find out when a launch they expected to be refused ran instead.
#[test]
fn a_misspelled_capability_key_is_refused() {
    let typo = SOURCE.replace("stdio = { required = true }", "stdio = { requried = true }");
    let e = Manifest::from_toml(&typo).expect_err("a key nothing reads must not parse");
    let said = format!("{e}");
    assert!(said.contains("unknown field `requried`"), "unhelpful error: {said}");
    assert!(said.contains("expected `required`"), "unhelpful error: {said}");
}

#[test]
fn json_is_canonical_so_an_image_digest_is_stable() {
    let m = Manifest::from_toml(SOURCE).unwrap();
    assert_eq!(m.to_json().unwrap(), m.to_json().unwrap());
    // The maps are ordered, so a manifest built by a different route is the same bytes.
    let again = Manifest::from_json(&m.to_json().unwrap()).unwrap();
    assert_eq!(again.to_json().unwrap(), m.to_json().unwrap());
    assert_eq!(again, m);
}

#[test]
fn a_manifest_names_what_no_declared_capability_covers() {
    let m = Manifest::from_toml(SOURCE).unwrap();
    // A stand-in for the host's real mapping: `stdio` answers for stdout, and nothing answers
    // for the network.
    let covered = |import: &str, declared: &[String]| {
        declared.iter().any(|c| c == "stdio") && import.starts_with("wasi:cli/std")
    };
    let imports = ["wasi:cli/stdout@0.2.6".to_string(), "wasi:sockets/tcp@0.2.6".to_string()];
    assert_eq!(m.undeclared(&imports, covered), ["wasi:sockets/tcp@0.2.6"]);
}

/// The smallest real component: an empty one, which is a valid binary and nothing else.
fn empty_component() -> Vec<u8> {
    wasm_encoder::Component::new().finish()
}

#[test]
fn an_image_carries_its_manifest_and_stays_a_component() {
    let m = Manifest::from_toml(SOURCE).unwrap();
    let image = embed(&empty_component(), &m).expect("embedding");

    // Still parseable as a component: the section framing is right. Writing the body without its
    // id byte produced a binary whose next section id was read out of the JSON.
    wasmparser::Validator::new()
        .validate_all(&image)
        .expect("the stamped image is still a valid component");

    assert_eq!(extract(&image).unwrap(), m);
}

#[test]
fn stamping_twice_replaces_rather_than_accumulates() {
    let first = Manifest::from_toml(SOURCE).unwrap();
    let mut second = first.clone();
    second.microbe.version = "0.2.0".into();

    let once = embed(&empty_component(), &first).unwrap();
    let twice = embed(&once, &second).unwrap();

    assert_eq!(extract(&twice).unwrap().microbe.version, "0.2.0");
    // One section, not two: the old one was cut out, which is the byte surgery that walks back
    // over the length LEB to find the section's id byte.
    let sections = wasmparser::Parser::new(0)
        .parse_all(&twice)
        .filter_map(Result::ok)
        .filter(|p| matches!(p, wasmparser::Payload::CustomSection(c) if c.name() == SECTION))
        .count();
    assert_eq!(sections, 1, "stamping twice left {sections} manifest sections");
    wasmparser::Validator::new().validate_all(&twice).expect("still valid after restamping");
}

/// The length of a custom section is an unsigned LEB128, so a manifest big enough to need two
/// bytes of it is where a back-walk that assumed one byte goes wrong -- and silently, since the
/// bytes it cuts are still *somewhere* in the section.
#[test]
fn a_manifest_needing_a_multi_byte_length_is_still_cut_out_cleanly() {
    let mut big = Manifest::from_toml(SOURCE).unwrap();
    for i in 0..200 {
        big.requests.env.insert(format!("VAR_{i:03}"), Default::default());
    }
    assert!(big.to_json().unwrap().len() > 128, "the fixture is too small to need a second byte");

    let once = embed(&empty_component(), &big).unwrap();
    let twice = embed(&once, &big).unwrap();
    assert_eq!(once.len(), twice.len(), "restamping changed the size, so the cut was wrong");
    wasmparser::Validator::new().validate_all(&twice).expect("still valid");
    assert_eq!(extract(&twice).unwrap(), big);
}

#[test]
fn an_image_with_no_manifest_says_so_rather_than_guessing() {
    assert!(matches!(extract(&empty_component()), Err(microbe::manifest::Error::NoManifest)));
}
