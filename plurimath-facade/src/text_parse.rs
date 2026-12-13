//! Accepted LaTeX/Unicode stage captures -> existing source common-node wire.
//! Parsing is delegated to the pinned stage crates; this module only transforms captures.
mod capture;
mod latex;
mod table;
mod unicode;
use crate::model::{formula, node, number};
use serde_json::{json, Map, Value};
use std::cell::RefCell;
thread_local! {
    static LATEX: RefCell<Option<latexmath::Parser>> = const { RefCell::new(None) };
    static UNICODE: RefCell<Option<umath::Parser>> = const { RefCell::new(None) };
}
fn error(code: &str, message: impl ToString) -> Value {
    json!({"code":code,"message":message.to_string()})
}
fn incomplete(message: impl ToString) -> Value {
    error("INCOMPLETE_TEXT_TRANSLATION", message)
}
fn untag(v: &Value) -> Result<Value, Value> {
    if let Some(s) = v.get("slice") {
        return Ok(s.clone());
    }
    if let Some(a) = v.get("array").and_then(Value::as_array) {
        return a
            .iter()
            .map(untag)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array);
    }
    if let Some(a) = v.get("hash").and_then(Value::as_array) {
        let mut m = Map::new();
        for pair in a {
            let key = pair[0]
                .get("sym")
                .or_else(|| pair[0].get("str"))
                .and_then(Value::as_str)
                .ok_or_else(|| incomplete("invalid canonical capture key"))?;
            if m.insert(key.into(), untag(&pair[1])?).is_some() {
                return Err(incomplete("duplicate canonical capture key"));
            }
        }
        return Ok(Value::Object(m));
    }
    if let Some(a) = v.as_array() {
        return a
            .iter()
            .map(untag)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array);
    }
    Ok(v.clone())
}
fn one(mut values: Vec<Value>) -> Value {
    if values.len() == 1 {
        values.pop().unwrap()
    } else {
        formula(values)
    }
}
fn unfence(v: Value) -> Value {
    if v["class"] == "Math::Function::Fenced" {
        if let Some(a) = v["fields"]["parameter_two"].as_array() {
            return one(a.clone());
        }
    }
    v
}
fn fenced(left: Value, body: Vec<Value>, right: Value) -> Value {
    node(
        "Math::Function::Fenced",
        json!({"options":{},"parameter_one":left,"parameter_two":body,"parameter_three":right}),
    )
}
fn unary(name: &str, arg: Value) -> Result<Value, Value> {
    // The arrow and brace accents read as the accent set over/under the
    // body, with Plurimath building the glyph itself (SET_ACCENTS).
    if let Some(set) = set_accent(name, arg.clone()) {
        return set;
    }
    let class = match name {
        "sqrt" => "Math::Function::Sqrt",
        "cancel" => "Math::Function::Cancel",
        "bcancel" | "xcancel" => "Math::Function::Cancel",
        "phantom" | "vphantom" | "hphantom" => "Math::Function::Phantom",
        "hom" => "Math::Function::Hom",
        "hat" | "widehat" => "Math::Function::Hat",
        "vec" => "Math::Function::Vec",
        "bar" | "overline" => "Math::Function::Bar",
        "underbrace" => "Math::Function::Ubrace",
        "overbrace" => "Math::Function::Obrace",
        "boxed" => "Math::Function::Box",
        "deg" => "Math::Function::Deg",
        "det" => "Math::Function::Det",
        "max" => "Math::Function::Max",
        "gcd" => "Math::Function::Gcd",
        "dot" => "Math::Function::Dot",
        "ddot" => "Math::Function::Ddot",
        "tilde" | "widetilde" => "Math::Function::Tilde",
        "sin" => "Math::Function::Sin",
        "cos" => "Math::Function::Cos",
        "tan" => "Math::Function::Tan",
        "ln" => "Math::Function::Ln",
        "sinh" => "Math::Function::Sinh",
        "cosh" => "Math::Function::Cosh",
        "tanh" => "Math::Function::Tanh",
        "coth" => "Math::Function::Coth",
        "limsup" => "Math::Function::Limsup",
        "liminf" => "Math::Function::Liminf",

        _ => {
            return Err(incomplete(format!(
                "unported source unary constructor {name}"
            )))
        }
    };
    let mut fields = json!({"parameter_one":arg});
    if [
        "hat",
        "widehat",
        "vec",
        "bar",
        "overline",
        "underbrace",
        "overbrace",
        "dot",
        "ddot",
        "tilde",
        "widetilde",
    ]
    .contains(&name)
    {
        fields["attributes"] = json!({})
    }
    Ok(node(class, fields))
}

/// The arrow and brace accents (SET_ACCENTS): the glyph is synthesized, the
/// body is the second parameter.
fn set_accent(name: &str, body: Value) -> Option<Result<Value, Value>> {
    let (class, glyph) = match name {
        "overrightarrow" => ("Overset", "rightarrow"),
        "overleftarrow" => ("Overset", "gets"),
        "overleftrightarrow" => ("Overset", "leftrightarrow"),
        "underleftarrow" => ("Underset", "gets"),
        "underrightarrow" => ("Underset", "rightarrow"),
        "underleftrightarrow" => ("Underset", "leftrightarrow"),
        "Overrightarrow" => ("Overset", "rightarrow"),
        "overgroup" => ("Overset", "⏞"),
        "undergroup" => ("Underset", "⏟"),
        "overleftharpoon" => ("Overset", "↼"),
        "overrightharpoon" => ("Overset", "⇀"),
        "underleftharpoon" => ("Underset", "↿"),
        "underrightharpoon" => ("Underset", "⇃"),
        _ => return None,
    };
    Some(Ok(node(
        &format!("Math::Function::{class}"),
        json!({"parameter_one":crate::symbols::symbol(glyph),"parameter_two":body}),
    )))
}
fn tx(format: &str, v: &Value, depth: usize) -> Result<Vec<Value>, Value> {
    if depth > 128 {
        return Err(error("RESOURCE_LIMIT", "common converter depth exceeds128"));
    }
    if let Some(a) = v.as_array() {
        let mut out = Vec::new();
        for x in a {
            out.extend(tx(format, x, depth + 1)?)
        }
        return Ok(out);
    }
    if v.is_null() {
        return Ok(Vec::new());
    }
    let m = v
        .as_object()
        .ok_or_else(|| incomplete("capture scalar outside a source leaf rule"))?;
    if let Some(values) = capture::parse(format, m, depth)? {
        return Ok(values);
    }
    if format == "unicode" {
        if let Some(values) = unicode::tx(m, &|x| tx(format, x, depth + 1))? {
            return Ok(values);
        }
    }
    if m.contains_key("whole") && m.contains_key("decimal") {
        if m.keys()
            .any(|key| !["whole", "decimal", "fractional"].contains(&key.as_str()))
        {
            return Err(incomplete("unported decimal capture fields"));
        }
        let numeric = |value: &Value| -> Result<String, Value> {
            let result = one(tx(format, value, depth + 1)?);
            if result["class"] != "Math::Number" {
                return Err(incomplete("decimal component is not a source number"));
            }
            result["fields"]["value"]
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| incomplete("non-string decimal component"))
        };
        let whole = numeric(&m["whole"])?;
        let decimal = m["decimal"]
            .as_str()
            .ok_or_else(|| incomplete("non-string decimal delimiter"))?;
        let value = if let Some(fractional) = m.get("fractional") {
            format!("{whole}{decimal}{}", numeric(fractional)?)
        } else {
            format!("{decimal}{whole}")
        };
        return Ok(vec![number(&latex::number_text(&value))]);
    }
    if format == "latex" && m.contains_key("lparen") && m.contains_key("rparen") {
        if m.len() == 2 {
            return Ok(Vec::new());
        }
        if m.len() == 3 && m.contains_key("expression") {
            return Ok(vec![formula(tx(format, &m["expression"], depth + 1)?)]);
        }
        return Err(incomplete("unported grouped expression capture fields"));
    }
    if m.len() == 3
        && m.contains_key("root")
        && m.contains_key("first_value")
        && m.contains_key("second_value")
    {
        let first = one(tx(format, &m["first_value"], depth + 1)?);
        let second = one(tx(format, &m["second_value"], depth + 1)?);
        return Ok(vec![node(
            "Math::Function::Root",
            json!({"parameter_one":first,"parameter_two":second}),
        )]);
    }
    if format == "latex" {
        if let Some(values) = latex::capture(m, depth)? {
            return Ok(values);
        }
    }
    if m.len() == 1 && m.get("environment").is_some_and(Value::is_object) {
        return tx(format, &m["environment"], depth + 1);
    }
    if format == "latex" && m.get("environment").is_some_and(Value::is_string) {
        return table::parse(m, depth + 1);
    }
    // Parent script productions retain operand order explicitly, never hash sort order.
    if m.contains_key("base") && (m.contains_key("sub") || m.contains_key("sup")) {
        if m.keys()
            .any(|key| !["base", "sub", "sup"].contains(&key.as_str()))
        {
            return Err(incomplete("unported additional source capture fields"));
        }
        let base_values = tx(format, &m["base"], depth + 1)?;
        // Source unicode rules.rb 1161-1193: a sequence base powers only its last
        // item; a simple sup wraps the result in a Formula, a sequence sup does not.
        if format == "unicode"
            && m.contains_key("sup")
            && !m.contains_key("sub")
            && base_values.len() > 1
        {
            let sup = tx(format, &m["sup"], depth + 1)?;
            let simple_sup = sup.len() == 1;
            let mut values = base_values;
            let last = values.pop().unwrap();
            values.push(node(
                "Math::Function::Power",
                json!({"parameter_one":last,"parameter_two":unfence(one(sup))}),
            ));
            return Ok(if simple_sup {
                vec![formula(values)]
            } else {
                values
            });
        }
        // Source unicode rules.rb 1076-1098: a sequence base subscripts only its
        // last item and stays a list; a simple Underset sub takes that item.
        if format == "unicode"
            && m.contains_key("sub")
            && !m.contains_key("sup")
            && base_values.len() > 1
        {
            let mut sub = tx(format, &m["sub"], depth + 1)?;
            let mut values = base_values;
            let last = values.pop().unwrap();
            let object = if sub.len() == 1 && sub[0]["class"] == "Math::Function::Underset" {
                let mut under = sub.pop().unwrap();
                under["fields"]["parameter_two"] = last;
                under
            } else {
                let sub = match sub.len() {
                    0 => Value::Null,
                    1 => unicode::unfenced(sub.pop().unwrap()),
                    _ => formula(sub),
                };
                node(
                    "Math::Function::Base",
                    json!({"parameter_one":last,"parameter_two":sub}),
                )
            };
            values.push(object);
            return Ok(values);
        }
        // Source unicode rules.rb 2164-2173: a sequence base takes simple scripts
        // on its last item only.
        if format == "unicode"
            && m.contains_key("sub")
            && m.contains_key("sup")
            && base_values.len() > 1
        {
            let sub = tx(format, &m["sub"], depth + 1)?;
            let sup = tx(format, &m["sup"], depth + 1)?;
            if sub.len() == 1 && sup.len() == 1 {
                let mut values = base_values;
                let last = values.pop().unwrap();
                values.push(node(
                    "Math::Function::PowerBase",
                    json!({"parameter_one":last,"parameter_two":unicode::unfenced(one(sub)),"parameter_three":unicode::unfenced(one(sup))}),
                ));
                return Ok(values);
            }
        }
        let mut base = one(base_values);
        // Source base:simple/sup:simple: an Overset with no operand yet takes the base.
        if format == "unicode" && m.contains_key("sup") && !m.contains_key("sub") {
            let mut sup = tx(format, &m["sup"], depth + 1)?;
            if sup.len() == 1
                && sup[0]["class"] == "Math::Function::Overset"
                && sup[0]["fields"]["parameter_two"].is_null()
            {
                let mut overset = sup.pop().unwrap();
                overset["fields"]["parameter_two"] = unicode::unfenced(base);
                return Ok(vec![overset]);
            }
        }
        // Source base:simple/sub:simple: an empty binary function takes the subscript first.
        if format == "unicode"
            && m.contains_key("sub")
            && !m.contains_key("sup")
            && ["Obrace", "Oint", "Prod", "Sum", "Int", "Lim", "Inf", "Log"]
                .iter()
                .any(|kind| base["class"] == format!("Math::Function::{kind}"))
            && (base["fields"]["parameter_one"].is_null()
                || base["fields"]["parameter_one"] == false)
        {
            let mut sub = tx(format, &m["sub"], depth + 1)?;
            if sub.len() == 1 {
                let sub = sub.pop().unwrap();
                base["fields"]["parameter_one"] = if sub["class"] == "Math::Function::Underset" {
                    sub["fields"]["parameter_one"].clone()
                } else {
                    unicode::unfenced(sub)
                };
                return Ok(vec![base]);
            }
        }
        // Unicode source base:simple/sup:simple fills an empty binary operand.
        if format == "unicode"
            && !m.contains_key("sub")
            && ["Obrace", "Oint", "Prod", "Sum", "Int", "Lim", "Inf", "Log"]
                .iter()
                .any(|kind| base["class"] == format!("Math::Function::{kind}"))
            && (base["fields"]["parameter_one"].is_null()
                || base["fields"]["parameter_one"] == false)
        {
            let mut superscript = tx(format, &m["sup"], depth + 1)?;
            if superscript.len() == 1 {
                base["fields"]["parameter_two"] = unfence(superscript.pop().unwrap());
                return Ok(vec![base]);
            }
        }
        // Source base:simple/sup:simple: a horizontal bracket base takes the sup as an Overset.
        if format == "unicode" && m.contains_key("sup") && !m.contains_key("sub") {
            const BRACKETS: [&str; 8] = [
                "&#x23b5;", "&#x23b4;", "&#x23e1;", "&#x23dd;", "&#x23df;", "&#x23e0;", "&#x23dc;",
                "&#x23de;",
            ];
            let bracketed = base["class"] == "Math::Function::Overset"
                && base["fields"]["parameter_one"]["fields"]["value"]
                    .as_str()
                    .is_some_and(|v| BRACKETS.contains(&v));
            if bracketed || base["class"] == "Math::Function::Obrace" {
                let sup = tx(format, &m["sup"], depth + 1)?;
                if sup.len() == 1 {
                    return Ok(vec![node(
                        "Math::Function::Overset",
                        json!({"parameter_one":unicode::unfenced(sup.into_iter().next().unwrap()),"parameter_two":base}),
                    )]);
                }
            }
        }
        if format == "unicode" && m.contains_key("sub") && m.contains_key("sup") {
            let sub = tx(format, &m["sub"], depth + 1)?;
            let sup = tx(format, &m["sup"], depth + 1)?;
            return Ok(vec![unicode::sub_sup(base, sub, sup)]);
        }
        return if m.contains_key("sub") && m.contains_key("sup") {
            Ok(vec![node(
                "Math::Function::PowerBase",
                json!({"parameter_one":base,"parameter_two":unfence(one(tx(format, &m["sub"],depth+1)?)),"parameter_three":unfence(one(tx(format, &m["sup"],depth+1)?))}),
            )])
        } else {
            if format == "unicode" && m.contains_key("sub") && !m.contains_key("sup") {
                const BRACKETS: [&str; 8] = [
                    "&#x23b5;", "&#x23b4;", "&#x23e1;", "&#x23dd;", "&#x23df;", "&#x23e0;",
                    "&#x23dc;", "&#x23de;",
                ];
                let bracket_underset = base["class"] == "Math::Function::Underset"
                    && base["fields"]["parameter_one"]["fields"]["value"]
                        .as_str()
                        .is_some_and(|v| BRACKETS.contains(&v));
                let ubrace = base["class"] == "Math::Function::Ubrace"
                    && base["fields"]["parameter_one"]["class"] != "Math::Formula";
                if bracket_underset || ubrace {
                    let sub = unicode::unfenced(one(tx(format, &m["sub"], depth + 1)?));
                    return Ok(vec![node(
                        "Math::Function::Underset",
                        json!({"options":{},"parameter_one":sub,"parameter_two":base}),
                    )]);
                }
            }
            if format == "unicode" {
                return Ok(vec![if m.contains_key("sub") {
                    unicode::sub_only(base, tx(format, &m["sub"], depth + 1)?)
                } else {
                    unicode::sup_only(base, tx(format, &m["sup"], depth + 1)?)
                }]);
            }
            let (key, class) = if m.contains_key("sub") {
                ("sub", "Math::Function::Base")
            } else {
                ("sup", "Math::Function::Power")
            };
            Ok(vec![node(
                class,
                json!({"parameter_one":base,"parameter_two":unfence(one(tx(format, &m[key],depth+1)?))}),
            )])
        };
    }
    if let Some(selector) = m.get("ternary_functions").and_then(Value::as_str) {
        if m.keys().any(|key| {
            !["ternary_functions", "subscript", "supscript", "third_value"].contains(&key.as_str())
        }) {
            return Err(incomplete("unported n-ary capture fields"));
        }
        let class = match selector {
            "sum" => "Sum",
            "int" => "Int",
            "prod" => "Prod",
            "oint" => "Oint",
            _ => {
                return Err(incomplete(format!(
                    "unported source n-ary constructor {selector}"
                )))
            }
        };
        let argument = |key: &str| -> Result<Value, Value> {
            match m.get(key) {
                Some(value) => Ok(one(tx(format, value, depth + 1)?)),
                None => Ok(Value::Null),
            }
        };
        return Ok(vec![node(
            &format!("Math::Function::{class}"),
            json!({"parameter_one":argument("subscript")?,"parameter_two":argument("supscript")?,"parameter_three":argument("third_value")?}),
        )]);
    }
    if let Some(name @ ("lim" | "log" | "inf")) = m.get("binary").and_then(Value::as_str) {
        if m.keys()
            .any(|key| !["binary", "subscript", "supscript"].contains(&key.as_str()))
        {
            return Err(incomplete("unported logarithm/limit capture fields"));
        }
        // Source has no {binary, supscript} rule: \inf^n, and in LaTeX also \lim^n
        // and \log^n, stay unbuilt capture Hashes.
        if (name == "inf" || format == "latex")
            && m.contains_key("supscript")
            && !m.contains_key("subscript")
        {
            return Err(incomplete("unported source infimum superscript-only shape"));
        }
        let operand = |key: &str| -> Result<Value, Value> {
            match m.get(key) {
                Some(value) => Ok(one(tx(format, value, depth + 1)?)),
                None => Ok(Value::Null),
            }
        };
        return Ok(vec![node(
            match name {
                "lim" => "Math::Function::Lim",
                "inf" => "Math::Function::Inf",
                _ => "Math::Function::Log",
            },
            json!({"parameter_one":operand("subscript")?,"parameter_two":operand("supscript")?}),
        )]);
    }
    if m.contains_key("supscript") || m.contains_key("subscript") {
        let mut rest = m.clone();
        let sub = rest.remove("subscript");
        let sup = rest.remove("supscript");
        let base = one(tx(format, &Value::Object(rest), depth + 1)?);
        return match (sub, sup) {
            (Some(a), Some(b)) => Ok(vec![node(
                "Math::Function::PowerBase",
                json!({"parameter_one":base,"parameter_two":one(tx(format, &a,depth+1)?),"parameter_three":one(tx(format, &b,depth+1)?)}),
            )]),
            (Some(a), None) => Ok(vec![node(
                "Math::Function::Base",
                json!({"parameter_one":base,"parameter_two":one(tx(format, &a,depth+1)?)}),
            )]),
            (None, Some(a)) => Ok(vec![node(
                "Math::Function::Power",
                json!({"parameter_one":base,"parameter_two":one(tx(format, &a,depth+1)?)}),
            )]),
            _ => unreachable!(),
        };
    }
    if m.len() == 2 && m.contains_key("fonts") && m.contains_key("intermediate_exp") {
        let font = m["fonts"]
            .as_str()
            .ok_or_else(|| incomplete("non-text font selector"))?;
        let class = match font {
            "mathbb" => "DoubleStruck",
            "mathbf" => "Bold",
            "textrm" | "mathrm" => "Normal",
            "mathcal" => "Script",
            "mathfrak" => "Fraktur",
            "mathsf" => "SansSerif",
            "mathtt" => "Monospace",
            "mathit" => "Italic",
            // The stage fonts the mapper resolves through the closest style;
            // an unknown name stays the generic FontStyle (parameter_two
            // carries it), as the mapper's fallback does.
            "texttt" => "Monospace",
            "textsf" => "SansSerif",
            "textnormal" | "textmd" | "textup" => "Normal",
            "textsl" | "it" | "sl" => "Italic",
            "textsc" | "sc" | "mathscr" => "Script",
            "mathnormal" => "Italic",
            "boldsymbol" | "bm" => "BoldItalic",
            "emph" => "Italic",
            "mathsfit" => "SansSerifItalic",
            "tt" => "Monospace",
            "sf" => "SansSerif",
            _ => {
                return Ok(vec![node(
                    "Math::Function::FontStyle",
                    json!({"parameter_one":one(tx(format, &m["intermediate_exp"],depth+1)?),"parameter_two":font}),
                )]);
            }
        };
        return Ok(vec![node(
            &format!("Math::Function::FontStyle::{class}"),
            json!({"parameter_one":one(tx(format, &m["intermediate_exp"],depth+1)?),"parameter_two":font}),
        )]);
    }
    if m.contains_key("numerator") && m.contains_key("denominator") {
        if m.keys()
            .any(|key| !["numerator", "denominator"].contains(&key.as_str()))
        {
            return Err(incomplete("unported additional source capture fields"));
        }
        return Ok(vec![node(
            "Math::Function::Frac",
            json!({"parameter_one":unfence(one(tx(format, &m["numerator"],depth+1)?)),"parameter_two":unfence(one(tx(format, &m["denominator"],depth+1)?))}),
        )]);
    }
    if let Some(name) = m.get("binary").and_then(Value::as_str) {
        // \fcolorbox{border}{background}{body}: the background color is
        // matched uncaptured and the model's symbol capture picks it up; it
        // has no Plurimath model, so the port drops it like the mapper does.
        if m.keys()
            .any(|key| !["binary", "first_value", "second_value", "symbol"].contains(&key.as_str()))
        {
            return Err(incomplete("unported additional source capture fields"));
        }
        let class = match name {
            "frac" => "Frac",
            "dfrac" | "tfrac" | "genfrac" | "cfrac" => "Frac",
            "color" | "textcolor" | "colorbox" | "fcolorbox" => "Color",
            "mod" | "bmod" | "pmod" | "pod" => "Mod",
            "overset" => "Overset",
            "underset" => "Underset",
            "stackrel" => "Stackrel",
            "binom" | "dbinom" | "tbinom" => "Table",
            "blue" | "red" | "green" => "Color",
            _ => {
                return Err(incomplete(format!(
                    "unported source binary constructor {name}"
                )))
            }
        };
        // Source LaTeX binary constructors receive nil for an empty `{}` operand,
        // never an empty Formula (`\frac{}{x}` is Frac(nil, x)).
        let operand = |key: &str, missing: &str| -> Result<Value, Value> {
            let values = tx(
                format,
                m.get(key).ok_or_else(|| incomplete(missing))?,
                depth + 1,
            )?;
            Ok(if format == "latex" && values.is_empty() {
                Value::Null
            } else {
                one(values)
            })
        };
        // The colour shorthands: the colour is the command name and the
        // body the ONLY argument (no second_value in the capture).
        if matches!(name, "blue" | "red" | "green") {
            let body = one(tx(
                format,
                m.get("first_value")
                    .ok_or_else(|| incomplete("missing colour-shorthand body"))?,
                depth + 1,
            )?);
            return Ok(vec![node(
                "Math::Function::Color",
                json!({"parameter_one":node("Math::Function::Text",json!({"value":name})),"parameter_two":body}),
            )]);
        }
        // Source SINGLE `binary` builder: a bare `\mod` (its `{}` group is an
        // empty sibling) is Mod.new with both operands nil.
        if format == "latex" && name == "mod" && m.len() == 1 {
            return Ok(vec![node(
                "Math::Function::Mod",
                json!({"parameter_one":null,"parameter_two":null}),
            )]);
        }
        let first = operand("first_value", "missing first binary operand")?;
        // `\color{}` captures its colour as an empty symbol list that no source
        // rule builds, so the source model keeps an unbuilt capture Hash (the
        // round-2 grammar delivers the emptiness as an empty-string symbol).
        if name == "color"
            && (first.is_null()
                || (first["class"] == "Math::Symbols::Symbol" && first["fields"]["value"] == ""))
        {
            return Err(incomplete("unported source empty colour capture"));
        }
        let second = operand("second_value", "missing second binary operand")?;
        // \binom and its display variants build the two-row curly Table the
        // Ruby mapper's binary_function builds.
        if class == "Table" {
            let row = |v: Value| {
                node(
                    "Math::Function::Tr",
                    json!({"parameter_one":[node("Math::Function::Td",json!({"parameter_one":[v],"parameter_two":null}))]}),
                )
            };
            return Ok(vec![node(
                "Math::Function::Table",
                json!({
                    "parameter_one":[row(first), row(second)],
                    "parameter_two":node("Math::Symbols::Paren::Lcurly",json!({"value":null})),
                    "parameter_three":node("Math::Symbols::Paren::Rcurly",json!({"value":null})),
                }),
            )]);
        }
        let mut fields = json!({"parameter_one":first,"parameter_two":second});
        if name == "underset" {
            fields["options"] = json!({});
        }
        return Ok(vec![node(&format!("Math::Function::{class}"), fields)]);
    }
    if m.contains_key("sqrt") {
        if m.keys()
            .any(|key| !["sqrt", "intermediate_exp"].contains(&key.as_str()))
        {
            return Err(incomplete("unported additional source capture fields"));
        }
        let values = tx(
            format,
            m.get("intermediate_exp")
                .ok_or_else(|| incomplete("missing sqrt operand"))?,
            depth + 1,
        )?;
        let operand = if format == "latex" && values.is_empty() {
            Value::Null
        } else {
            one(values)
        };
        return Ok(vec![unary("sqrt", operand)?]);
    }
    if m.contains_key("root_symbol") {
        if m.keys()
            .any(|key| !["root_symbol", "first_value"].contains(&key.as_str()))
        {
            return Err(incomplete("unported additional source capture fields"));
        }
        // Source unicode rules.rb 1119: cube and fourth roots build Root with
        // a Number index; every other radical symbol (including \sqrt) is Sqrt.
        let index = match m["root_symbol"].as_str() {
            Some("&#x221b;" | "\\cbrt" | "∛") if format == "unicode" => Some("3"),
            Some("&#x221c;" | "\\qdrt" | "∜") if format == "unicode" => Some("4"),
            Some("&#x221a;" | "√") => None,
            Some("\\sqrt") if format == "unicode" => None,
            _ => return Err(incomplete("unported indexed Unicode radical")),
        };
        let operand = one(tx(
            format,
            m.get("first_value")
                .ok_or_else(|| incomplete("missing radical operand"))?,
            depth + 1,
        )?);
        // Source unicode rules.rb 1119-1136 unwrap a round-paren operand.
        let operand = if format == "unicode" {
            unicode::unfenced(operand)
        } else {
            operand
        };
        if let Some(index) = index {
            return Ok(vec![node(
                "Math::Function::Root",
                json!({"parameter_one":number(index),"parameter_two":operand}),
            )]);
        }
        return Ok(vec![unary("sqrt", operand)?]);
    }
    // The bare over shape {a \over b} (a table cell or a group since the
    // round-2 vocabulary): the mapper's {dividend: t, divisor: t} -> Over.
    if m.contains_key("dividend")
        && m.contains_key("divisor")
        && m.keys()
            .all(|k| ["dividend", "divisor", "expression"].contains(&k.as_str()))
    {
        return Ok(vec![node(
            "Math::Function::Over",
            json!({
                "parameter_one": formula(tx(format, &m["dividend"], depth + 1)?),
                "parameter_two": formula(tx(format, &m["divisor"], depth + 1)?),
            }),
        )]);
    }
    // A constructor with side scripts and no operand ({\sin_2^2},
    // {\lim_2^2}): the mapper's unary_functions/binary_functions script
    // shapes build PowerBase/Power/Base around the bare constructor, the
    // trailing expression riding beside it.
    for selector in ["unary_functions", "binary_functions"] {
        if m.get(selector)
            .is_some_and(|v| v.is_string() || (selector == "binary_functions" && v.is_object()))
            && !m.contains_key("first_value")
            && m.keys().all(|k| {
                [selector, "subscript", "supscript", "expression", "expr"].contains(&k.as_str())
            })
        {
            let base = if selector == "unary_functions" {
                let name = m[selector]
                    .as_str()
                    .ok_or_else(|| incomplete("non-text script selector"))?;
                unary(name, Value::Null)?
            } else if let Some(text) = m[selector].as_str() {
                one(tx(format, &json!({selector: text}), depth + 1)?)
            } else {
                // The constructor already built inside the capture map.
                one(tx(format, &m[selector], depth + 1)?)
            };
            let sub = m
                .get("subscript")
                .map(|v| tx(format, v, depth + 1))
                .transpose()?;
            let sup = m
                .get("supscript")
                .map(|v| tx(format, v, depth + 1))
                .transpose()?;
            let scripted = match (sub, sup) {
                (Some(b), Some(p)) => node(
                    "Math::Function::PowerBase",
                    json!({"parameter_one": base, "parameter_two": one(b), "parameter_three": one(p)}),
                ),
                (Some(b), None) => node(
                    "Math::Function::Base",
                    json!({"parameter_one": base, "parameter_two": one(b)}),
                ),
                (None, Some(p)) => node(
                    "Math::Function::Power",
                    json!({"parameter_one": base, "parameter_two": one(p)}),
                ),
                (None, None) => base,
            };
            let mut out = vec![scripted];
            if let Some(expr) = m.get("expression").or_else(|| m.get("expr")) {
                out.extend(tx(format, expr, depth + 1)?);
            }
            return Ok(out);
        }
    }
    if m.get("underover").is_some_and(Value::is_string)
        || m.get("unary").is_some_and(Value::is_string)
        || m.get("unary_functions").is_some_and(Value::is_string)
    {
        if m.len() == 1 {
            let name = m
                .get("unary")
                .or_else(|| m.get("unary_functions"))
                .or_else(|| m.get("underover"))
                .and_then(Value::as_str)
                .ok_or_else(|| incomplete("non-text unary selector"))?;
            return Ok(vec![unary(name, Value::Null)?]);
        }
        if m.len() != 2 || !m.contains_key("first_value") {
            return Err(incomplete(format!(
                "unported additional unary capture fields {}",
                m.keys().cloned().collect::<Vec<_>>().join(",")
            )));
        }
        let name = m
            .get("unary")
            .or_else(|| m.get("unary_functions"))
            .or_else(|| m.get("underover"))
            .and_then(Value::as_str)
            .ok_or_else(|| incomplete("non-text unary selector"))?;
        return Ok(vec![unary(
            name,
            one(tx(
                format,
                m.get("first_value")
                    .ok_or_else(|| incomplete("missing unary operand"))?,
                depth + 1,
            )?),
        )?]);
    }
    if m.len() == 2 && m.contains_key("text") && m.contains_key("first_value") {
        let name = m["text"]
            .as_str()
            .ok_or_else(|| incomplete("non-text text command"))?;
        let body = if let Some(text) = m["first_value"].as_str() {
            text.to_string()
        } else if let Some(parts) = m["first_value"].as_array() {
            parts
                .iter()
                .map(|x| x.as_str().ok_or_else(|| incomplete("non-string text part")))
                .collect::<Result<Vec<_>, _>>()?
                .join("")
        } else {
            return Err(incomplete("unported text command payload"));
        };
        return match name {
            "text" => Ok(vec![node(
                "Math::Function::Text",
                json!({"lang":null,"parameter_one":body}),
            )]),
            "mbox" => Ok(vec![node(
                "Math::Function::Mbox",
                json!({"parameter_one":body}),
            )]),
            _ => Err(incomplete(format!(
                "unported source text constructor {name}"
            ))),
        };
    }
    if m.contains_key("left") {
        if !m.keys().all(|k| {
            [
                "left",
                "right",
                "left_paren",
                "right_paren",
                "expression",
                "dividend",
                "divisor",
            ]
            .contains(&k.as_str())
        }) {
            return Err(incomplete("unported left/right capture fields"));
        }
        let delimiter = |value: &Value| -> Result<Value, Value> {
            let text = value
                .as_str()
                .ok_or_else(|| incomplete("non-string left/right delimiter"))?;
            let mapped = match text {
                "\\backslash" => Some("&#x5c;"),
                "\\langle" => Some("&#x2329;"),
                "\\rangle" => Some("&#x232a;"),
                "\\lfloor" => Some("&#x230a;"),
                "\\rfloor" => Some("&#x230b;"),
                "\\lceil" => Some("&#x2308;"),
                "\\rceil" => Some("&#x2309;"),
                "\\lbrace" => Some("&#x7b;"),
                "\\rbrace" => Some("&#x7d;"),
                "\\lbrack" => Some("&#x5b;"),
                "\\rbrack" => Some("&#x5d;"),
                "\\Vert" | "\\|" => Some("&#x2016;"),
                "\\vert" => Some("&#x7c;"),
                "\\{" => Some("{"),
                "\\}" => Some("}"),
                "(" | ")" | "<" | ">" | "/" | "|" | "[" | "]" => Some(text),
                _ => None,
            };
            Ok(mapped.map_or(Value::Null, |x| json!(x)))
        };
        let left = node(
            "Math::Function::Left",
            json!({"parameter_one":if m.contains_key("left_paren"){delimiter(&m["left_paren"])?}else{Value::Null}}),
        );
        if m.len() == 2 && m.contains_key("left_paren") {
            return Ok(vec![left]);
        }
        if !m.contains_key("right") {
            return Err(incomplete("unported incomplete left/right shape"));
        }
        let right = node(
            "Math::Function::Right",
            json!({"parameter_one":if m.contains_key("right_paren"){delimiter(&m["right_paren"])?}else{Value::Null}}),
        );
        let mut items = vec![left];
        if m.contains_key("dividend") && m.contains_key("divisor") {
            items.push(node("Math::Function::Over",json!({"parameter_one":formula(tx(format,&m["dividend"],depth+1)?),"parameter_two":formula(tx(format,&m["divisor"],depth+1)?)})));
        } else if m.contains_key("expression") {
            items.push(one(tx(format, &m["expression"], depth + 1)?));
        }
        items.push(right);
        return Ok(vec![formula(items)]);
    }
    let open = m
        .get("left_paren")
        .or_else(|| m.get("open_paren"))
        .or_else(|| m.get("opener"));
    let close = m
        .get("right_paren")
        .or_else(|| m.get("close_paren"))
        .or_else(|| m.get("closer"));
    // Source unicode rules.rb 2565-2577 and 2708-2724: a prefixed close paren
    // ends the fence when no plain close is captured.
    let close_prefix = format == "unicode" && open.is_some() && close.is_none();
    let close = close.or_else(|| {
        m.get("paren_close_prefix")
            .filter(|x| close_prefix && x.is_string())
    });
    if let (Some(l), Some(r)) = (open, close) {
        let (mut open_mask, mut close_mask) = (None, None);
        // Source int_exp opener/closer wrap the paren capture in its own key.
        let wrapped = |x: &Value, key: &str| -> Option<Value> {
            x.as_object()
                .filter(|o| format == "unicode" && o.len() == 1)
                .and_then(|o| o.get(key).cloned())
        };
        let l = &wrapped(l, "open_paren").unwrap_or_else(|| l.clone());
        let r = &wrapped(r, "close_paren").unwrap_or_else(|| r.clone());
        if close_prefix && l.is_string() {
            close_mask = Some(None);
        }
        let left = if let Some(s) = l.as_str() {
            crate::symbols::symbol_for(s, format)
        } else if let Some(masked) = unicode::masked_paren(l)?.filter(|_| format == "unicode") {
            open_mask = Some(masked.size);
            masked.symbol
        } else {
            one(tx(format, l, depth + 1)?)
        };
        let right = if let Some(s) = r.as_str() {
            crate::symbols::symbol_for(s, format)
        } else if let Some(masked) = unicode::masked_paren(r)?.filter(|_| format == "unicode") {
            close_mask = Some(masked.size);
            masked.symbol
        } else {
            one(tx(format, r, depth + 1)?)
        };
        let mut rest = m.clone();
        for key in [
            "left_paren",
            "right_paren",
            "open_paren",
            "close_paren",
            "opener",
            "closer",
        ] {
            rest.remove(key);
        }
        if close_prefix {
            rest.remove("paren_close_prefix");
        }
        // Source unicode rules.rb 3350, 3811-3842 and 3843-3855: a script on the
        // fence makes a Power; a sub_exp body unfences it.
        let power = if format == "unicode" && rest.len() == 3 && rest.contains_key("exp") {
            let head = ["operator", "sub_exp", "unicode_symbols"]
                .into_iter()
                .find(|k| rest.contains_key(*k));
            match (head, rest.get("sup").cloned()) {
                (Some(head), Some(sup)) => {
                    rest.remove("sup");
                    Some((head == "sub_exp", sup))
                }
                _ => None,
            }
        } else {
            None
        };
        // Source unicode rules.rb 3159-3194: an n-ary operand tail follows the fence.
        let tail = if format == "unicode"
            && rest.len() == 2
            && rest.contains_key("factor")
            && rest.contains_key("naryand_recursion")
        {
            rest.remove("naryand_recursion")
        } else {
            None
        };
        let bar_factor = format == "unicode"
            && (l.as_str() == Some("|") || r.as_str() == Some("|"))
            && rest.len() == 1
            && rest.contains_key("factor");
        // Source unicode rules.rb 2042-2050: a bare open/close pair builds an
        // empty Fenced body.
        let body = if rest.is_empty() && format == "unicode" {
            Vec::new()
        } else if rest.len() == 1 && rest.contains_key("expression") {
            tx(format, &rest["expression"], depth + 1)?
        } else {
            tx(format, &Value::Object(rest), depth + 1)?
        };
        // Source unicode rules.rb 2659-2700: a single factor between bars loses
        // its own round parens.
        let body = if bar_factor {
            match <[Value; 1]>::try_from(body) {
                Ok([factor]) => vec![unicode::unfenced(factor)],
                Err(body) => body,
            }
        } else {
            body
        };
        let mut fence = fenced(left, body, right);
        for (mask, prefixed, sized) in [
            (open_mask, "open_prefixed", "open_paren"),
            (close_mask, "close_prefixed", "close_paren"),
        ] {
            if let Some(size) = mask {
                fence["fields"]["options"][prefixed] = json!(true);
                if let Some(size) = size {
                    fence["fields"]["options"][sized] = json!({"minsize":size,"maxsize":size});
                }
            }
        }
        if let Some((unfence_sup, sup)) = power {
            let sup = one(tx(format, &sup, depth + 1)?);
            let sup = if unfence_sup {
                unicode::unfenced(sup)
            } else {
                sup
            };
            fence = node(
                "Math::Function::Power",
                json!({"parameter_one":fence,"parameter_two":sup}),
            );
        }
        let mut out = vec![fence];
        if let Some(tail) = tail {
            out.extend(tx(format, &tail, depth + 1)?);
        }
        return Ok(out);
    }
    if m.len() == 1 {
        let (key, x) = m.iter().next().unwrap();
        if key == "ternary" {
            let class = match x.as_str() {
                Some("sum") => "Sum",
                Some("int") => "Int",
                Some("prod") => "Prod",
                Some("oint") => "Oint",
                _ => return Err(incomplete("unported source bare n-ary constructor")),
            };
            return Ok(vec![node(
                &format!("Math::Function::{class}"),
                json!({"parameter_one":null,"parameter_two":null,"parameter_three":null}),
            )]);
        }
        if key == "three_per_em_space" {
            return Ok(vec![node(
                "Math::Symbols::ThreePerEmSpace",
                json!({"value":null}),
            )]);
        }
        if key == "number" {
            return x
                .as_str()
                .map(|s| vec![number(&latex::number_text(s))])
                .ok_or_else(|| incomplete("non-text number capture"));
        }
        if [
            "symbol",
            "symbols",
            "ordinary_symbols",
            "alphanumeric",
            "operant",
            "operator",
            "lparen",
            "rparen",
            "open_paren",
            "close_paren",
            "unicode_symbols",
            "binary_symbols",
            "relational_symbols",
            "combined_symbols",
        ]
        .contains(&key.as_str())
        {
            // Ruby `rule(ldots: simple(:ldots)) { ldots }` reduces the
            // nested capture to its "..." text before the symbol rule; a
            // repetition capture (\operatorname{Gam-ma}) arrives as an
            // array of same-line slices, joined like the parts of a text.
            let text = x
                .as_str()
                .or_else(|| x.get("ldots").and_then(|v| v.as_str()))
                .map(str::to_string)
                .or_else(|| {
                    x.as_array().and_then(|parts| {
                        parts
                            .iter()
                            .map(|p| p.as_str())
                            .collect::<Option<Vec<_>>>()
                            .map(|joined| joined.concat())
                    })
                })
                .ok_or_else(|| incomplete("non-text symbol capture"))?;
            return Ok(vec![crate::symbols::symbol_for(&text, format)]);
        }
        if key == "text" || key == "space" {
            let s = if key == "space" {
                " "
            } else {
                x.as_str()
                    .ok_or_else(|| incomplete("non-text text capture"))?
            };
            return Ok(vec![node(
                "Math::Function::Text",
                json!({"lang":null,"parameter_one":s}),
            )]);
        }
        if ["hex_number", "binary_number", "octal_number"].contains(&key.as_str()) {
            let base = if key == "hex_number" {
                16
            } else if key == "binary_number" {
                2
            } else {
                8
            };
            let mut value = number(
                x.as_str()
                    .ok_or_else(|| incomplete("non-text based number"))?,
            );
            value["fields"]["base"] = json!(base);
            return Ok(vec![value]);
        }
        if key == "expression" {
            let values = tx(format, x, depth + 1)?;
            return if values.len() > 1 {
                Ok(vec![formula(values)])
            } else {
                Ok(values)
            };
        }
        if [
            "expression",
            "expr",
            "sequence",
            "power",
            "binary",
            "unary",
            "unary_functions",
            "intermediate_exp",
            "factor",
            "digit",
            "atom",
            "frac",
            "root",
            "sup_exp",
            "sub_exp",
            "subsup_exp",
            "decimal_number",
            "power_base",
            "over",
            "limits",
            "table_data",
            "intermediate_exp",
            "base",
            "left_right",
            "under_over",
            "ternary_class",
            "ternary",
            "unary_subsup",
            "sup_script",
            "sub_script",
            "int_exp",
            "operand",
            "first_value",
        ]
        .contains(&key.as_str())
        {
            return tx(format, x, depth + 1);
        }
    }
    if m.contains_key("sequence") && m.contains_key("expression") && m.len() == 2 {
        let sequence = tx(format, &m["sequence"], depth + 1)?;
        let expression = tx(format, &m["expression"], depth + 1)?;
        if format == "latex" {
            return Ok(latex::nary(sequence, expression));
        }
        let mut out = sequence;
        out.extend(expression);
        return Ok(out);
    }
    if m.contains_key("factor") && m.contains_key("operand") && m.len() == 2 {
        let mut out = tx(format, &m["factor"], depth + 1)?;
        out.extend(tx(format, &m["operand"], depth + 1)?);
        return Ok(out);
    }
    if m.contains_key("binary_symbols") && m.contains_key("expr") && m.len() == 2 {
        let mut out = tx(
            format,
            &json!({"binary_symbols":m["binary_symbols"]}),
            depth + 1,
        )?;
        out.extend(tx(format, &m["expr"], depth + 1)?);
        return Ok(out);
    }
    if m.contains_key("factor") && m.contains_key("expr") && m.len() == 2 {
        let mut out = tx(format, &m["factor"], depth + 1)?;
        out.extend(tx(format, &m["expr"], depth + 1)?);
        return Ok(out);
    }
    if m.contains_key("operator") && m.contains_key("expr") && m.len() == 2 {
        let mut out = tx(format, &json!({"operator":m["operator"]}), depth + 1)?;
        out.extend(tx(format, &m["expr"], depth + 1)?);
        return Ok(out);
    }
    Err(incomplete(format!(
        "unported promised text capture keys {}",
        m.keys().cloned().collect::<Vec<_>>().join(",")
    )))
}
fn label(input: &str) -> Option<String> {
    // Source preprocess.rb masks '#' inside a greedy same-line colour span before split.
    let mut protected = vec![false; input.len()];
    let mut offset = 0;
    for line in input.split_inclusive('\n') {
        if let (Some(a), Some(b)) = (line.find("✎("), line.rfind(')')) {
            if b > a && line[a..=b].contains('#') {
                for mark in protected.iter_mut().take(offset + b + 1).skip(offset + a) {
                    *mark = true
                }
            }
        }
        offset += line.len();
    }
    let mut pieces = Vec::new();
    let mut begin = 0;
    for (i, c) in input.char_indices() {
        if c == '#' && !protected[i] {
            pieces.push(&input[begin..i]);
            begin = i + 1
        }
    }
    pieces.push(&input[begin..]);
    while pieces.last() == Some(&"") {
        pieces.pop();
    }
    if pieces.len() > 1 {
        pieces.last().map(|s| s.to_string())
    } else {
        None
    }
}
pub fn parse(input: &str, format: &str, options: &Value) -> Result<Value, Value> {
    // Source Math.parse validates options first; the locale selects the grammar decimal.
    let options = crate::parse_options::normalize(format, Some(options).filter(|o| !o.is_null()))?;
    let decimal = crate::parse_options::decimal(&options);
    if format == "latex" && latex::undecodable_reference(input) {
        return Err(
            json!({"code":"PARSE_ERROR","message":"undecodable numeric character reference"}),
        );
    }
    let raw=match format{
        "latex"=>LATEX.with(|cell|{let mut cell=cell.borrow_mut();if cell.is_none(){*cell=Some(latexmath::Parser::new().map_err(|e|error("FORMAT_BACKEND_INITIALIZATION",e))?)}let parsed=cell.as_ref().unwrap().parse_legacy_with_decimal(input, decimal).map_err(|e|json!({"code":"PARSE_ERROR","message":e.to_string(),"byte_offset":e.byte_offset(),"offset_policy":"caller_utf8_bytes_when_reported"}))?;untag(&parsed.canonical())}),
        "unicode"=>UNICODE.with(|cell|{let mut cell=cell.borrow_mut();if cell.is_none(){*cell=Some(umath::Parser::new().map_err(|e|error("FORMAT_BACKEND_INITIALIZATION",e))?)}let parsed=cell.as_ref().unwrap().parse_legacy_with_decimal(input, decimal).map_err(|e|json!({"code":"PARSE_ERROR","message":e.to_string(),"byte_offset":e.byte_offset(),"offset_policy":"preprocessed_utf8_bytes_when_reported"}))?;untag(&parsed.canonical())}),
        _=>Err(incomplete(format!("unported text input format {format}"))),
    }?;
    let mut values = tx(format, &raw, 0)?;
    if format == "unicode" {
        if let Some(id) = label(input) {
            let value = one(values);
            values = vec![node(
                "Math::Function::Mlabeledtr",
                json!({"parameter_one":value,"parameter_two":node("Math::Function::Text",json!({"lang":null,"parameter_one":id}))}),
            )]
        }
    }
    values.iter_mut().for_each(latex::validate_left_right);
    let mut result = formula(values);
    result["fields"]["input_string"] = json!(input);
    Ok(result)
}
