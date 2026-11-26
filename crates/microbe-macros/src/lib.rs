//! `#[microbe::main]`: the WIT a microbe would otherwise write by hand.
//!
//! A microbe is one typed function, and the host reads its signature to decide how to present
//! it. Saying that in WIT costs ten lines of boilerplate around a four-line function, and the
//! boilerplate is derivable from the Rust signature, so this derives it:
//!
//! ```ignore
//! #[microbe::main]
//! fn greet(name: String) -> String {
//!     format!("hello, {}!", name.trim_end())
//! }
//! ```
//!
//! becomes a component exporting `main: func(name: string) -> string`, which `microbe run`
//! presents on a pipe and `microbe call` drives by name.
//!
//! **Every shape the host presents is written this way**, the streaming one included:
//!
//! ```ignore
//! #[microbe::main]
//! fn shout(stdin: InputStream, stdout: OutputStream, stderr: OutputStream) -> Result<(), u8>
//! ```
//!
//! That row is routed to `microbe:abi/tool`, which the SDK already carries, rather than derived
//! -- an inline world resolves a `use wasi:io/streams` only against WIT on disk beside the crate
//! being compiled, and that is the author's crate. The author never sees the difference.
//!
//! **It only maps types it can name.** A record or a variant still wants hand-written WIT, and
//! this says so with a compile error rather than approximating -- a macro that half-works is
//! worse than one that points at the thing that does.
//!
//! The export is always called `main`, whatever the Rust function is called, because that is
//! the name entry resolution looks for.

use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::spanned::Spanned;
use syn::{Error, FnArg, ItemFn, Pat, PathArguments, ReturnType, Type, parse_macro_input};

#[proc_macro_attribute]
pub fn main(attr: proc_macro::TokenStream, item: TokenStream) -> TokenStream {
    if !attr.is_empty() {
        let msg = "`#[microbe::main]` takes no arguments: the signature says everything";
        return Error::new(proc_macro2::TokenStream::from(attr).span(), msg)
            .to_compile_error()
            .into();
    }
    let func = parse_macro_input!(item as ItemFn);
    match expand(func) {
        Ok(tokens) => tokens.into(),
        Err(e) => e.to_compile_error().into(),
    }
}

fn expand(func: ItemFn) -> Result<proc_macro2::TokenStream, Error> {
    refuse_unsupported(&func)?;

    // The streaming row is the one shape this does not derive, because it does not have to: the
    // SDK already carries `microbe:abi/tool`, whose `run` is this signature exactly. Deriving it
    // instead would mean generating a world that `use`s `wasi:io/streams`, and an inline world
    // resolves a `use` only against WIT on disk beside the crate being compiled -- which is the
    // author's crate, where no such directory exists. So this arm routes to the export that is
    // already there, and the author still writes one annotated function.
    if streaming(&func.sig) {
        // Checked here rather than left to the generated `impl`, whose mismatch would be
        // reported against a trait the author never wrote.
        let status = match &func.sig.output {
            ReturnType::Default => false,
            ReturnType::Type(_, ty) => wit_type(ty).is_ok_and(|w| w == "result<_, u8>"),
        };
        if !status {
            return Err(Error::new(
                func.sig.output.span(),
                "a streaming microbe returns `Result<(), u8>`: `ok` is a zero exit status, and \
                 the `err` carries the status the caller should see",
            ));
        }
        return Ok(streaming_expansion(&func));
    }

    let name = &func.sig.ident;
    let mut declared = Vec::new();
    let mut forwarded = Vec::new();
    for arg in &func.sig.inputs {
        let FnArg::Typed(typed) = arg else {
            return Err(Error::new(arg.span(), "a microbe's entry point takes no `self`"));
        };
        let Pat::Ident(ident) = &*typed.pat else {
            return Err(Error::new(
                typed.pat.span(),
                "each parameter needs a plain name, because it becomes the WIT parameter name \
                 a JSON caller keys on",
            ));
        };
        let wit = wit_type(&typed.ty)?;
        declared.push(format!("{}: {wit}", kebab(&ident.ident.to_string())));
        forwarded.push(ident.ident.clone());
    }

    let returns = match &func.sig.output {
        ReturnType::Default => String::new(),
        ReturnType::Type(_, ty) if is_unit(ty) => String::new(),
        ReturnType::Type(_, ty) => format!(" -> {}", wit_type(ty)?),
    };

    let world = format!(
        "package microbe:entry@0.1.0;\nworld microbe {{\n  export main: func({}){returns};\n}}",
        declared.join(", ")
    );
    // Its own module, so a crate that uses this macro does not silently gain `Guest`, `export!`
    // and everything `generate_all` gathers at its own root.
    let shim = format_ident!("__microbe_{name}");
    let params = &func.sig.inputs;
    let output = &func.sig.output;

    Ok(quote! {
        #func

        #[doc(hidden)]
        mod #shim {
            ::microbe::guest::wit_bindgen::generate!({
                inline: #world,
                world: "microbe",
                // The SDK's copy, so a guest needs no `wit-bindgen` dependency of its own.
                runtime_path: "::microbe::guest::wit_bindgen::rt",
                generate_all,
            });

            struct Entry;

            impl Guest for Entry {
                fn main(#params) #output {
                    super::#name(#(#forwarded),*)
                }
            }

            export!(Entry);
        }
    })
}

/// Whether this is the streaming row: the three handles in, a status out.
///
/// Matched on the *whole* signature rather than on a parameter, so a function taking one stream
/// among other things still gets the error that names what the shape has to be, instead of
/// silently compiling into an export whose arguments do not line up.
fn streaming(sig: &syn::Signature) -> bool {
    let types: Vec<&Type> = sig
        .inputs
        .iter()
        .filter_map(|a| match a {
            FnArg::Typed(t) => Some(&*t.ty),
            FnArg::Receiver(_) => None,
        })
        .collect();
    matches!(types.as_slice(), [i, o, e]
        if named(i, "InputStream") && named(o, "OutputStream") && named(e, "OutputStream"))
}

/// Whether a type's last path segment is this identifier, which is how a stream is recognised:
/// `InputStream`, `microbe::guest::InputStream` and an alias of either all read the same.
fn named(ty: &Type, want: &str) -> bool {
    matches!(ty, Type::Path(p) if p.path.segments.last().is_some_and(|s| s.ident == want))
}

/// The streaming row, routed to the export the SDK already has.
fn streaming_expansion(func: &ItemFn) -> proc_macro2::TokenStream {
    let name = &func.sig.ident;
    let shim = format_ident!("__microbe_{name}");
    quote! {
        #func

        #[doc(hidden)]
        mod #shim {
            struct Entry;

            impl ::microbe::guest::Filter for Entry {
                fn run(
                    stdin: ::microbe::guest::InputStream,
                    stdout: ::microbe::guest::OutputStream,
                    stderr: ::microbe::guest::OutputStream,
                ) -> ::core::result::Result<(), u8> {
                    super::#name(stdin, stdout, stderr)
                }
            }

            ::microbe::guest::export_filter!(Entry);
        }
    }
}

fn refuse_unsupported(func: &ItemFn) -> Result<(), Error> {
    let sig = &func.sig;
    for (what, bad) in [
        ("async", sig.asyncness.is_some()),
        ("unsafe", sig.unsafety.is_some()),
        ("generic", !sig.generics.params.is_empty()),
        ("variadic", sig.variadic.is_some()),
    ] {
        if bad {
            return Err(Error::new(
                sig.span(),
                format!("a microbe's entry point cannot be {what}: it is one call, in and out"),
            ));
        }
    }
    Ok(())
}

/// A Rust type as the WIT that means the same thing, or a refusal naming the way out.
fn wit_type(ty: &Type) -> Result<String, Error> {
    if is_unit(ty) {
        return Ok("_".into());
    }
    let Type::Path(path) = ty else {
        return Err(unmappable(ty));
    };
    let Some(last) = path.path.segments.last() else {
        return Err(unmappable(ty));
    };
    let plain = |s: &str| Ok(s.to_string());
    match last.ident.to_string().as_str() {
        "String" | "str" => plain("string"),
        "bool" => plain("bool"),
        "char" => plain("char"),
        "u8" => plain("u8"),
        "u16" => plain("u16"),
        "u32" => plain("u32"),
        "u64" => plain("u64"),
        "i8" => plain("s8"),
        "i16" => plain("s16"),
        "i32" => plain("s32"),
        "i64" => plain("s64"),
        "f32" => plain("f32"),
        "f64" => plain("f64"),
        "Vec" => Ok(format!("list<{}>", one_argument(last, ty)?)),
        "Option" => Ok(format!("option<{}>", one_argument(last, ty)?)),
        "Result" => {
            let args = arguments(last, ty)?;
            match args.as_slice() {
                [ok] => Ok(format!("result<{ok}>")),
                [ok, err] => Ok(format!("result<{ok}, {err}>")),
                _ => Err(unmappable(ty)),
            }
        }
        // A stream is only ever part of the streaming row, and that row is matched on the whole
        // signature. Reaching here means the signature was nearly it, so the error says what it
        // has to be rather than that a type cannot be named.
        "InputStream" | "OutputStream" => Err(Error::new(
            ty.span(),
            "a stream handle belongs to the streaming shape, which is the whole signature \
             `fn f(stdin: InputStream, stdout: OutputStream, stderr: OutputStream) -> \
             Result<(), u8>` and not one parameter among others",
        )),
        _ => Err(unmappable(ty)),
    }
}

fn unmappable(ty: &Type) -> Error {
    Error::new(
        ty.span(),
        "`#[microbe::main]` cannot name this type in WIT. It knows the scalars, `String`, \
         `Vec<T>`, `Option<T>` and `Result<T, E>`. A record, a variant or a resource wants a \
         `wit_bindgen::generate!` of its own -- the macro is a shortcut, not the only road.",
    )
}

fn arguments(segment: &syn::PathSegment, ty: &Type) -> Result<Vec<String>, Error> {
    let PathArguments::AngleBracketed(args) = &segment.arguments else {
        return Err(unmappable(ty));
    };
    args.args
        .iter()
        .map(|a| match a {
            syn::GenericArgument::Type(inner) => wit_type(inner),
            _ => Err(unmappable(ty)),
        })
        .collect()
}

fn one_argument(segment: &syn::PathSegment, ty: &Type) -> Result<String, Error> {
    match arguments(segment, ty)?.as_slice() {
        [only] => Ok(only.clone()),
        _ => Err(unmappable(ty)),
    }
}

fn is_unit(ty: &Type) -> bool {
    matches!(ty, Type::Tuple(t) if t.elems.is_empty())
}

/// WIT identifiers are kebab-case, Rust parameters are snake_case, and the WIT name is what a
/// JSON caller keys on -- so the translation has to be the obvious one.
fn kebab(name: &str) -> String {
    name.trim_start_matches('_').replace('_', "-")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The WIT world the macro would emit, pulled back out of the expansion.
    ///
    /// Read from the generated tokens rather than from a copy of the formatting rule, so a
    /// change to how the world is built shows up here instead of agreeing with itself.
    fn world_of(source: &str) -> Result<String, String> {
        let func: ItemFn = syn::parse_str(source).expect("parsing the test's own function");
        let tokens = expand(func).map_err(|e| e.to_string())?;
        let text = tokens.to_string();
        let start = text.find("package microbe:entry").ok_or("no world in the expansion")?;
        let rest = &text[start..];
        let end = rest.find("\\n}").ok_or("the world did not close")? + 3;
        Ok(rest[..end].replace("\\n", "\n"))
    }

    fn exported(source: &str) -> String {
        world_of(source)
            .expect("a mappable signature")
            .lines()
            .find(|l| l.contains("export main"))
            .expect("an export")
            .trim()
            .to_string()
    }

    /// What the expansion refers to, flattened, for the arm that generates no world.
    fn expansion_of(source: &str) -> String {
        let func: ItemFn = syn::parse_str(source).expect("parsing the test's own function");
        expand(func).expect("a supported signature").to_string()
    }

    #[test]
    fn the_streaming_row_is_the_same_annotation() {
        // The one row that is routed rather than derived. It must still be reached by `#[main]`,
        // because an author choosing between two macros is the fork this exists to remove.
        let text = expansion_of(
            "fn shout(i: InputStream, o: OutputStream, e: OutputStream) -> Result<(), u8> \
             { todo!() }",
        );
        assert!(text.contains("export_filter"), "it routes to the SDK's export: {text}");
        assert!(text.contains("Filter"), "through the trait the SDK already has: {text}");
        assert!(
            !text.contains("package microbe:entry"),
            "and generates no world of its own: {text}"
        );
    }

    #[test]
    fn a_streaming_signature_returning_the_wrong_thing_says_what_it_must_be() {
        // Left to the generated `impl`, this would be a type error against a trait the author
        // never wrote.
        let func: ItemFn = syn::parse_str(
            "fn f(i: InputStream, o: OutputStream, e: OutputStream) -> String { todo!() }",
        )
        .expect("parsing");
        let err = expand(func).expect_err("refused").to_string();
        assert!(err.contains("Result<(), u8>"), "{err}");
    }

    #[test]
    fn a_stream_outside_the_streaming_shape_names_the_whole_shape() {
        let err = world_of("fn f(name: String, o: OutputStream) -> String { todo!() }")
            .expect_err("refused");
        assert!(err.contains("whole signature"), "{err}");
    }

    #[test]
    fn the_export_is_always_called_main() {
        // Whatever the Rust function is called: `main` is the name entry resolution looks for.
        assert_eq!(
            exported("fn greet(name: String) -> String { todo!() }"),
            "export main: func(name: string) -> string;"
        );
    }

    #[test]
    fn scalars_and_containers_map_to_their_wit_spelling() {
        assert_eq!(
            exported("fn f(a: u32, b: i64, c: bool, d: f64) -> char { todo!() }"),
            "export main: func(a: u32, b: s64, c: bool, d: f64) -> char;"
        );
        assert_eq!(
            exported("fn f(xs: Vec<u8>) -> Vec<String> { todo!() }"),
            "export main: func(xs: list<u8>) -> list<string>;"
        );
        assert_eq!(
            exported("fn f(x: Option<u32>) -> Result<Vec<String>, String> { todo!() }"),
            "export main: func(x: option<u32>) -> result<list<string>, string>;"
        );
    }

    #[test]
    fn a_unit_is_the_absence_of_a_thing_not_a_type() {
        // No result at all, and `_` inside a `result` -- which is how WIT says "nothing here".
        assert_eq!(exported("fn f(x: u32) {}"), "export main: func(x: u32);");
        assert_eq!(exported("fn f() -> () { todo!() }"), "export main: func();");
        assert_eq!(
            exported("fn f() -> Result<(), u8> { todo!() }"),
            "export main: func() -> result<_, u8>;"
        );
    }

    #[test]
    fn a_parameter_name_crosses_as_the_name_a_json_caller_keys_on() {
        assert_eq!(
            exported("fn f(max_count: u32) -> String { todo!() }"),
            "export main: func(max-count: u32) -> string;"
        );
    }

    #[test]
    fn a_type_it_cannot_name_is_refused_and_says_where_to_go() {
        let err = world_of("fn f(c: Config) -> String { todo!() }").expect_err("refused");
        assert!(err.contains("cannot name this type in WIT"), "{err}");
        assert!(err.contains("wit_bindgen::generate!"), "it names the way out: {err}");
    }

    #[test]
    fn a_signature_that_is_not_one_call_in_and_out_is_refused() {
        for (source, why) in [
            ("async fn f(x: u32) -> String { todo!() }", "async"),
            ("fn f<T>(x: T) -> String { todo!() }", "generic"),
            ("unsafe fn f(x: u32) -> String { todo!() }", "unsafe"),
        ] {
            let err = world_of(source).expect_err("refused");
            assert!(err.contains(why), "expected {why:?} in {err}");
        }
    }
}
