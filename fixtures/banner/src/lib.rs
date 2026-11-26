//! The macro on a signature the blessed rows cannot fit.
//!
//! Two parameters and a fallible list result, so the WIT the macro derives is
//! `main: func(text: string, width: u32) -> result<list<string>, string>` -- which lands on the
//! JSON row. It is here to hold the macro's type mapping to something a test can read back out
//! of the built component, rather than to the macro's own idea of what it emitted.

#[microbe::main]
fn banner(text: String, width: u32) -> Result<Vec<String>, String> {
    if width == 0 {
        return Err("width must be at least 1".into());
    }
    let text = text.trim_end();
    Ok(text
        .chars()
        .collect::<Vec<_>>()
        .chunks(width as usize)
        .map(|c| c.iter().collect())
        .collect())
}
