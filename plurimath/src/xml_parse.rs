//! XML-to-common-model conversion over the accepted Moxml document parser.
//! Constructor and token tables come from the source MathML/OMML translators.
use crate::model::{formula, node, number};
use moxml::document::{
    AttributeWhitespace, ContentRow, ElementRow, ParserPolicy, ReferenceDecodingOptions,
    ReferenceEngine, TextReferenceRecovery,
};
use serde_json::{json, Map, Value};
use std::sync::OnceLock;
#[path = "xml_parse/entity_wrapper.rs"]
mod entity_wrapper;

/// Generated XML stage models, separate from the common Plurimath wire.
#[cfg(feature = "xml-stages")]
pub mod stage;

const MATHML: &str = "http://www.w3.org/1998/Math/MathML";
const OMML: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";
const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

/// The MathML element names the mml V4 model maps as children of its generic
/// presentation classes (`Mml::V4::CommonElements`, shared by `Math`,
/// `Mrow`, `Mtd`, ...). The Ruby reader drops any element not in its model's
/// mapping — with its whole subtree — at parse time (mml 2.4.24).
const MATHML_ELEMENTS: &[&str] = &[
    "a",
    "abs",
    "and",
    "annotation",
    "annotation-xml",
    "apply",
    "approx",
    "arccos",
    "arccosh",
    "arccot",
    "arccoth",
    "arccsc",
    "arccsch",
    "arcsec",
    "arcsech",
    "arcsin",
    "arcsinh",
    "arctan",
    "arctanh",
    "arg",
    "bind",
    "bvar",
    "card",
    "cartesianproduct",
    "cbytes",
    "ceiling",
    "cerror",
    "ci",
    "cn",
    "codomain",
    "complexes",
    "compose",
    "condition",
    "conjugate",
    "cos",
    "cosh",
    "cot",
    "coth",
    "cs",
    "csc",
    "csch",
    "csymbol",
    "curl",
    "declare",
    "degree",
    "determinant",
    "diff",
    "divergence",
    "divide",
    "domain",
    "domainofapplication",
    "emptyset",
    "eq",
    "equivalent",
    "eulergamma",
    "exists",
    "exp",
    "exponentiale",
    "factorial",
    "factorof",
    "false",
    "floor",
    "fn",
    "forall",
    "gcd",
    "geq",
    "grad",
    "gt",
    "ident",
    "image",
    "imaginary",
    "imaginaryi",
    "implies",
    "in",
    "infinity",
    "int",
    "integers",
    "intersect",
    "interval",
    "inverse",
    "lambda",
    "laplacian",
    "lcm",
    "leq",
    "limit",
    "list",
    "ln",
    "log",
    "logbase",
    "lowlimit",
    "lt",
    "maction",
    "maligngroup",
    "malignmark",
    "matrix",
    "matrixrow",
    "max",
    "mean",
    "median",
    "menclose",
    "merror",
    "mfenced",
    "mfrac",
    "mfraction",
    "mglyph",
    "mi",
    "min",
    "minus",
    "mlongdiv",
    "mmultiscripts",
    "mn",
    "mo",
    "mode",
    "moment",
    "momentabout",
    "mover",
    "mpadded",
    "mphantom",
    "mroot",
    "mrow",
    "ms",
    "mscarries",
    "mscarry",
    "msgroup",
    "msline",
    "mspace",
    "msqrt",
    "msrow",
    "mstack",
    "mstyle",
    "msub",
    "msubsup",
    "msup",
    "mtable",
    "mtext",
    "munder",
    "munderover",
    "naturalnumbers",
    "neq",
    "none",
    "not",
    "notanumber",
    "notin",
    "notprsubset",
    "notsubset",
    "or",
    "otherwise",
    "outerproduct",
    "partialdiff",
    "pi",
    "piece",
    "piecewise",
    "plus",
    "power",
    "primes",
    "product",
    "prsubset",
    "quotient",
    "rationals",
    "real",
    "reals",
    "reln",
    "rem",
    "root",
    "scalarproduct",
    "sdev",
    "sec",
    "sech",
    "selector",
    "semantics",
    "sep",
    "set",
    "setdiff",
    "share",
    "sin",
    "sinh",
    "subset",
    "sum",
    "tan",
    "tanh",
    "tendsto",
    "times",
    "transpose",
    "true",
    "union",
    "uplimit",
    "variance",
    "vector",
    "vectorproduct",
    "xor",
];

/// The child elements the mml V4 class for `parent` maps. Most presentation
/// classes map [`MATHML_ELEMENTS`]; the matrix classes, `mmultiscripts`, the
/// token elements and the leaf elements map narrower sets, and the document
/// root is always read as `Mml::V4::Math` whatever its tag.
fn mathml_child_mapped(parent: &str, child: &str) -> bool {
    match parent {
        "mtable" => matches!(child, "mtr" | "mlabeledtr"),
        "mtr" | "mlabeledtr" => child == "mtd",
        "mmultiscripts" => child == "mprescripts" || MATHML_ELEMENTS.binary_search(&child).is_ok(),
        "mi" | "mn" | "mo" | "mtext" => matches!(child, "malignmark" | "mglyph"),
        "maligngroup" | "malignmark" | "mglyph" | "mprescripts" | "msline" | "mspace" | "none" => {
            false
        }
        _ => MATHML_ELEMENTS.binary_search(&child).is_ok(),
    }
}

fn tables() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("xml_parse/source-tables.json"))
            .expect("source XML tables")
    })
}
// Lutaml's `Integer` cast, which the mml element models use for their integer
// attributes: an octal spelling, a decimal or exponential float truncated, or
// an `Integer(value, 10)` parse; anything else is nil.
fn mml_integer(text: &str) -> Option<i64> {
    if text.len() > 1
        && text.starts_with('0')
        && text[1..].chars().all(|c| c.is_ascii_digit() && c < '8')
    {
        return i64::from_str_radix(&text[1..], 8).ok();
    }
    let bytes = text.as_bytes();
    let mut i = 0;
    if bytes.first() == Some(&b'-') {
        i = 1;
    }
    let digits_start = i;
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    if i > digits_start {
        if bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit) {
            i += 1;
            while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
        }
        if matches!(bytes.get(i), Some(b'e' | b'E')) {
            let mut j = i + 1;
            if bytes.get(j) == Some(&b'-') {
                j += 1;
            }
            let exponent_start = j;
            while bytes.get(j).is_some_and(u8::is_ascii_digit) {
                j += 1;
            }
            if j > exponent_start {
                i = j;
            }
        }
        if i == bytes.len() {
            return text.parse::<f64>().ok().map(|value| value.trunc() as i64);
        }
    }
    text.trim().parse::<i64>().ok()
}
fn error(message: impl ToString) -> Value {
    json!({"code":"INCOMPLETE_XML_TRANSLATION","message":message.to_string(),"byte_offset":0,"offset_policy":"source-xml-parser-zero"})
}
fn function(name: &str, mut values: Vec<Value>) -> Value {
    let class = format!("Math::Function::{name}");
    let family = tables()["MATHML_FUNCTIONS"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r[0] == class)
        .and_then(|r| r[1].as_str())
        .unwrap_or("none");
    let arity = match family {
        "unary" => 1,
        "binary" => 2,
        "ternary" => 3,
        _ => values.len(),
    };
    values.resize(values.len().max(arity), Value::Null);
    let names = [
        "parameter_one",
        "parameter_two",
        "parameter_three",
        "parameter_four",
    ];
    let mut fields: Map<String, Value> = names
        .into_iter()
        .zip(values)
        .map(|(k, v)| (k.into(), v))
        .collect();
    if name == "Underset" {
        fields.insert("options".into(), json!({}));
    }
    node(&class, Value::Object(fields))
}
fn family(value: &Value) -> &str {
    tables()["MATHML_FUNCTIONS"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r[0] == value["class"])
        .and_then(|r| r[1].as_str())
        .unwrap_or("none")
}
fn contextual(value: &str, omml: bool) -> Result<Option<Value>, Value> {
    let decoded=entity_wrapper::decode_html(value).map_err(|message|json!({"code":"PARSE_ERROR","message":message,"byte_offset":0,"offset_policy":"source-xml-parser-zero"}))?;
    let encoded = entity(&decoded);
    let key = if omml {
        "OMML_CONTEXTUAL_ACCENT_FUNCTIONS"
    } else {
        "MATHML_CONTEXTUAL_ACCENT_FUNCTIONS"
    };
    tables()[key][encoded]
        .as_str()
        .map(|name| default_function(name, omml))
        .transpose()
}

fn text(value: &str) -> Value {
    node(
        "Math::Function::Text",
        json!({"parameter_one":value,"lang":null}),
    )
}
fn omml_text(value: &str) -> Value {
    node(
        "Math::Function::Text",
        json!({"parameter_one":value,"lang":"omml"}),
    )
}
fn kind(value: &Value) -> &str {
    value["class"]
        .as_str()
        .unwrap_or("")
        .rsplit("::")
        .next()
        .unwrap_or("")
}
fn wrap(mut values: Vec<Value>) -> Value {
    values.retain(|v| !v.is_null());
    match values.len() {
        0 => Value::Null,
        1 => values.pop().unwrap(),
        _ => formula(values),
    }
}
fn is_formula(value: &Value) -> bool {
    value["class"]
        .as_str()
        .is_some_and(|s| s.starts_with("Math::Formula"))
}
fn unwrap(value: Value) -> Value {
    if is_formula(&value) {
        if let Some(items) = value["fields"]["value"].as_array() {
            if items.len() == 1 {
                return items[0].clone();
            }
        }
    }
    value
}
fn entity(value: &str) -> String {
    let mut encoded = String::new();
    for c in value.chars() {
        if !(' '..='~').contains(&c) || "<>'\"&".contains(c) {
            encoded.push_str(&format!("&#x{:x};", c as u32));
        } else {
            encoded.push(c);
        }
    }
    encoded
}
fn default_function(name: &str, omml: bool) -> Result<Value, Value> {
    let row = tables()[if omml {
        "OMML_GET_CLASS"
    } else {
        "MATHML_GET_CLASS"
    }]
    .as_array()
    .unwrap()
    .iter()
    .find(|row| row[0] == name)
    .ok_or_else(|| error(format!("unported source function {name}")))?;
    let class = row[1]
        .as_str()
        .ok_or_else(|| error(format!("source function {name} has no model class")))?;
    let mut fields = Map::new();
    for pair in row[2].as_array().unwrap() {
        let value = match pair[1].as_str() {
            Some("[]") => json!([]),
            Some("{}") => json!({}),
            _ => pair[1].clone(),
        };
        fields.insert(pair[0].as_str().unwrap().into(), value);
    }
    Ok(node(class, Value::Object(fields)))
}
fn resolve(value: &str, omml: bool) -> Result<Value, Value> {
    let encoded = entity(value);
    let mapped = tables()[if omml {
        "OMML_UNICODE_SYMBOLS"
    } else {
        "MATHML_UNICODE_SYMBOLS"
    }][encoded.trim()]
    .as_str();
    let names = tables()[if omml {
        "OMML_CLASSES"
    } else {
        "MATHML_CLASSES"
    }]
    .as_array()
    .unwrap();
    let name = mapped
        .filter(|name| names.iter().any(|v| v == name))
        .or_else(|| {
            tables()[if omml {
                "OMML_NAMED_FUNCTION_WORDS"
            } else {
                "MATHML_NAMED_FUNCTION_WORDS"
            }]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == value.trim())
            .then_some(value.trim())
        });
    if let Some(name) = name {
        return default_function(name, omml);
    }
    let key = if omml {
        "OMML_SYMBOL_CLASS_INPUT"
    } else {
        "MATHML_SYMBOL_CLASS_INPUT"
    };
    if let Some(id) = tables()[key][encoded.trim()].as_str() {
        return Ok(node(&format!("Math::Symbols::{id}"), json!({"value":null})));
    }
    Ok(node("Math::Symbols::Symbol", json!({"value":encoded})))
}
fn font(value: Value, variant: &str) -> Value {
    if let Some(class) = tables()["MATHML_FONT_STYLES"][variant].as_str() {
        node(
            class,
            json!({"parameter_one":value,"parameter_two":variant}),
        )
    } else {
        value
    }
}
fn symbol_id(value: &Value) -> &str {
    value["class"]
        .as_str()
        .unwrap_or("")
        .strip_prefix("Math::Symbols::")
        .unwrap_or("")
}
fn is_paren(value: &Value) -> bool {
    !tables()["MATHML_PAREN_SYMBOLS"][symbol_id(value)].is_null()
}
fn nary_symbol(value: &Value) -> bool {
    tables()["MATHML_NARY_SYMBOL_IDS"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == symbol_id(value))
}
fn all_parameters_empty(value: &Value) -> bool {
    ["parameter_one", "parameter_two", "parameter_three"]
        .iter()
        .all(|key| value["fields"][*key].is_null())
}
fn with_nary(symbol: Value, sub: Value, sup: Value, body: Value, style: &str) -> Value {
    let mut result = function("Nary", vec![symbol, sub, sup, body]);
    result["fields"]["options"] = json!({"type":style});
    result
}
fn nary_pair(values: Vec<Value>) -> Vec<Value> {
    if values.len() != 2 {
        return values;
    }
    let first = &values[0];
    let fields = &first["fields"];
    let body = values[1].clone();
    let nary = match kind(first) {
        "PowerBase" if nary_symbol(&fields["parameter_one"]) => Some(with_nary(
            fields["parameter_one"].clone(),
            fields["parameter_two"].clone(),
            fields["parameter_three"].clone(),
            body,
            "subSup",
        )),
        "Power" if nary_symbol(&fields["parameter_one"]) => Some(with_nary(
            fields["parameter_one"].clone(),
            Value::Null,
            fields["parameter_two"].clone(),
            body,
            "subSup",
        )),
        "Overset" if nary_symbol(&fields["parameter_two"]) => Some(with_nary(
            fields["parameter_two"].clone(),
            Value::Null,
            fields["parameter_one"].clone(),
            body,
            "undOvr",
        )),
        _ => None,
    };
    nary.map_or(values, |v| vec![v])
}
fn organize_row(mut values: Vec<Value>) -> Value {
    if values.len() > 1
        && kind(&values[0]) == "Underset"
        && nary_symbol(&values[0]["fields"]["parameter_two"])
    {
        let first = values.remove(0);
        return with_nary(
            first["fields"]["parameter_two"].clone(),
            first["fields"]["parameter_one"].clone(),
            Value::Null,
            wrap(values),
            "undOvr",
        );
    }

    values = nary_pair(values);
    let mut index = 0;
    while index < values.len() {
        if index + 1 < values.len() {
            if kind(&values[index]) == "Nary"
                && values[index]["fields"]["parameter_four"].is_null()
                && !matches!(
                    kind(&unwrap(values[index + 1].clone())),
                    "Base" | "PowerBase"
                )
            {
                let body = values.remove(index + 1);
                values[index]["fields"]["parameter_four"] = body;
                index += 1;
                continue;
            }
            if kind(&values[index + 1]) == "Mod" {
                let first = values.remove(index);
                let mut modulo = values.remove(index);
                let second = if index < values.len() {
                    values.remove(index)
                } else {
                    Value::Null
                };
                modulo["fields"]["parameter_one"] = unwrap(first);
                modulo["fields"]["parameter_two"] = unwrap(second);
                values.insert(index, modulo);
                index += 1;
                continue;
            }
            let class = values[index]["class"].as_str().unwrap_or("");
            let name = tables()["MATHML_FUNCTIONS"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r[0] == class)
                .and_then(|r| r[2].as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| kind(&values[index]).to_ascii_lowercase());
            let updatable = family(&values[index]) == "unary"
                && tables()["MATHML_UNARY_CLASSES"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|n| n == &name);
            if updatable {
                let next = values.remove(index + 1);
                values[index]["fields"]["parameter_one"] = unwrap(next);
            } else if family(&values[index]) == "ternary"
                && !all_parameters_empty(&values[index])
                && values[index]["fields"]["parameter_three"].is_null()
            {
                let next = values.remove(index + 1);
                values[index]["fields"]["parameter_three"] = next;
            }
        }
        index += 1;
    }
    if values.len() >= 2 && is_paren(&values[0]) && is_paren(values.last().unwrap()) {
        let open = values.remove(0);
        let close = values.pop().unwrap();
        if values.len() == 1 && kind(&values[0]) == "Table" {
            let mut table = values.remove(0);
            table["fields"]["open_paren"] = open;
            table["fields"]["close_paren"] = close;
            return table;
        }
        let mut result = function("Fenced", vec![open, json!(values), close]);
        result["fields"]["options"] = json!({});
        return result;
    }
    wrap(values)
}
fn math_text(value: &str) -> Result<Value, Value> {
    let decoded=entity_wrapper::decode_html(value).map_err(|message|json!({"code":"PARSE_ERROR","message":message,"byte_offset":0,"offset_policy":"source-xml-parser-zero"}))?;
    let mut encoded = entity(&decoded);
    for (code, name) in tables()["MATHML_UNICODE_SYMBOLS"].as_object().unwrap() {
        encoded = encoded.replace(
            &code.to_lowercase(),
            &format!("unicode[:{}]", name.as_str().unwrap()),
        );
    }
    Ok(text(&encoded))
}
fn omml_text_symbol(value: &str) -> Result<Value, Value> {
    let resolved = resolve(value, true)?;
    if resolved["class"]
        .as_str()
        .is_some_and(|name| name.starts_with("Math::Function::"))
    {
        return Ok(resolved);
    }
    let mut encoded = entity(value);
    for (reference, character) in [
        ("&#x26;", "&"),
        ("&#x3c;", "<"),
        ("&#x27;", "'"),
        ("&#xa0;", "\u{a0}"),
        ("&#x3e;", ">"),
        ("&#xa;", "\n"),
    ] {
        encoded = encoded.replace(reference, character);
    }
    let stripped =
        encoded.trim_matches(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}' | '\0'));
    Ok(
        if let Some(id) = tables()["OMML_SYMBOL_CLASS_INPUT"][stripped].as_str() {
            node(&format!("Math::Symbols::{id}"), json!({"value":null}))
        } else {
            node("Math::Symbols::Symbol", json!({"value":encoded}))
        },
    )
}
fn omml_font(value: Value, variant: &str) -> Value {
    let Some(class) = tables()["OMML_FONT_STYLES"][variant].as_str() else {
        return value;
    };
    let keyword = tables()["OMML_FONT_STYLES"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(_, v)| v.as_str() == Some(class))
        .map(|(k, _)| k.as_str())
        .unwrap();
    node(
        class,
        json!({"parameter_one":value,"parameter_two":keyword}),
    )
}
struct Xml {
    rows: Vec<ElementRow>,
}
impl Xml {
    fn row(&self, id: usize) -> &ElementRow {
        &self.rows[id]
    }
    fn ns(&self, id: usize) -> &str {
        self.row(id).name.namespace.as_deref().unwrap_or("")
    }
    fn name(&self, id: usize) -> &str {
        &self.row(id).name.local
    }
    // The presentation attributes a MathML element carries beyond what the
    // Ruby gem's conversion reads (logifos#314): the colour and background
    // attributes on any element (`mathcolor`/`mathbackground` and the
    // legacy `color`/`background` spellings), the CSS `style` declarations
    // MathJax honours (`color`, `background-color`, `font-size`,
    // `visibility`, `font-weight`, `font-style`), and `mathsize` where
    // MathJax applies it (the tokens, `mspace`, `mstyle` and `math`).
    // Each declaration maps to the model's presentation carriers: `Color`
    // for paint, the `FontStyle` class for a variant, and the
    // `Math::Formula::Styled` hint carrier (MathML attribute spellings) for
    // a size or hidden subtree, which has no dedicated class.
    fn presentation(&self, id: usize, value: Value) -> Value {
        if value.is_null() {
            return value;
        }
        // The table rows and cells and the stack rows are structural nodes
        // of the common model (Tr, Td, row groups): a styled wrapper around
        // one would break the table and stack shapes the model decodes, so
        // their presentation attributes stay unread.
        if matches!(
            self.name(id),
            "mtr" | "mlabeledtr" | "mtd" | "msrow" | "msgroup" | "mscarries" | "msline"
        ) {
            return value;
        }
        let name = self.name(id).to_owned();
        let (color, background, hints, variant) = self.presentation_layers(id, &name);
        let mut content = value;
        if let Some(color) = color {
            content = function("Color", vec![text(&color), content]);
        }
        if let Some(background) = background {
            let mut wrapped = function("Color", vec![text(&background), content]);
            wrapped["fields"]["options"] = json!({"backgroundcolor": true});
            content = wrapped;
        }
        if !hints.is_empty() {
            content = node(
                "Math::Formula::Styled",
                json!({"hints": Value::Object(hints), "value": [content]}),
            );
        }
        if let Some(variant) = variant {
            content = font(content, variant);
        }
        content
    }
    // The root `math` element's presentation attributes wrap its children
    // (the root stays the `Math::Formula` the model envelope requires).
    fn root_presentation(&self, id: usize, values: Vec<Value>) -> Vec<Value> {
        if values.is_empty() {
            return values;
        }
        let (color, background, mut hints, _) = self.presentation_layers(id, "math");
        if let Some(color) = color {
            hints.insert("mathcolor".into(), json!(color));
        }
        if let Some(background) = background {
            hints.insert("mathbackground".into(), json!(background));
        }
        if hints.is_empty() {
            return values;
        }
        vec![node(
            "Math::Formula::Styled",
            json!({"hints": Value::Object(hints), "value": values}),
        )]
    }
    // The layers one element's presentation attributes contribute: the
    // paint, the hint map and the token variant.
    fn presentation_layers(
        &self,
        id: usize,
        name: &str,
    ) -> (
        Option<String>,
        Option<String>,
        Map<String, Value>,
        Option<&'static str>,
    ) {
        let style = self.style_declarations(id);
        let get = |property: &str| -> Option<&str> {
            style
                .iter()
                .find(|(name, _)| name.as_str() == property)
                .map(|(_, value)| value.as_str())
        };
        // The attributes win over the style declarations; the legacy
        // `color`/`background` attribute spellings sit beside the core ones
        // as MathJax reads them.
        let attr = |name: &str| self.attr(id, name).filter(|value| !value.is_empty());
        let attr_color = attr("mathcolor").or_else(|| attr("color"));
        let attr_background = attr("mathbackground").or_else(|| attr("background"));
        // `mstyle`, the styled `mrow` and `mspace` already wrap the core
        // attributes they read (Ruby gem parity); only the attributes they
        // do not read wrap here.
        let color_applied = matches!(name, "mstyle" | "mrow") && attr("mathcolor").is_some();
        let color = attr_color
            .or_else(|| get("color"))
            .filter(|_| !color_applied)
            .map(str::to_owned);
        let background_applied = (matches!(name, "mstyle" | "mspace")
            || (name == "mrow" && self.styled_mrow(id)))
            && attr("mathbackground").is_some();
        let background = attr_background
            .or_else(|| get("background-color"))
            .filter(|_| !background_applied)
            .map(str::to_owned);
        let mut hints = Map::new();
        // `mathsize` scales a token, `mspace`, `mstyle` or `math`; MathJax
        // leaves it unread on the other elements, and the CSS `font-size`
        // declaration stands in where the attribute is absent.
        if matches!(
            name,
            "math" | "mstyle" | "mi" | "mn" | "mo" | "mtext" | "ms" | "mspace"
        ) {
            if let Some(size) = attr("mathsize").or_else(|| get("font-size")) {
                hints.insert("mathsize".into(), json!(size));
            }
        }
        if get("visibility").is_some_and(|value| value.eq_ignore_ascii_case("hidden")) {
            hints.insert("visibility".into(), json!("hidden"));
        }
        let variant = if matches!(name, "mi" | "mn" | "mo" | "mtext" | "ms")
            && attr("mathvariant").is_none()
        {
            self.style_variant(id, name, &style)
        } else {
            None
        };
        (color, background, hints, variant)
    }
    // The CSS declarations of the element's `style` attribute, in source
    // order, the first declaration of a property winning; a trailing
    // `!important` is stripped as CSS reads it.
    fn style_declarations(&self, id: usize) -> Vec<(String, String)> {
        let Some(style) = self.attr(id, "style") else {
            return Vec::new();
        };
        let mut declarations: Vec<(String, String)> = Vec::new();
        for part in style.split(';') {
            let Some((property, value)) = part.split_once(':') else {
                continue;
            };
            let property = property.trim().to_ascii_lowercase();
            let mut value = value.trim();
            let important = value.len().saturating_sub("!important".len());
            if value.len() >= "!important".len()
                && value.is_char_boundary(important)
                && value[important..].eq_ignore_ascii_case("!important")
            {
                value = value[..important].trim_end();
            }
            if property.is_empty()
                || value.is_empty()
                || declarations.iter().any(|(name, _)| *name == property)
            {
                continue;
            }
            declarations.push((property, value.to_owned()));
        }
        declarations
    }
    // MathJax's `getVariant` for a token whose `mathvariant` attribute is
    // unset: the token's default variant (italic for a single-character
    // `<mi>`, normal otherwise) transformed by the CSS `font-weight` and
    // `font-style` declarations.
    fn style_variant(
        &self,
        id: usize,
        name: &str,
        style: &[(String, String)],
    ) -> Option<&'static str> {
        let get = |property: &str| -> Option<&str> {
            style
                .iter()
                .find(|(name, _)| name.as_str() == property)
                .map(|(_, value)| value.as_str())
        };
        let weight = get("font-weight");
        let slant = get("font-style");
        if weight.is_none() && slant.is_none() {
            return None;
        }
        let base = if name == "mi" && self.direct_text(id).trim().chars().count() == 1 {
            "italic"
        } else {
            "normal"
        };
        let mut variant = base;
        if let Some(weight) = weight {
            let bold = weight.eq_ignore_ascii_case("bold")
                || weight.parse::<f64>().is_ok_and(|weight| weight > 600.0);
            variant = match (bold, variant) {
                (true, "normal") => "bold",
                (true, "italic") => "bold-italic",
                (true, "fraktur") => "bold-fraktur",
                (true, "script") => "bold-script",
                (true, "sans-serif") => "bold-sans-serif",
                (true, "sans-serif-italic") => "sans-serif-bold-italic",
                (false, "bold") => "normal",
                (false, "bold-italic") => "italic",
                (false, "bold-fraktur") => "fraktur",
                (false, "bold-script") => "script",
                (false, "bold-sans-serif") => "sans-serif",
                (false, "sans-serif-bold-italic") => "sans-serif-italic",
                _ => variant,
            };
        }
        if let Some(slant) = slant {
            let italic = slant.eq_ignore_ascii_case("italic");
            variant = match (italic, variant) {
                (true, "normal") => "italic",
                (true, "bold") => "bold-italic",
                (true, "sans-serif") => "sans-serif-italic",
                (true, "bold-sans-serif") => "sans-serif-bold-italic",
                (false, "italic") => "normal",
                (false, "bold-italic") => "bold",
                (false, "sans-serif-italic") => "sans-serif",
                (false, "sans-serif-bold-italic") => "bold-sans-serif",
                _ => variant,
            };
        }
        (variant != base).then_some(variant)
    }
    // An mrow carrying mathcolor/mathvariant is what plurimath#477 emits in
    // place of <mstyle>; read it back the same way.
    fn styled_mrow(&self, id: usize) -> bool {
        ["mathcolor", "mathvariant"]
            .iter()
            .any(|a| self.attr(id, a).is_some_and(|v| !v.is_empty()))
    }
    // MathML <mstyle>, and the styled <mrow> plurimath#477 emits instead.
    fn mstyle(&self, id: usize, values: Vec<Value>) -> Value {
        let color = self.attr(id, "mathcolor").filter(|s| !s.is_empty());
        let background = self.attr(id, "mathbackground").filter(|s| !s.is_empty());
        let variant = self.attr(id, "mathvariant").unwrap_or("");
        let content = wrap(values.clone());
        let content = if let Some(color) = color {
            function("Color", vec![text(color), content])
        } else {
            content
        };
        let content = if let Some(background) = background {
            let mut background = function("Color", vec![text(background), content]);
            background["fields"]["options"] = json!({"backgroundcolor": true});
            background
        } else {
            content
        };
        if tables()["MATHML_FONT_STYLES"][variant].is_string() {
            font(content, variant)
        } else if color.is_some() || background.is_some() {
            content
        } else {
            node(
                "Math::Formula::Mstyle",
                json!({"value":values,"left_right_wrapper":true,"displaystyle":self.attr(id,"displaystyle")!=Some("false")}),
            )
        }
    }
    fn attr(&self, id: usize, name: &str) -> Option<&str> {
        let element = self.ns(id);
        let namespace = if element == OMML || element == WORD {
            element
        } else {
            ""
        };
        self.row(id)
            .attributes
            .iter()
            .find(|a| {
                a.name.local == name && a.name.namespace.as_deref().unwrap_or("") == namespace
            })
            .map(|a| a.value.as_str())
    }
    // An authored integer geometry attribute; the mml model yields nil for a
    // value that is not an integer, so a malformed spelling is dropped.
    fn int_attr(&self, id: usize, name: &str) -> Option<i64> {
        self.attr(id, name).and_then(mml_integer)
    }
    fn int_options(&self, id: usize, keys: &[&str]) -> Map<String, Value> {
        keys.iter()
            .filter_map(|key| {
                self.int_attr(id, key)
                    .map(|value| ((*key).to_owned(), json!(value)))
            })
            .collect()
    }
    fn children(&self, id: usize) -> Vec<usize> {
        self.row(id)
            .content
            .iter()
            .filter_map(|c| {
                if let ContentRow::Element(i) = c {
                    Some(*i)
                } else {
                    None
                }
            })
            .collect()
    }
    fn child(&self, id: usize, name: &str) -> Option<usize> {
        self.children(id)
            .into_iter()
            .find(|i| self.name(*i) == name && self.ns(*i) == OMML)
    }
    fn val(&self, id: Option<usize>) -> Option<&str> {
        id.and_then(|id| self.attr(id, "val"))
    }
    fn direct_text(&self, id: usize) -> String {
        self.row(id)
            .content
            .iter()
            .filter_map(|c| match c {
                ContentRow::Text(s) | ContentRow::CData(s) => Some(s.as_str()),
                _ => None,
            })
            .collect()
    }
    // The mixed content's text, in document order: child elements contribute
    // their own text and whitespace-only text is skipped (Ruby `String#strip`).
    fn text_content(&self, id: usize) -> String {
        let mut text = String::new();
        for child in &self.row(id).content {
            match child {
                ContentRow::Text(s) | ContentRow::CData(s)
                    if !s
                        .trim_matches(|c| {
                            matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}' | '\0')
                        })
                        .is_empty() =>
                {
                    text.push_str(s);
                }
                ContentRow::Element(i) if self.mml_child(id, *i) => {
                    text.push_str(&self.text_content(*i));
                }
                _ => {}
            }
        }
        text
    }
    // Whether the Ruby reader keeps the child element in the mml model: its
    // parent class maps the name, and a prefixed element must sit in the
    // MathML namespace or the parent element's namespace (lutaml adopts an
    // out-of-namespace document as an alias). Unprefixed elements match by
    // local name whatever their default namespace.
    fn mml_child(&self, parent: usize, child: usize) -> bool {
        let class = if parent == 0 {
            "math"
        } else {
            self.name(parent)
        };
        if !mathml_child_mapped(class, self.name(child)) {
            return false;
        }
        if self.row(child).name.prefix.is_none() {
            return true;
        }
        let namespace = self.ns(child);
        namespace == MATHML || (!self.ns(parent).is_empty() && namespace == self.ns(parent))
    }
    fn math_positions(&self, id: usize) -> Result<Vec<Value>, Value> {
        let mut values = Vec::new();
        for child in &self.row(id).content {
            match child {
                ContentRow::Element(i)
                    if self.mml_child(id, *i)
                        && !matches!(self.name(*i), "malignmark" | "maligngroup") =>
                {
                    values.push(self.math(*i)?)
                }
                ContentRow::Text(v) | ContentRow::CData(v)
                    if !v
                        .trim_matches(|c| {
                            matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}' | '\0')
                        })
                        .is_empty() =>
                {
                    values.push(if v.chars().all(char::is_whitespace) {
                        Value::Null
                    } else {
                        resolve(v, false)?
                    })
                }
                _ => {}
            }
        }
        Ok(values)
    }
    fn math_children(&self, id: usize) -> Result<Vec<Value>, Value> {
        let mut values = Vec::new();
        for child in &self.row(id).content {
            let value = match child {
                ContentRow::Element(i) if self.mml_child(id, *i) => self.math(*i)?,
                ContentRow::Text(s) | ContentRow::CData(s) if !s.trim().is_empty() => {
                    resolve(s, false)?
                }
                _ => Value::Null,
            };
            if !value.is_null() {
                values.push(value);
            }
        }
        Ok(values)
    }
    // `Translator#math_to_formula`: nary pairing, the display flag and a lone
    // `<mstyle>` unwrap around the Math container's children. The Ruby
    // reader reads the document root as `Mml::V4::Math` whatever its tag.
    fn math_formula(&self, id: usize, values: Vec<Value>) -> Value {
        let mut values = nary_pair(values);
        let mut display = self.attr(id, "display") != Some("false");
        // plurimath#477 output carries displaystyle on <math> itself.
        if let Some(style) = self.attr(id, "displaystyle").filter(|s| !s.is_empty()) {
            display = style != "false";
        }
        if values.len() == 1 && kind(&values[0]) == "Mstyle" {
            display = values[0]["fields"]["displaystyle"]
                .as_bool()
                .unwrap_or(true);
            values = values[0]["fields"]["value"]
                .as_array()
                .cloned()
                .unwrap_or_default();
        }
        let mut result = formula(values);
        result["fields"]["displaystyle"] = json!(display);
        result
    }
    // One MathML element converted to the common model, with the
    // presentation attributes it carries wrapped around the conversion.
    fn math(&self, id: usize) -> Result<Value, Value> {
        let value = self.math_element(id)?;
        Ok(self.presentation(id, value))
    }
    fn math_element(&self, id: usize) -> Result<Value, Value> {
        let name = self.name(id);
        if matches!(name, "mi" | "mo" | "mn" | "mtext" | "ms") {
            let value = self.direct_text(id);
            // MathML gives mathvariant to every token element: mn, mtext and
            // ms take the FontStyle wrapper as mi and mo do.
            let variant = self.attr(id, "mathvariant").unwrap_or("");
            return match name {
                "mn" => Ok(font(number(&value), variant)),
                "mtext" => Ok(font(math_text(&value)?, variant)),
                "ms" => {
                    let value = self.ms_text(id);
                    let mut result = function(
                        "Ms",
                        vec![if value.is_empty() {
                            Value::Null
                        } else {
                            json!(value)
                        }],
                    );
                    let mut options = Map::new();
                    for key in ["lquote", "rquote"] {
                        if let Some(quote) = self.attr(id, key) {
                            options.insert(key.into(), json!(quote));
                        }
                    }
                    if !options.is_empty() {
                        result["fields"]["options"] = json!(options);
                    }
                    Ok(font(result, variant))
                }
                "mi" if value.is_empty() => Ok(Value::Null),
                _ => {
                    let mut token = if value.is_empty() {
                        node("Math::Symbols::Symbol", json!({"value":null}))
                    } else {
                        resolve(&value, false)?
                    };
                    if name == "mo" {
                        if let Some(space) = self.attr(id, "rspace") {
                            if kind(&token) == "Symbol" {
                                token["fields"]["options"] = json!({"rspace":space});
                            }
                        }
                        if self.attr(id, "linebreak") == Some("newline") {
                            let mut attrs = Map::new();
                            if let Some(style) = self.attr(id, "linebreakstyle") {
                                attrs.insert("linebreakstyle".into(), json!(style));
                            }
                            return Ok(node(
                                "Math::Function::Linebreak",
                                json!({"parameter_one":token,"attributes":attrs}),
                            ));
                        }
                    }
                    Ok(font(token, variant))
                }
            };
        }
        if matches!(
            name,
            "none"
                | "mprescripts"
                | "malignmark"
                | "maligngroup"
                | "annotation"
                | "annotation-xml"
                | "mscarry"
        ) {
            return Ok(Value::Null);
        }
        if name == "mspace" {
            if let Some(linebreak) = self.attr(id, "linebreak").filter(|s| !s.is_empty()) {
                return Ok(node(
                    "Math::Function::Linebreak",
                    json!({"parameter_one":null,"attributes":{"linebreak":linebreak}}),
                ));
            }
            // A plain mspace keeps its measured extents as the
            // Math::Function::Mspace token (width/height/depth CSS lengths);
            // an authored mathbackground wraps it like an mstyle panel.
            let mut fields = Map::new();
            for key in ["width", "height", "depth"] {
                // An authored attribute crosses as written, the empty string
                // included (the Ruby gem keeps it: node_options skips nil only).
                let value = self.attr(id, key).map_or(Value::Null, |value| json!(value));
                fields.insert(key.into(), value);
            }
            let content = node("Math::Function::Mspace", Value::Object(fields));
            if let Some(background) = self.attr(id, "mathbackground").filter(|s| !s.is_empty()) {
                let mut color = function("Color", vec![text(background), content]);
                color["fields"]["options"] = json!({"backgroundcolor": true});
                return Ok(color);
            }
            return Ok(content);
        }
        if name == "mmultiscripts" {
            return self.multiscripts(id);
        }
        if name == "maction" {
            // Translator#maction_to_selected_child: MathML 3 §3.7.1 — the
            // `selection` attribute (default 1) is the 1-based index of the
            // child shown; a value that is not all digits, or is outside the
            // children, falls back to the first child; no children yields nil.
            enum Child {
                Element(usize),
                Text(String),
            }
            let mut children: Vec<Child> = Vec::new();
            for item in &self.row(id).content {
                match item {
                    ContentRow::Element(i)
                        if self.mml_child(id, *i)
                            && !matches!(self.name(*i), "malignmark" | "maligngroup") =>
                    {
                        children.push(Child::Element(*i))
                    }
                    ContentRow::Text(text) | ContentRow::CData(text) if !text.trim().is_empty() => {
                        children.push(Child::Text(text.clone()))
                    }
                    _ => {}
                }
            }
            if children.is_empty() {
                return Ok(Value::Null);
            }
            let raw = self.attr(id, "selection").unwrap_or("").trim();
            let index = if !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit()) {
                raw.parse::<usize>()
                    .ok()
                    .filter(|n| (1..=children.len()).contains(n))
                    .unwrap_or(1)
            } else {
                1
            };
            return match children.swap_remove(index - 1) {
                Child::Element(i) => self.math(i),
                Child::Text(text) => resolve(&text, false),
            };
        }
        let mut values = if matches!(
            name,
            "mfrac"
                | "mfraction"
                | "msup"
                | "msub"
                | "msubsup"
                | "mroot"
                | "mover"
                | "munder"
                | "munderover"
        ) {
            self.math_positions(id)?
        } else {
            self.math_children(id)?
        };
        let at = |index: usize| values.get(index).cloned().unwrap_or(Value::Null);
        let value = match name {
            "math" => self.math_formula(id, values),
            "mrow" => {
                let intent = self.attr(id, "intent").filter(|s| !s.is_empty());
                if intent.is_some_and(|i| i.starts_with(":") || i.contains("uncertainty")) {
                    return Err(error(
                        "MathML uncertainty intent conversion remains incomplete",
                    ));
                }
                if self.styled_mrow(id) {
                    self.mstyle(id, values)
                } else {
                    let result = organize_row(values);
                    match intent {
                        Some(intent)
                            if is_formula(&result)
                                && result["fields"]["value"]
                                    .as_array()
                                    .is_some_and(|a| a.len() > 1) =>
                        {
                            let mut row = result;
                            row["class"] = json!("Math::Formula::Mrow");
                            row["fields"]["is_mrow"] = json!(true);
                            function("Intent", vec![row, text(intent)])
                        }
                        _ => result,
                    }
                }
            }
            "mfrac" | "mfraction" => {
                let mut result = function("Frac", vec![at(0), at(1)]);
                let mut options = Map::new();
                for name in ["linethickness", "bevelled"] {
                    if let Some(value) = self.attr(id, name) {
                        options.insert(name.into(), json!(value));
                    }
                }
                if !options.is_empty() {
                    result["fields"]["options"] = json!(options);
                }
                result
            }
            "msup" | "msub" => {
                let mut base = unwrap(at(0));
                let script = unwrap(at(1));
                if family(&base) == "binary" && all_parameters_empty(&base) {
                    base["fields"]["parameter_one"] = script;
                    base
                } else {
                    function(
                        if name == "msup" { "Power" } else { "Base" },
                        vec![base, script],
                    )
                }
            }
            "msubsup" => {
                let mut base = unwrap(at(0));
                let sub = unwrap(at(1));
                let sup = unwrap(at(2));
                if matches!(family(&base), "binary" | "ternary") && all_parameters_empty(&base) {
                    base["fields"]["parameter_one"] = sub;
                    base["fields"]["parameter_two"] = sup;
                    base
                } else {
                    function("PowerBase", vec![base, sub, sup])
                }
            }
            "msqrt" => function("Sqrt", vec![wrap(values)]),
            "mroot" => function("Root", vec![unwrap(at(1)), unwrap(at(0))]),
            "mover" | "munder" => self.math_accent(id, &values)?,
            "munderover" => {
                let mut base = unwrap(at(0));
                let under = unwrap(at(1));
                let over = unwrap(at(2));
                if family(&base) == "ternary" && all_parameters_empty(&base) {
                    base["fields"]["parameter_one"] = under;
                    base["fields"]["parameter_two"] = over;
                    base
                } else if nary_symbol(&base) {
                    with_nary(base, under, over, Value::Null, "undOvr")
                } else {
                    function("Underover", vec![base, under, over])
                }
            }
            "mphantom" => function("Phantom", vec![wrap(values)]),
            "merror" => function("Merror", vec![wrap(values)]),
            "mstack" => function("Stackrel", vec![wrap(values)]),
            "msrow" => {
                if values.is_empty() {
                    Value::Null
                } else {
                    let mut row = formula(values);
                    if let Some(position) = self.int_attr(id, "position") {
                        row["fields"]["options"] = json!({"position": position});
                    }
                    row
                }
            }
            "msline" => {
                let mut result = function("Msline", vec![wrap(values)]);
                let options = self.int_options(id, &["position", "length"]);
                if !options.is_empty() {
                    result["fields"]["options"] = json!(options);
                }
                result
            }
            "msgroup" => {
                let mut content = Vec::new();
                for item in &self.row(id).content {
                    let value = match item {
                        ContentRow::Text(v) | ContentRow::CData(v)
                            if !v
                                .trim_matches(|c| {
                                    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}' | '\0')
                                })
                                .is_empty() =>
                        {
                            text(v)
                        }
                        ContentRow::Element(i) if self.mml_child(id, *i) => self.math(*i)?,
                        _ => Value::Null,
                    };
                    if !value.is_null() {
                        content.push(value);
                    }
                }
                let mut result = function("Msgroup", vec![json!(content)]);
                let options = self.int_options(id, &["position", "shift"]);
                if !options.is_empty() {
                    result["fields"]["options"] = json!(options);
                }
                result
            }
            "mlongdiv" => function("Longdiv", vec![json!(values)]),
            "mscarries" => {
                let mut result = function("Scarries", vec![wrap(values)]);
                let mut options = self.int_options(id, &["position"]);
                if let Some(location) = self.attr(id, "location") {
                    options.insert("location".into(), json!(location));
                }
                if !options.is_empty() {
                    result["fields"]["options"] = json!(options);
                }
                result
            }
            "menclose" => function(
                "Menclose",
                vec![
                    self.attr(id, "notation").map_or(Value::Null, |v| json!(v)),
                    if values.len() == 1 {
                        at(0)
                    } else {
                        formula(values)
                    },
                ],
            ),
            "mpadded" => {
                let mut result = function("Mpadded", vec![wrap(values)]);
                let mut options = Map::new();
                for key in ["height", "depth", "width", "lspace", "rspace", "voffset"] {
                    if let Some(v) = self.attr(id, key) {
                        options.insert(key.into(), json!(v));
                    }
                }
                if !options.is_empty() {
                    result["fields"]["options"] = json!(options);
                }
                result
            }
            "mstyle" => self.mstyle(id, values),
            "mfenced" => {
                let open = self.attr(id, "open");
                let close = self.attr(id, "close");
                let left = open.or_else(|| if close.is_none() { Some("(") } else { None });
                let right = close.or_else(|| if open.is_none() { Some(")") } else { None });
                let mut result = function(
                    "Fenced",
                    vec![
                        left.map(|s| resolve(s, false))
                            .transpose()?
                            .unwrap_or(Value::Null),
                        json!(values.into_iter().map(unwrap).collect::<Vec<_>>()),
                        right
                            .map(|s| resolve(s, false))
                            .transpose()?
                            .unwrap_or(Value::Null),
                    ],
                );
                result["fields"]["options"] =
                    json!({"separators": self.attr(id, "separators").unwrap_or(",")});
                result
            }
            "mtd" => function("Td", vec![json!(values), Value::Null]),
            "mtr" => function("Tr", vec![json!(values)]),
            "mtable" => {
                let mut options = Map::new();
                for key in ["frame", "rowlines"] {
                    if let Some(v) = self.attr(id, key).filter(|s| !s.is_empty()) {
                        options.insert(key.into(), json!(v));
                    }
                }
                if let Some(lines) = self.attr(id, "columnlines").filter(|s| !s.is_empty()) {
                    let parts = lines.split_ascii_whitespace().collect::<Vec<_>>();
                    if !parts.iter().all(|s| s.contains("none")) {
                        let separator = function(
                            "Td",
                            vec![
                                json!([node("Math::Symbols::Paren::Vert", json!({"value":null}))]),
                                Value::Null,
                            ],
                        );
                        for (index, part) in parts.iter().enumerate() {
                            if *part == "solid" {
                                for row in &mut values {
                                    let cells =
                                        row["fields"]["parameter_one"].as_array_mut().ok_or_else(
                                            || error("MathML columnlines row has no cells"),
                                        )?;
                                    while cells.len() < index + 1 {
                                        cells.push(Value::Null);
                                    }
                                    cells.insert(index + 1, separator.clone());
                                    if let Some(i) = cells.iter().position(Value::is_null) {
                                        cells[i] = function("Td", vec![json!([]), Value::Null]);
                                    }
                                }
                            }
                        }
                        options.insert("columnlines".into(), json!(lines));
                    }
                }
                node(
                    "Math::Function::Table",
                    json!({"value":values,"open_paren":null,"close_paren":null,"options":options}),
                )
            }
            "mlabeledtr" => function(
                "Mlabeledtr",
                vec![json!(values), self.attr(id, "id").map_or(Value::Null, text)],
            ),
            "semantics" => {
                let mut annotations = Vec::new();
                for tag in ["annotation", "annotation-xml"] {
                    for child in self.children(id) {
                        if self.name(child) == tag && self.mml_child(id, child) {
                            // `<annotation>` maps its content to `value`;
                            // `<annotation-xml>` is a mixed-content element
                            // with no `value`, so its entry is its content
                            // read as text (plurimath#807).
                            let value = if tag == "annotation-xml" {
                                self.text_content(child)
                            } else {
                                self.direct_text(child)
                            };
                            let mut entry = Map::new();
                            entry.insert(
                                tag.into(),
                                json!([node("Math::Symbols::Symbol", json!({"value":value}))]),
                            );
                            annotations.push(Value::Object(entry));
                        }
                    }
                }
                function(
                    "Semantics",
                    vec![
                        unwrap(wrap(values)),
                        if annotations.is_empty() {
                            Value::Null
                        } else {
                            json!(annotations)
                        },
                    ],
                )
            }
            "mglyph" => function(
                "Mglyph",
                vec![
                    json!({"src":self.attr(id,"src"),"alt":self.attr(id,"alt"),"index":self.attr(id,"index").and_then(|v|v.parse::<i64>().ok())}),
                ],
            ),
            // A mapped element the Translator has no method for (content
            // MathML: apply, ci, cn, csymbol, pi, ...) is refused like the
            // gem's `Unknown mml node type`. An element outside the mml
            // model's mapping never reaches translation — the reader drops
            // it with its subtree (`mml_child`) — so it yields nil.
            _ if MATHML_ELEMENTS.binary_search(&name).is_ok() => {
                return Err(error(format!(
                    "MathML element {name} conversion remains incomplete"
                )))
            }
            _ => Value::Null,
        };
        Ok(value)
    }
    fn ms_text(&self, id: usize) -> String {
        let mut parts = Vec::new();
        for item in &self.row(id).content {
            match item {
                ContentRow::Text(v) | ContentRow::CData(v)
                    if !v
                        .trim_matches(|c| {
                            matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{b}' | '\u{c}' | '\0')
                        })
                        .is_empty() =>
                {
                    parts.push(v.clone())
                }
                ContentRow::Element(i) => parts.push(
                    if matches!(self.name(*i), "mi" | "mn" | "mo" | "ms" | "mtext") {
                        self.direct_text(*i)
                    } else {
                        self.ms_text(*i)
                    },
                ),
                _ => {}
            }
        }
        parts.join(" ")
    }
    fn multiscripts(&self, id: usize) -> Result<Value, Value> {
        let mut children = Vec::new();
        let mut pre = None;
        for row in self.children(id) {
            if !self.mml_child(id, row) {
                continue;
            }
            if self.name(row) == "mprescripts" {
                pre = Some(children.len());
                continue;
            }
            let value = if self.name(row) == "none"
                || matches!(self.name(row), "mi" | "mo" | "mn" | "mtext" | "ms")
                    && self.direct_text(row).is_empty()
            {
                function("None", vec![Value::Null])
            } else {
                self.math(row)?
            };
            children.push(if value.is_null() {
                function("None", vec![Value::Null])
            } else {
                value
            });
        }
        if children.is_empty() {
            return Ok(function(
                "Multiscript",
                vec![Value::Null, Value::Null, Value::Null],
            ));
        }
        let base = children.remove(0);
        let split = |items: &[Value]| {
            let mut subs = Vec::new();
            let mut sups = Vec::new();
            for pair in items.chunks(2) {
                subs.push(pair[0].clone());
                if let Some(sup) = pair.get(1) {
                    sups.push(sup.clone());
                }
            }
            (subs, sups)
        };
        let attach = |base: Value, sub: Vec<Value>, sup: Vec<Value>| {
            if sub.is_empty() && sup.is_empty() {
                unwrap(base)
            } else {
                function("PowerBase", vec![unwrap(base), wrap(sub), wrap(sup)])
            }
        };
        if let Some(pre) = pre {
            let count = pre.saturating_sub(1);
            let (post_sub, post_sup) = split(&children[..count]);
            let (pre_sub, pre_sup) = split(&children[count..]);
            Ok(function(
                "Multiscript",
                vec![
                    attach(base, post_sub, post_sup),
                    json!(pre_sub),
                    json!(pre_sup),
                ],
            ))
        } else {
            let (sub, sup) = split(&children);
            Ok(function(
                "Multiscript",
                vec![attach(base, sub, sup), Value::Null, Value::Null],
            ))
        }
    }
    fn math_accent(&self, id: usize, values: &[Value]) -> Result<Value, Value> {
        let mut base = values.first().cloned().map(unwrap).unwrap_or(Value::Null);
        let mut mark = values.get(1).cloned().map(unwrap).unwrap_or(Value::Null);
        if self.name(id) == "munder"
            && ((kind(&base) == "Vec")
                || matches!(family(&base), "binary" | "ternary") && all_parameters_empty(&base))
        {
            base["fields"]["parameter_one"] = mark;
            return Ok(base);
        }

        if kind(&mark) == "Symbol" {
            let encoded = mark["fields"]["value"].as_str().unwrap_or("");
            if let Some(name) = tables()["MATHML_CONTEXTUAL_ACCENT_FUNCTIONS"][encoded].as_str() {
                mark = default_function(name, false)?;
            }
        }
        let name = kind(&mark);
        let under = self.name(id) == "munder";
        let accent_name = match name {
            "Hat" => Some("Hat"),
            "Tilde" => Some("Tilde"),
            "Vec" => Some("Vec"),
            "Ddot" => Some("Ddot"),
            "Dot" | "Period" => Some("Dot"),
            "Bar" => Some(if under { "Ul" } else { "Bar" }),
            "Ul" | "Underline" => Some(if under { "Ul" } else { "Bar" }),
            "Obrace" => Some("Obrace"),
            "Ubrace" => Some("Ubrace"),
            _ => None,
        };
        let key = if under { "accentunder" } else { "accent" };
        let mut attrs = Map::new();
        if self.attr(id, key) == Some("true") {
            attrs.insert(key.into(), json!(true));
        }
        if let Some(name) = accent_name {
            if matches!(kind(&mark), "Obrace" | "Ubrace")
                || (!under && kind(&mark) == "Bar")
                || (under && matches!(kind(&mark), "Ul" | "Underline"))
            {
                mark["fields"]["parameter_one"] = base;
                return Ok(mark);
            }

            let mut result = function(name, vec![base]);
            result["fields"]["attributes"] = json!(attrs);
            return Ok(result);
        }
        let mut result = function(if under { "Underset" } else { "Overset" }, vec![mark, base]);
        if !attrs.is_empty() {
            result["fields"]["options"] = json!(attrs);
        }
        Ok(result)
    }
    fn argument(&self, id: Option<usize>) -> Result<Value, Value> {
        match id {
            Some(id) => Ok(wrap(self.omml_children(id)?)),
            None => Ok(Value::Null),
        }
    }
    fn omml_children(&self, id: usize) -> Result<Vec<Value>, Value> {
        let mut values = Vec::new();
        for child in self.children(id) {
            if self.ns(child) != OMML {
                continue;
            }
            let value = self.omml(child)?;
            if !value.is_null() {
                values.push(unwrap(value));
            }
        }
        Ok(values)
    }
    fn argument_values(&self, id: usize) -> Result<Vec<Value>, Value> {
        let value = self.argument(Some(id))?;
        Ok(if is_formula(&value) {
            value["fields"]["value"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        } else if value.is_null() {
            vec![]
        } else {
            vec![value]
        })
    }
    fn table(&self, rows: Vec<Value>) -> Value {
        node(
            "Math::Function::Table",
            json!({"value":rows,"open_paren":null,"close_paren":null,"options":{}}),
        )
    }
    fn omml_matrix_row(&self, id: usize) -> Result<Value, Value> {
        let mut cells = Vec::new();
        for child in self.children(id) {
            if self.ns(child) == OMML && self.name(child) == "e" {
                cells.push(function(
                    "Td",
                    vec![json!(self.argument_values(child)?), Value::Null],
                ));
            }
        }
        Ok(function("Tr", vec![json!(cells)]))
    }
    fn omml(&self, id: usize) -> Result<Value, Value> {
        let name = self.name(id);
        let arg = |name: &str| self.argument(self.child(id, name));
        match name {
            "oMathPara" => {
                let mut values = Vec::new();
                for child in self.children(id) {
                    if self.ns(child) == OMML && matches!(self.name(child), "oMath" | "r") {
                        let value = self.omml(child)?;
                        if is_formula(&value) {
                            values.extend(
                                value["fields"]["value"]
                                    .as_array()
                                    .cloned()
                                    .unwrap_or_default(),
                            );
                        } else if !value.is_null() {
                            values.push(value);
                        }
                    }
                }
                Ok(formula(values))
            }
            "oMath" => Ok(formula(self.omml_children(id)?)),
            "t" => {
                let value = self.direct_text(id).replace("&nbsp;", "\u{a0}");
                if value == "\u{200b}" {
                    return Ok(Value::Null);
                }
                if value.chars().any(|c| c.is_ascii_alphabetic()) {
                    if tables()["OMML_NAMED_FUNCTION_WORDS"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|s| s == value.trim())
                    {
                        resolve(&value, true)
                    } else {
                        Ok(omml_text(&value))
                    }
                } else if !value.is_empty() && value.chars().all(|c| c.is_numeric()) {
                    Ok(number(&value))
                } else if value.is_empty() {
                    Ok(omml_text(""))
                } else {
                    omml_text_symbol(&value)
                }
            }
            "r" => {
                let mut values = Vec::new();
                let mut variant = None;
                for child in self.children(id) {
                    match (self.ns(child), self.name(child)) {
                        (OMML, "t") => {
                            let value = self.omml(child)?;
                            if !value.is_null() {
                                values.push(value);
                            }
                        }
                        (WORD, "br") => values.push(node(
                            "Math::Function::Linebreak",
                            json!({"parameter_one":null,"attributes":{}}),
                        )),
                        (OMML, "rPr") if variant.is_none() && values.is_empty() => {
                            let parts = [
                                self.val(self.child(child, "scr")),
                                self.val(self.child(child, "sty")),
                            ]
                            .into_iter()
                            .flatten()
                            .collect::<Vec<_>>()
                            .join("-");
                            variant = tables()["OMML_SUPPORTED_FONTS"][parts]
                                .as_str()
                                .map(str::to_owned);
                        }
                        (WORD, "rPr") if variant.is_none() && values.is_empty() => {
                            let enabled = |name: &str| {
                                self.children(child)
                                    .into_iter()
                                    .find(|i| self.ns(*i) == WORD && self.name(*i) == name)
                                    .is_some_and(|i| {
                                        !matches!(self.attr(i, "val"), Some("0" | "false" | "off"))
                                    })
                            };
                            variant = match (enabled("b"), enabled("i")) {
                                (true, true) => Some("bold-italic".into()),
                                (true, false) => Some("bold".into()),
                                (false, true) => Some("italic".into()),
                                _ => None,
                            };
                        }
                        _ => {}
                    }
                }
                let value = wrap(values);
                Ok(if let Some(variant) = variant {
                    omml_font(value, &variant)
                } else {
                    value
                })
            }
            "f" => Ok(function("Frac", vec![arg("num")?, arg("den")?])),
            "sSup" => Ok(function("Power", vec![arg("e")?, arg("sup")?])),
            "sSub" => Ok(function("Base", vec![arg("e")?, arg("sub")?])),
            "sSubSup" => {
                let base = arg("e")?;
                let inner = &base["fields"]["parameter_one"];
                let extracted = if base["class"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("Math::Function::FontStyle"))
                {
                    if kind(inner) == "Text" {
                        inner["fields"]["parameter_one"].as_str().map(str::to_owned)
                    } else {
                        Some(kind(inner).to_ascii_lowercase())
                    }
                } else {
                    None
                };
                if let Some(name) = extracted {
                    let valid = tables()["OMML_POWER_BASE_NAMES"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|v| v == &name)
                        || kind(inner) == "Text"
                            && tables()["OMML_SUB_SUP_CLASSES"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|v| v == &name);
                    if valid {
                        let class = tables()["OMML_SCRIPT_CLASSES"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .find(|r| r[0] == name)
                            .and_then(|r| r[1].as_str())
                            .ok_or_else(|| {
                                error(format!("source OMML script class {name} is unavailable"))
                            })?;
                        return Ok(node(
                            class,
                            json!({"parameter_one":arg("sub")?,"parameter_two":arg("sup")?}),
                        ));
                    }
                }
                Ok(function("PowerBase", vec![base, arg("sub")?, arg("sup")?]))
            }
            "rad" => {
                let degree = arg("deg")?;
                let body = arg("e")?;
                Ok(if degree.is_null() {
                    function("Sqrt", vec![body])
                } else {
                    function("Root", vec![degree, body])
                })
            }
            "bar" => Ok(node(
                "Math::Function::Bar",
                json!({"parameter_one":arg("e")?,"attributes":{"accent":false}}),
            )),
            "limUpp" | "limLow" => {
                let base = arg("e")?;
                let mut lim = arg("lim")?;
                let named = tables()["OMML_NAMED_FUNCTION_WORDS"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|v| {
                        v.as_str()
                            .is_some_and(|n| kind(&lim).eq_ignore_ascii_case(n))
                    });
                if family(&lim) == "unary" && lim["fields"]["parameter_one"].is_null() && !named {
                    lim["fields"]["parameter_one"] = base;
                    Ok(lim)
                } else {
                    Ok(function(
                        if name == "limUpp" {
                            "Overset"
                        } else {
                            "Underset"
                        },
                        vec![lim, base],
                    ))
                }
            }
            "nary" => {
                let props = self.child(id, "naryPr");
                let chr = props.and_then(|p| self.val(self.child(p, "chr")));
                let mut symbol = chr
                    .map(|v| resolve(v, true))
                    .transpose()?
                    .unwrap_or(Value::Null);
                if family(&symbol) == "ternary" {
                    symbol["fields"]["parameter_one"] = arg("sub")?;
                    symbol["fields"]["parameter_two"] = arg("sup")?;
                    symbol["fields"]["parameter_three"] = arg("e")?;
                    Ok(symbol)
                } else {
                    let encoded = entity(chr.unwrap_or("∫"));
                    let symbol = if let Some(id) =
                        tables()["OMML_SYMBOL_CLASS_INPUT"][encoded.trim()].as_str()
                    {
                        node(&format!("Math::Symbols::{id}"), json!({"value":null}))
                    } else {
                        node("Math::Symbols::Symbol", json!({"value":encoded}))
                    };
                    let mut value =
                        function("Nary", vec![symbol, arg("sub")?, arg("sup")?, arg("e")?]);
                    value["fields"]["options"] = json!({"type":props.and_then(|p|self.val(self.child(p,"limLoc"))).unwrap_or("subSup")});
                    Ok(value)
                }
            }
            "d" => {
                let props = self.child(id, "dPr");
                let boundary = |name: &str, fallback: &str| -> Result<Value, Value> {
                    let prop = props.and_then(|p| self.child(p, name));
                    match prop.map(|p| self.attr(p, "val")) {
                        None => resolve(fallback, true),
                        Some(Some(v)) if !v.is_empty() => resolve(v, true),
                        _ => Ok(Value::Null),
                    }
                };
                let left = boundary("begChr", "(")?;
                let right = boundary("endChr", ")")?;
                let mut values = Vec::new();
                for child in self.children(id) {
                    if self.ns(child) == OMML && self.name(child) == "e" {
                        values.extend(self.argument_values(child)?);
                    }
                }
                if values.len() == 1 && kind(&values[0]) == "Table" {
                    let mut table = values.remove(0);
                    table["fields"]["open_paren"] = left;
                    table["fields"]["close_paren"] = right;
                    Ok(table)
                } else {
                    let mut value = function("Fenced", vec![left, json!(values), right]);
                    let sep = props.and_then(|p| self.child(p, "sepChr"));
                    value["fields"]["options"] =
                        sep.map_or(Value::Null, |p| json!({"sepChr":self.attr(p,"val")}));
                    Ok(value)
                }
            }
            "m" => {
                let mut rows = Vec::new();
                for child in self.children(id) {
                    if self.ns(child) == OMML && self.name(child) == "mr" {
                        rows.push(self.omml_matrix_row(child)?);
                    }
                }
                Ok(self.table(rows))
            }
            "eqArr" => {
                let mut rows = Vec::new();
                for child in self.children(id) {
                    if self.ns(child) == OMML && self.name(child) == "e" {
                        rows.push(function(
                            "Tr",
                            vec![json!([function(
                                "Td",
                                vec![json!(self.argument_values(child)?), Value::Null]
                            )])],
                        ));
                    }
                }
                Ok(self.table(rows))
            }
            "func" => {
                let mut function_name = arg("fName")?;
                let argument = arg("e")?;
                if family(&function_name) == "unary"
                    && function_name["fields"]["parameter_one"].is_null()
                {
                    function_name["fields"]["parameter_one"] = argument;
                    Ok(function_name)
                } else {
                    Ok(wrap(vec![function_name, argument]))
                }
            }
            "groupChr" => {
                let props = self.child(id, "groupChrPr");
                let chr = props.and_then(|p| self.val(self.child(p, "chr")));
                let top = props.and_then(|p| self.val(self.child(p, "pos"))) == Some("top");
                let symbol = node(
                    "Math::Symbols::Symbol",
                    json!({"value":chr.unwrap_or(if top{""}else{"⏟"})}),
                );
                Ok(function(
                    if top { "Overset" } else { "Underset" },
                    vec![symbol, arg("e")?],
                ))
            }
            "phant" | "box" => arg("e"),
            "borderBox" => Ok(function("Menclose", vec![json!("longdiv"), arg("e")?])),
            "sPre" => {
                let sub = arg("sub")?;
                let sup = arg("sup")?;
                Ok(function(
                    "Multiscript",
                    vec![
                        arg("e")?,
                        if sub.is_null() {
                            json!([])
                        } else {
                            json!([sub])
                        },
                        if sup.is_null() {
                            json!([])
                        } else {
                            json!([sup])
                        },
                    ],
                ))
            }
            "acc" => {
                let chr = self
                    .child(id, "accPr")
                    .and_then(|p| self.val(self.child(p, "chr")));
                let mut mark = match chr {
                    None => default_function("hat", true)?,
                    Some(chr) => contextual(chr, true)?.unwrap_or(resolve(chr, true)?),
                };
                let body = arg("e")?;
                if family(&mark) != "unary" {
                    let mut value = function("Overset", vec![mark, body]);
                    value["fields"]["options"] = json!({"accent":true});
                    Ok(value)
                } else {
                    if mark["fields"]["parameter_one"].is_null() {
                        mark["fields"]["parameter_one"] = body;
                    }
                    mark["fields"]["attributes"] = json!({"accent":true});
                    Ok(mark)
                }
            }
            name if name.ends_with("Pr") || name == "ctrlPr" => Ok(Value::Null),
            _ => Err(error(format!(
                "OMML element {name} conversion remains incomplete"
            ))),
        }
    }
}

pub(crate) fn source_document_rows(input: &str) -> Result<Vec<ElementRow>, Value> {
    let prepared = entity_wrapper::prepare(input);
    let doc = ReferenceEngine
        .parse_with_decoding_options(
            prepared.as_bytes(),
            &ParserPolicy::default(),
            ReferenceDecodingOptions {
                text_references: TextReferenceRecovery::OxLookahead31,
                attribute_whitespace: AttributeWhitespace::Preserve,
            },
        )
        .map_err(|error| {
            json!({
                "code":"PARSE_ERROR",
                "message":error.to_string(),
                "byte_offset":0,
                "offset_policy":"source-xml-parser-zero"
            })
        })?;
    let mut rows = doc.element_rows();
    entity_wrapper::restore_rows(&mut rows);
    Ok(rows)
}
pub(crate) fn source_entity_decode(input: &str) -> Result<String, Value> {
    entity_wrapper::decode_html(input).map_err(|message|json!({"code":"PARSE_ERROR","message":message,"byte_offset":0,"offset_policy":"source-xml-parser-zero"}))
}

/// Parse source XML through Moxml and construct the façade's common model wire.
pub fn parse(input: &str, format: &str, _options: &Value) -> Result<Value, Value> {
    if format == "html" {
        return Err(
            json!({"code":"INCOMPLETE_HTML_GRAMMAR","message":"Source HTML input requires its math-markup grammar and captured case-insensitive closing tags; XML MathML extraction follows different source semantics"}),
        );
    }

    let xml = Xml {
        rows: source_document_rows(input)?,
    };
    if xml.rows.is_empty() {
        return Err(error("XML document has no element"));
    }
    let mut result = match format {
        "mathml" => {
            // `Mml::V4::Math` is built from the document root whatever its
            // tag: the root is the Math container, and its mapped children
            // are the formula's content. The root element's own presentation
            // attributes wrap those children (the root node stays the
            // Formula the model envelope requires).
            let values = xml.math_children(0)?;
            let values = xml.root_presentation(0, values);
            xml.math_formula(0, values)
        }
        "omml" => {
            if xml.ns(0) != OMML || !matches!(xml.name(0), "oMath" | "oMathPara") {
                return Err(error(
                    "document root is not an OMML oMath or oMathPara element",
                ));
            }
            xml.omml(0)?
        }
        _ => return Err(error(format!("XML input format {format} is incomplete"))),
    };
    result["fields"]["input_string"] = json!(input);
    Ok(result)
}

#[cfg(test)]
#[path = "xml_parse/source_tests.rs"]
mod source_tests;
