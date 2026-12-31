//! Sup/Root/Ms source procedures; object-address interpolation is explicitly unsupported.
use super::{attrs, el, text, Model, Value, WriterContext, Xml};
fn truthy(v: &Value) -> bool {
    !v.is_null() && v != false
}
fn child(v: &Value, f: &str, ctx: &super::WriterContext) -> Result<String, String> {
    super::multiscripts::child(v, f, ctx)
}
fn safe(v: &Value, f: &str, ctx: &super::WriterContext) -> Result<String, String> {
    if v.is_null() {
        Ok(String::new())
    } else {
        child(v, f, ctx)
    }
}
fn compact_text(v: &Value, f: &str, ctx: &super::WriterContext) -> Result<String, String> {
    if let Some(values) = v.as_array() {
        values
            .iter()
            .filter(|v| !v.is_null())
            .map(|v| child(v, f, ctx))
            .collect::<Result<Vec<_>, _>>()
            .map(|s| s.join(if f == "latex" { " " } else { "" }))
    } else {
        safe(v, f, ctx)
    }
}
fn html_unary(m: &Model, name: &str, ctx: &super::WriterContext) -> Result<String, String> {
    let v = m.field("parameter_one");
    let body = if let Some(values) = v.as_array() {
        Some(
            values
                .iter()
                .map(|v| child(v, "html", ctx))
                .collect::<Result<Vec<_>, _>>()?
                .join(""),
        )
    } else if truthy(v) {
        Some(child(v, "html", ctx)?)
    } else {
        None
    };
    Ok(format!(
        "<i>{name}</i>{}",
        body.map(|s| format!("<i>{s}</i>")).unwrap_or_default()
    ))
}
fn contains_source_node(value: &Value) -> bool {
    match value {
        Value::Object(fields) => {
            fields.contains_key("class") && fields.contains_key("fields")
                || fields.values().any(contains_source_node)
        }
        Value::Array(values) => values.iter().any(contains_source_node),
        _ => false,
    }
}
fn ruby_string(v: &Value) -> Result<String, String> {
    if contains_source_node(v) {
        return Err("unported promised Ruby source object interpolation/inspection".into());
    }
    use crate::source_values::{decode, to_s, Domain, Profile};
    to_s(&decode(v, Domain::Literal, Profile::Canonical)?)
}
// The quote characters an `ms` literal spells: the authored `lquote`/`rquote`
// when the model carries them, the typographic default otherwise.
fn ms_quote_value(m: &Model, key: &str) -> Result<Option<String>, String> {
    let options = m.field("options");
    if options.is_null() {
        return Ok(None);
    }
    let map = options
        .as_object()
        .ok_or("source_render_error: ms options must support lookup")?;
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(quote)) => Ok(Some(quote.clone())),
        Some(_) => Err("source_render_error: ms quote must be a String".into()),
    }
}
fn ms_quote(m: &Model, key: &str, default: &str) -> Result<String, String> {
    Ok(ms_quote_value(m, key)?.unwrap_or_else(|| default.to_string()))
}
// The quoted literal of a MathML ms element, as its writer spells it.
pub(super) fn ms_literal(m: &Model) -> Result<String, String> {
    Ok(format!(
        "{}{}{}",
        ms_quote(m, "lquote", "“")?,
        ruby_string(m.field("parameter_one"))?,
        ms_quote(m, "rquote", "”")?
    ))
}
pub(super) fn handles(m: &Model) -> bool {
    matches!(
        m.class.as_str(),
        "Math::Function::Sup"
            | "Math::Function::Root"
            | "Math::Function::Ms"
            | "Math::Function::Mspace"
    )
}
pub(super) fn text_writer(
    m: &Model,
    f: &str,
    ctx: &super::WriterContext,
) -> Result<String, String> {
    let a = m.field("parameter_one");
    let b = m.field("parameter_two");
    match m.kind() {
        "Sup" => match f {
            "asciimath" => Ok(format!(
                "sup{}",
                if truthy(a) {
                    compact_text(a, f, ctx)?
                } else {
                    String::new()
                }
            )),
            "latex" => Ok(format!("\\sup{{{}}}", compact_text(a, f, ctx)?)),
            "html" => html_unary(m, "&#x2283;", ctx),
            "unicodemath" => Ok(format!("sup⁡{}", safe(a, f, ctx)?)),
            _ => Err("unported Sup format".into()),
        },
        "Root" => match f {
            "asciimath" => {
                let mut out = "root".to_string();
                for v in [a, b] {
                    if truthy(v) {
                        out.push_str(&format!("({})", child(v, f, ctx)?));
                    }
                }
                Ok(out)
            }
            "latex" => Ok(format!(
                "\\sqrt[{}]{{{}}}",
                safe(a, f, ctx)?,
                safe(b, f, ctx)?
            )),
            "html" => {
                let mut out = String::new();
                for v in [a, b] {
                    if truthy(v) {
                        out.push_str(&format!("<i>{}</i>", child(v, f, ctx)?));
                    }
                }
                Ok(out)
            }
            "unicodemath" => Ok(format!(
                "√({}&{})",
                if truthy(a) {
                    child(a, f, ctx)?
                } else {
                    String::new()
                },
                if truthy(b) {
                    child(b, f, ctx)?
                } else {
                    String::new()
                }
            )),
            _ => Err("unported Root format".into()),
        },
        "Ms" => match f {
            "asciimath" => Ok(format!(
                "\"{}{}{}\"",
                ms_quote(m, "lquote", "“")?,
                ruby_string(a)?,
                ms_quote(m, "rquote", "”")?
            )),
            "latex" => Ok(format!(
                "\\text{{{}{}{}}}",
                ms_quote(m, "lquote", "“")?,
                ruby_string(a)?,
                ms_quote(m, "rquote", "”")?
            )),
            "html" => html_unary(m, "ms", ctx),
            "unicodemath" => {
                let node = serde_json::json!({"class":"Math::Function::Text","fields":{"parameter_one":a}});
                super::render_text(&Model::from_value(&node)?, f, ctx)
            }
            _ => Err("unported Ms format".into()),
        },
        "Mspace" => match f {
            "latex" => {
                let width = match m.field("width") {
                    Value::String(width) => width.clone(),
                    Value::Null => "0em".to_string(),
                    _ => return Err("unported Mspace width".into()),
                };
                Ok(format!("\\hspace{{{width}}}"))
            }
            "asciimath" | "unicodemath" | "html" => Ok(String::new()),
            _ => Err("unported Mspace format".into()),
        },
        _ => Err("unported leaf class".into()),
    }
}
fn direct(v: &Value, f: &str, ctx: &WriterContext) -> Result<Vec<Xml>, String> {
    if v.is_null() {
        Ok(vec![])
    } else {
        super::multiscripts::xml_child(v, f, ctx)
    }
}
fn compact_xml(v: &Value, f: &str, ctx: &WriterContext) -> Result<Vec<Xml>, String> {
    if let Some(values) = v.as_array() {
        let mut out = vec![];
        for v in values.iter().filter(|v| !v.is_null()) {
            out.extend(direct(v, f, ctx)?);
        }
        Ok(out)
    } else {
        direct(v, f, ctx)
    }
}
fn omml_parameter(v: &Value, ctx: &WriterContext) -> Result<Vec<Xml>, String> {
    if !truthy(v) {
        return Ok(vec![super::run("&#8203;")]);
    }
    if let Some(values) = v.as_array() {
        let mut out = vec![];
        for value in values {
            out.extend(super::multiscripts::xml_child(value, "omml", ctx)?);
        }
        Ok(out)
    } else {
        direct(v, "omml", ctx)
    }
}
pub(super) fn xml(m: &Model, f: &str, ctx: &WriterContext) -> Result<Vec<Xml>, String> {
    let a = m.field("parameter_one");
    let b = m.field("parameter_two");
    match m.kind() {
        "Sup" => {
            let mut body = compact_xml(a, f, ctx)?;
            if f == "mathml" {
                if !truthy(m.field("hide_function_name")) {
                    body.insert(0, el("mo", vec![text("sup")]));
                }
                Ok(vec![el("mrow", body)])
            } else {
                if !truthy(m.field("hide_function_name")) {
                    body.insert(0, el("m:r", vec![el("m:t", vec![text("sup")])]));
                }
                Ok(body)
            }
        }
        "Root" => {
            if f == "mathml" {
                let mut body = direct(b, f, ctx)?;
                body.extend(direct(a, f, ctx)?);
                Ok(vec![el("mroot", body)])
            } else {
                Ok(vec![el(
                    "m:rad",
                    vec![
                        el(
                            "m:radPr",
                            vec![attrs(
                                "m:degHide",
                                vec![("m:val".into(), "off".into())],
                                vec![],
                            )],
                        ),
                        el("m:deg", omml_parameter(a, ctx)?),
                        el("m:e", omml_parameter(b, ctx)?),
                    ],
                )])
            }
        }
        "Ms" => {
            if f == "mathml" {
                let mut attributes = vec![];
                for key in ["lquote", "rquote"] {
                    if let Some(quote) = ms_quote_value(m, key)? {
                        attributes.push((key.to_string(), quote));
                    }
                }
                Ok(vec![attrs(
                    "ms",
                    attributes,
                    vec![text(a.as_str().ok_or(
                        "source_render_error: ms XML append requires a String",
                    )?)],
                )])
            } else {
                // A string literal is a plain run: ECMA-376 has no bare m:t.
                Ok(vec![el(
                    "m:r",
                    vec![
                        el(
                            "m:rPr",
                            vec![attrs("m:sty", vec![("m:val".into(), "p".into())], vec![])],
                        ),
                        el("m:t", vec![text(&ms_literal(m)?)]),
                    ],
                )])
            }
        }
        "Mspace" => {
            if f == "mathml" {
                let mut attributes = vec![];
                for key in ["width", "height", "depth"] {
                    if let Some(value) = m.field(key).as_str() {
                        attributes.push((key.to_string(), value.to_string()));
                    }
                }
                Ok(vec![attrs("mspace", attributes, vec![])])
            } else {
                // The zero-width-space run: ECMA-376 has no bare space element.
                Ok(vec![el("m:r", vec![el("m:t", vec![text("&#8203;")])])])
            }
        }
        _ => Err("unported leaf XML class".into()),
    }
}
