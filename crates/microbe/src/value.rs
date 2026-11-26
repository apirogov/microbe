//! Marshalling component-model values across the host boundary.
//!
//! A compute microbe's signature is arbitrary WIT, and the host learns it by reflection rather
//! than by being compiled against it. So arguments arrive as text and have to be decoded against
//! the type the binary declares. Two surface encodings share that one path:
//!
//! * **WAVE**, the component model's own value syntax, for people and the CLI. Wasmtime provides
//!   it, so there is nothing to define.
//! * **JSON**, for programmatic callers, which needs a mapping because the component model has
//!   shapes JSON does not. The mapping below is that definition, and it is the only one -- both
//!   directions go through this module so they cannot drift apart.
//!
//! ## The JSON mapping
//!
//! | WIT | JSON |
//! | --- | --- |
//! | `bool`, `f32`, `f64`, integers up to 32 bits | the obvious literal |
//! | `s64`, `u64` | number when exactly representable as an `f64`, otherwise a decimal string; both accepted on input |
//! | `char` | a one-character string |
//! | `string` | string |
//! | `list<T>`, `tuple<...>` | array |
//! | `record` | object keyed by field name |
//! | `option<T>` | `null` or the value |
//! | `result<T, E>` | `{"ok": T}` or `{"err": E}`, payload `null` when absent |
//! | `variant` | `{"case-name": payload}`, payload `null` when absent |
//! | `enum` | the case name as a string |
//! | `flags` | array of the set names |
//!
//! Handles -- resources, futures, streams, error contexts -- have no JSON form and are refused.
//! A pure computation cannot accept one anyway: a handle is authority, and the compute flavor has
//! none to give.

use serde_json::{Map, Value as Json};
use wasmtime::Result;
use wasmtime::component::types::Type;
use wasmtime::component::{Val, types};
use wasmtime::error::{bail, format_err};

/// The declared type of one exported function, read from the binary.
#[derive(Debug, Clone)]
pub struct Signature {
    pub params: Vec<(String, Type)>,
    pub results: Vec<Type>,
}

impl Signature {
    pub(crate) fn from_func_type(ty: &types::ComponentFunc) -> Self {
        Self {
            params: ty.params().map(|(name, ty)| (name.to_string(), ty)).collect(),
            results: ty.results().collect(),
        }
    }

    /// The signature as WIT-ish text, for `microbe inspect` and error messages.
    pub fn render(&self, name: &str) -> String {
        let params = self
            .params
            .iter()
            .map(|(n, t)| format!("{n}: {}", render_type(t)))
            .collect::<Vec<_>>()
            .join(", ");
        let results = match self.results.as_slice() {
            [] => String::new(),
            [one] => format!(" -> {}", render_type(one)),
            many => {
                format!(" -> ({})", many.iter().map(render_type).collect::<Vec<_>>().join(", "))
            }
        };
        format!("{name}: func({params}){results}")
    }
}

/// A readable name for a type, enough to tell a caller what shape was expected.
pub fn render_type(ty: &Type) -> String {
    match ty {
        Type::Bool => "bool".into(),
        Type::S8 => "s8".into(),
        Type::U8 => "u8".into(),
        Type::S16 => "s16".into(),
        Type::U16 => "u16".into(),
        Type::S32 => "s32".into(),
        Type::U32 => "u32".into(),
        Type::S64 => "s64".into(),
        Type::U64 => "u64".into(),
        Type::Float32 => "f32".into(),
        Type::Float64 => "f64".into(),
        Type::Char => "char".into(),
        Type::String => "string".into(),
        Type::List(l) => format!("list<{}>", render_type(&l.ty())),
        Type::Record(r) => format!(
            "record {{ {} }}",
            r.fields()
                .map(|f| format!("{}: {}", f.name, render_type(&f.ty)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Type::Tuple(t) => {
            format!("tuple<{}>", t.types().map(|t| render_type(&t)).collect::<Vec<_>>().join(", "))
        }
        Type::Variant(v) => format!(
            "variant {{ {} }}",
            v.cases().map(|c| c.name.to_string()).collect::<Vec<_>>().join(", ")
        ),
        Type::Enum(e) => format!("enum {{ {} }}", e.names().collect::<Vec<_>>().join(", ")),
        Type::Option(o) => format!("option<{}>", render_type(&o.ty())),
        Type::Result(r) => {
            let ok = r.ok().map(|t| render_type(&t)).unwrap_or_else(|| "_".into());
            let err = r.err().map(|t| render_type(&t)).unwrap_or_else(|| "_".into());
            format!("result<{ok}, {err}>")
        }
        Type::Flags(f) => format!("flags {{ {} }}", f.names().collect::<Vec<_>>().join(", ")),
        // A handle's declared name lives in the WIT, not in the runtime type, so the kind is all
        // there is to print. Better that than the debug spelling of an internal index.
        Type::Own(_) => "own<resource>".into(),
        Type::Borrow(_) => "borrow<resource>".into(),
        other => format!("{other:?}"),
    }
}

/// Decodes one WAVE-encoded argument against its declared type.
pub fn from_wave(ty: &Type, text: &str) -> Result<Val> {
    Val::from_wave(ty, text).map_err(|e| {
        format_err!("{e}").context(format!("decoding a {} from WAVE: {text}", render_type(ty)))
    })
}

/// Encodes a value as WAVE.
pub fn to_wave(val: &Val) -> Result<String> {
    val.to_wave()
}

/// Decodes one JSON argument against its declared type.
pub fn from_json(ty: &Type, json: &Json) -> Result<Val> {
    let mismatch = || format_err!("expected {}, got {}", render_type(ty), shape_of(json));
    Ok(match ty {
        Type::Bool => Val::Bool(json.as_bool().ok_or_else(mismatch)?),
        Type::S8 => Val::S8(int(json, ty)? as i8),
        Type::S16 => Val::S16(int(json, ty)? as i16),
        Type::S32 => Val::S32(int(json, ty)? as i32),
        Type::S64 => Val::S64(int(json, ty)?),
        Type::U8 => Val::U8(uint(json, ty)? as u8),
        Type::U16 => Val::U16(uint(json, ty)? as u16),
        Type::U32 => Val::U32(uint(json, ty)? as u32),
        Type::U64 => Val::U64(uint(json, ty)?),
        Type::Float32 => Val::Float32(json.as_f64().ok_or_else(mismatch)? as f32),
        Type::Float64 => Val::Float64(json.as_f64().ok_or_else(mismatch)?),
        Type::Char => {
            let s = json.as_str().ok_or_else(mismatch)?;
            let mut chars = s.chars();
            let c = chars.next().ok_or_else(|| format_err!("expected one character, got \"\""))?;
            if chars.next().is_some() {
                bail!("expected one character, got {s:?}");
            }
            Val::Char(c)
        }
        Type::String => Val::String(json.as_str().ok_or_else(mismatch)?.to_string()),
        Type::List(l) => {
            let items = json.as_array().ok_or_else(mismatch)?;
            let inner = l.ty();
            Val::List(items.iter().map(|i| from_json(&inner, i)).collect::<Result<_>>()?)
        }
        Type::Tuple(t) => {
            let items = json.as_array().ok_or_else(mismatch)?;
            let types: Vec<Type> = t.types().collect();
            if items.len() != types.len() {
                bail!("expected {} tuple elements, got {}", types.len(), items.len());
            }
            Val::Tuple(
                types.iter().zip(items).map(|(t, i)| from_json(t, i)).collect::<Result<_>>()?,
            )
        }
        Type::Record(r) => {
            let obj = json.as_object().ok_or_else(mismatch)?;
            let mut fields = Vec::new();
            for field in r.fields() {
                let value = obj
                    .get(field.name)
                    .ok_or_else(|| format_err!("missing record field {:?}", field.name))?;
                fields.push((field.name.to_string(), from_json(&field.ty, value)?));
            }
            if let Some(unknown) = obj.keys().find(|k| !r.fields().any(|f| f.name == k.as_str())) {
                bail!("unknown record field {unknown:?}");
            }
            Val::Record(fields)
        }
        Type::Option(o) => match json {
            Json::Null => Val::Option(None),
            other => Val::Option(Some(Box::new(from_json(&o.ty(), other)?))),
        },
        Type::Result(r) => {
            let obj = json.as_object().ok_or_else(mismatch)?;
            let (key, payload) = single_key(obj)?;
            match key {
                "ok" => Val::Result(Ok(payload_of(r.ok().as_ref(), payload, "ok")?)),
                "err" => Val::Result(Err(payload_of(r.err().as_ref(), payload, "err")?)),
                other => bail!("expected \"ok\" or \"err\", got {other:?}"),
            }
        }
        Type::Variant(v) => {
            let obj = json.as_object().ok_or_else(mismatch)?;
            let (key, payload) = single_key(obj)?;
            let case = v
                .cases()
                .find(|c| c.name == key)
                .ok_or_else(|| format_err!("unknown variant case {key:?}"))?;
            Val::Variant(key.to_string(), payload_of(case.ty.as_ref(), payload, key)?)
        }
        Type::Enum(e) => {
            let name = json.as_str().ok_or_else(mismatch)?;
            if !e.names().any(|n| n == name) {
                bail!("unknown enum case {name:?}");
            }
            Val::Enum(name.to_string())
        }
        Type::Flags(f) => {
            let items = json.as_array().ok_or_else(mismatch)?;
            let mut set = Vec::new();
            for item in items {
                let name = item.as_str().ok_or_else(|| format_err!("flag names are strings"))?;
                if !f.names().any(|n| n == name) {
                    bail!("unknown flag {name:?}");
                }
                set.push(name.to_string());
            }
            Val::Flags(set)
        }
        other => bail!(
            "{} has no JSON encoding: it is a handle, and a computation with no authority \
             cannot be given one",
            render_type(other)
        ),
    })
}

/// Encodes a value as JSON.
pub fn to_json(val: &Val) -> Result<Json> {
    Ok(match val {
        Val::Bool(v) => Json::Bool(*v),
        Val::S8(v) => (*v).into(),
        Val::S16(v) => (*v).into(),
        Val::S32(v) => (*v).into(),
        Val::S64(v) => wide_int(*v as i128),
        Val::U8(v) => (*v).into(),
        Val::U16(v) => (*v).into(),
        Val::U32(v) => (*v).into(),
        Val::U64(v) => wide_int(*v as i128),
        Val::Float32(v) => float(*v as f64),
        Val::Float64(v) => float(*v),
        Val::Char(v) => Json::String(v.to_string()),
        Val::String(v) => Json::String(v.clone()),
        Val::List(items) | Val::Tuple(items) => {
            Json::Array(items.iter().map(to_json).collect::<Result<_>>()?)
        }
        Val::Record(fields) => {
            let mut obj = Map::new();
            for (name, value) in fields {
                obj.insert(name.clone(), to_json(value)?);
            }
            Json::Object(obj)
        }
        Val::Option(inner) => match inner {
            None => Json::Null,
            Some(v) => to_json(v)?,
        },
        Val::Result(res) => {
            let (key, payload) = match res {
                Ok(p) => ("ok", p),
                Err(p) => ("err", p),
            };
            let mut obj = Map::new();
            obj.insert(
                key.to_string(),
                match payload {
                    Some(v) => to_json(v)?,
                    None => Json::Null,
                },
            );
            Json::Object(obj)
        }
        Val::Variant(case, payload) => {
            let mut obj = Map::new();
            obj.insert(
                case.clone(),
                match payload {
                    Some(v) => to_json(v)?,
                    None => Json::Null,
                },
            );
            Json::Object(obj)
        }
        Val::Enum(case) => Json::String(case.clone()),
        Val::Flags(set) => Json::Array(set.iter().map(|f| Json::String(f.clone())).collect()),
        _ => bail!("this value is a handle and has no JSON encoding"),
    })
}

/// 64-bit integers exceed what a JSON number holds exactly, so wide values become strings.
fn wide_int(v: i128) -> Json {
    const EXACT: i128 = 1 << 53;
    if (-EXACT..=EXACT).contains(&v) {
        Json::Number(serde_json::Number::from(v as i64))
    } else {
        Json::String(v.to_string())
    }
}

fn float(v: f64) -> Json {
    serde_json::Number::from_f64(v).map(Json::Number).unwrap_or(Json::Null)
}

fn int(json: &Json, ty: &Type) -> Result<i64> {
    match json {
        Json::Number(n) => {
            n.as_i64().ok_or_else(|| format_err!("{} is not a whole number in range", n))
        }
        Json::String(s) => s.parse().map_err(|_| format_err!("{s:?} is not an integer")),
        other => bail!("expected {}, got {}", render_type(ty), shape_of(other)),
    }
}

fn uint(json: &Json, ty: &Type) -> Result<u64> {
    match json {
        Json::Number(n) => {
            n.as_u64().ok_or_else(|| format_err!("{} is not a whole number in range", n))
        }
        Json::String(s) => s.parse().map_err(|_| format_err!("{s:?} is not an integer")),
        other => bail!("expected {}, got {}", render_type(ty), shape_of(other)),
    }
}

fn single_key(obj: &Map<String, Json>) -> Result<(&str, &Json)> {
    if obj.len() != 1 {
        bail!("expected an object with exactly one key, got {}", obj.len());
    }
    let (key, value) = obj.iter().next().expect("length checked");
    Ok((key.as_str(), value))
}

fn payload_of(ty: Option<&Type>, json: &Json, label: &str) -> Result<Option<Box<Val>>> {
    match (ty, json) {
        (None, Json::Null) => Ok(None),
        (None, other) => bail!("{label} carries no payload, got {}", shape_of(other)),
        (Some(ty), json) => Ok(Some(Box::new(from_json(ty, json)?))),
    }
}

fn shape_of(json: &Json) -> &'static str {
    match json {
        Json::Null => "null",
        Json::Bool(_) => "a boolean",
        Json::Number(_) => "a number",
        Json::String(_) => "a string",
        Json::Array(_) => "an array",
        Json::Object(_) => "an object",
    }
}

/// Decodes one WAVE-encoded argument per parameter, in order.
pub fn args_from_wave(sig: &Signature, args: &[impl AsRef<str>]) -> Result<Vec<Val>> {
    if args.len() != sig.params.len() {
        bail!("expected {} argument(s), got {}", sig.params.len(), args.len());
    }
    sig.params
        .iter()
        .zip(args)
        .map(|((name, ty), text)| {
            from_wave(ty, text.as_ref()).map_err(|e| e.context(format!("argument {name}")))
        })
        .collect()
}

/// Decodes arguments from JSON: an object keyed by parameter name, or an array in order.
pub fn args_from_json(sig: &Signature, json: &Json) -> Result<Vec<Val>> {
    match json {
        Json::Object(obj) => {
            let mut args = Vec::with_capacity(sig.params.len());
            for (name, ty) in &sig.params {
                let value =
                    obj.get(name).ok_or_else(|| format_err!("missing argument {name:?}"))?;
                args.push(from_json(ty, value).map_err(|e| e.context(format!("argument {name}")))?);
            }
            if let Some(unknown) = obj.keys().find(|k| !sig.params.iter().any(|(n, _)| n == *k)) {
                bail!("unknown argument {unknown:?}");
            }
            Ok(args)
        }
        Json::Array(items) => {
            if items.len() != sig.params.len() {
                bail!("expected {} argument(s), got {}", sig.params.len(), items.len());
            }
            sig.params
                .iter()
                .zip(items)
                .map(|((name, ty), value)| {
                    from_json(ty, value).map_err(|e| e.context(format!("argument {name}")))
                })
                .collect()
        }
        other => bail!("arguments must be an object or an array, got {}", shape_of(other)),
    }
}

/// Renders call results as WAVE, one string per result.
pub fn results_to_wave(results: &[Val]) -> Result<Vec<String>> {
    results.iter().map(to_wave).collect()
}

/// Renders call results as JSON: the value itself for a single result, an array for several.
pub fn results_to_json(results: &[Val]) -> Result<Json> {
    match results {
        [one] => to_json(one),
        many => Ok(Json::Array(many.iter().map(to_json).collect::<Result<_>>()?)),
    }
}
