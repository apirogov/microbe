//! Masks every match of the patterns it is given -- an API token, a key, an email address --
//! before the text goes anywhere else. One annotated function, and a plain Unix tool:
//!
//! ```text
//! microbe run redact.wasm -- 'ghp_[A-Za-z0-9]{36}' 'AKIA[0-9A-Z]{16}' < deploy.log > clean.log
//! ```
//!
//! The signature is `func(string) -> result<string, string>`, so the host hands it the whole of
//! stdin and writes what comes back to stdout, with no line of stream plumbing. The patterns are
//! its ordinary command-line arguments, and the same image is reachable by name through
//! `microbe call`.
//!
//! What makes it a microbe is what it can reach: its streams, its arguments and the one variable
//! its manifest declares, `MASK`. There is no way for it to read any other variable, open any
//! file, or reach the network.
//!
//! It fails closed. No pattern is a usage error rather than passing the input through, and so is
//! a pattern that does not parse.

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
        // `NoExpand`: a mask is literal text, so a `$1` in it is not a capture reference.
        text = re.replace_all(&text, NoExpand(&mask)).into_owned();
    }
    Ok(text)
}
