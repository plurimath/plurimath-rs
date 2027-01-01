#![cfg(feature = "facade")]
//! Property-based no-panic tests for the facade parsers (plurimath-rs#96).
//!
//! Every parser route is driven with arbitrary UTF-8, named adversarial
//! shapes (deep nesting, unbalanced delimiters, long digit runs, lone
//! backslashes/partial commands, malformed markup, empty input) and
//! well-formed expressions through both public entry points:
//! `plurimath::parse(input, format)` and `plurimath::request(json!({...}))`.
//! Parsing must return `Ok(model)` or an `Err` envelope that carries `code`
//! and `message`; it may not panic.
//!
//! Accepted well-formed expressions are also rendered back to their own
//! notation and reparsed for the formats whose writer is lossless.
//!
//! The parser stage crates rebuild their grammar artifact on every parse
//! (tens to hundreds of milliseconds per call), so case counts are kept
//! small; a nightly/dispatch job can raise them.

use proptest::prelude::*;
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FacadeFormat {
    /// `format` value accepted by the parse facade.
    parse: &'static str,
    /// Writer key that renders a model back to the same notation, when one
    /// exists and round-trips.
    writer: Option<&'static str>,
}

const ASCIIMATH: FacadeFormat = FacadeFormat {
    parse: "asciimath",
    writer: Some("asciimath"),
};
const LATEX: FacadeFormat = FacadeFormat {
    parse: "latex",
    writer: Some("latex"),
};
const UNICODE: FacadeFormat = FacadeFormat {
    parse: "unicode",
    writer: Some("unicodemath"),
};
const MATHML: FacadeFormat = FacadeFormat {
    parse: "mathml",
    writer: Some("mathml"),
};
const OMML: FacadeFormat = FacadeFormat {
    parse: "omml",
    writer: Some("omml"),
};
const UNITSML: FacadeFormat = FacadeFormat {
    parse: "unitsml",
    writer: None,
};
const PMA: FacadeFormat = FacadeFormat {
    parse: "pma",
    writer: None,
};
const TYPST: FacadeFormat = FacadeFormat {
    parse: "typst",
    writer: None,
};

const FORMATS: &[FacadeFormat] = &[ASCIIMATH, LATEX, UNICODE, TYPST, MATHML, OMML, UNITSML, PMA];

/// Formats whose same-notation writer round-trips the generated expressions.
/// Typst, UnitsML and PMA have no same-format writer.
const LOSSLESS_FORMATS: &[FacadeFormat] = &[ASCIIMATH, LATEX, UNICODE, MATHML, OMML];

/// The parser stack frames and recursive `serde_json::Value` drops in
/// unoptimized builds need more than the default test-thread stack for
/// UnicodeMath inputs; the crate's host transport (`request_json_as_string`)
/// makes the same choice with a 256 MiB thread.
const PARSER_STACK_BYTES: usize = 32 * 1024 * 1024;

fn on_parser_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    std::thread::Builder::new()
        .name("property-parser".into())
        .stack_size(PARSER_STACK_BYTES)
        .spawn(f)
        .map_err(|error| format!("spawn parser worker: {error}"))?
        .join()
        .map_err(|_| "parser worker panicked".to_owned())
}

fn config(cases: u32) -> ProptestConfig {
    ProptestConfig {
        cases,
        max_shrink_iters: 32,
        ..ProptestConfig::default()
    }
}

const MATH_CHARS: &[char] = &[
    'a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k', 'l', 'm', 'n', 'o', 'p', 'q', 'r', 's',
    't', 'u', 'v', 'w', 'x', 'y', 'z', 'A', 'B', 'X', 'Y', 'Z', '0', '1', '2', '5', '9', '+', '-',
    '*', '/', '^', '_', '(', ')', '[', ']', '{', '}', '|', '\\', ',', '.', ';', ':', '=', '<', '>',
    '!', '~', '&', '#', '\'', '"', ' ', '\t', '\n', '∂', '∑', '√', 'α', 'β', '·', '−', '×', '⁄',
    '²', '³', 'ℒ', 'ℛ',
];

fn math_text(max_chars: usize) -> impl Strategy<Value = String> {
    // Every input draws from arbitrary Unicode scalar values as well as the
    // math alphabet, where syntax-relevant shapes concentrate.
    let character = prop_oneof![
        1 => prop::char::any(),
        3 => prop::sample::select(MATH_CHARS),
    ];
    prop::collection::vec(character, 0..=max_chars).prop_map(|chars| chars.into_iter().collect())
}

const PLAIN_PAIRS: &[(&str, &str)] = &[("(", ")"), ("[", "]"), ("{", "}"), ("|", "|")];
const MARKUP_PAIRS: &[(&str, &str)] = &[
    ("<mrow>", "</mrow>"),
    ("<math>", "</math>"),
    ("\\left(", "\\right)"),
    ("unit(", ")"),
];
const DELIMITERS: &[char] = &['(', ')', '[', ']', '{', '}', '|'];
const INNER_ATOMS: &[&str] = &["x", "1", "", "m/s"];

fn nested_input() -> impl Strategy<Value = String> {
    prop_oneof![
        (
            prop::sample::select(PLAIN_PAIRS),
            1usize..=12,
            prop::sample::select(INNER_ATOMS)
        )
            .prop_map(|((open, close), depth, inner)| {
                format!("{}{}{}", open.repeat(depth), inner, close.repeat(depth))
            }),
        (
            prop::sample::select(MARKUP_PAIRS),
            1usize..=5,
            prop::sample::select(INNER_ATOMS)
        )
            .prop_map(|((open, close), depth, inner)| {
                format!("{}{}{}", open.repeat(depth), inner, close.repeat(depth))
            }),
    ]
}

fn unbalanced_input() -> impl Strategy<Value = String> {
    prop_oneof![
        (prop::sample::select(DELIMITERS), 1usize..=24)
            .prop_map(|(delimiter, count)| delimiter.to_string().repeat(count)),
        prop::collection::vec(prop::sample::select(DELIMITERS), 1..=24)
            .prop_map(|chars| chars.into_iter().collect()),
    ]
}

const SIGNS: &[&str] = &["", "-", "+"];
const DIGIT_TAILS: &[&str] = &["", ".", ".5", "e9", "E-12"];

fn long_digit_input() -> impl Strategy<Value = String> {
    (
        prop::sample::select(SIGNS),
        prop::collection::vec(prop::char::range('0', '9'), 1..=128)
            .prop_map(|digits| digits.into_iter().collect::<String>()),
        prop::sample::select(DIGIT_TAILS),
    )
        .prop_map(|(sign, digits, tail)| format!("{sign}{digits}{tail}"))
}

const BACKSLASH_FRAGMENTS: &[&str] = &[
    "\\frac",
    "\\sqrt",
    "\\left",
    "\\right",
    "\\begin{",
    "\\end{",
    "\\text{",
    "\\mathrm{",
    "\\dfrac",
    "\\binom{",
    "\\unknown",
    "\\frac{1}",
    "\\frac(",
    "\\",
    "frac",
    "dfrac",
    "tfrac",
    "cfrac",
    "genfrac",
    "frac(",
    "frac(1)",
    "fracfrac",
];

fn backslash_input() -> impl Strategy<Value = String> {
    prop_oneof![
        (1usize..=8).prop_map(|count| "\\".repeat(count)),
        prop::sample::select(BACKSLASH_FRAGMENTS).prop_map(|fragment| fragment.to_owned()),
        prop::collection::vec(prop::sample::select(BACKSLASH_FRAGMENTS), 2..=3)
            .prop_map(|fragments| fragments.concat()),
    ]
}

const MARKUP_TOKENS: &[&str] = &[
    "<math>",
    "</math>",
    "<mrow>",
    "</mrow>",
    "<mi>",
    "</mi>",
    "<mn>",
    "</mn>",
    "<mo>",
    "</mo>",
    "<m:oMath>",
    "</m:oMath>",
    "<m:r>",
    "</m:r>",
    "<m:t>",
    "</m:t>",
    "<m:f>",
    "</m:f>",
    "<",
    ">",
    "&",
    "&#xZZ;",
    "&#0;",
    "<!--",
    "]]>",
];

fn markup_input() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(MARKUP_TOKENS), 1..=6)
        .prop_map(|tokens| tokens.concat())
}

fn adversarial_input() -> impl Strategy<Value = String> {
    prop_oneof![
        1 => Just(String::new()),
        2 => nested_input(),
        2 => unbalanced_input(),
        2 => long_digit_input(),
        2 => backslash_input(),
        2 => markup_input(),
        2 => math_text(32),
    ]
}

/// Exercise both facade entry points and verify their shared envelope:
/// `parse` and `request` must agree, and every error carries `code` and
/// `message`. A panic in either call fails the enclosing test.
fn assert_envelopes(format: FacadeFormat, input: String) -> Result<(), String> {
    let context_input = input.clone();
    on_parser_stack(move || -> Result<(), String> {
        let response = plurimath::request(&json!({
            "op": "parse",
            "format": format.parse,
            "input": input,
            "options": {},
        }));
        let parsed = plurimath::parse(&input, format.parse);

        if response["abi_version"] != json!(1) {
            return Err(format!(
                "format {} input {input:?}: bad abi_version in {response}",
                format.parse
            ));
        }
        match response["ok"].as_bool() {
            Some(true) => {
                if !response.get("model").is_some_and(Value::is_object) {
                    return Err(format!(
                        "format {} input {input:?}: ok response without model: {response}",
                        format.parse
                    ));
                }
                match parsed {
                    Ok(model) => {
                        if model != response["model"] {
                            return Err(format!(
                                "format {} input {input:?}: parse and request models differ",
                                format.parse
                            ));
                        }
                    }
                    Err(error) => {
                        return Err(format!(
                            "format {} input {input:?}: request ok but parse Err: {error}",
                            format.parse
                        ));
                    }
                }
            }
            Some(false) => {
                let error = &response["error"];
                if !error.is_object() {
                    return Err(format!(
                        "format {} input {input:?}: error envelope is not an object: {response}",
                        format.parse
                    ));
                }
                if error["code"].as_str().is_none_or(str::is_empty) {
                    return Err(format!(
                        "format {} input {input:?}: error envelope without code: {response}",
                        format.parse
                    ));
                }
                if error["message"].as_str().is_none_or(str::is_empty) {
                    return Err(format!(
                        "format {} input {input:?}: error envelope without message: {response}",
                        format.parse
                    ));
                }
                match parsed {
                    Err(parse_error) => {
                        if parse_error != *error {
                            return Err(format!(
                                "format {} input {input:?}: parse error and request error differ: {parse_error} vs {error}",
                                format.parse
                            ));
                        }
                    }
                    Ok(model) => {
                        return Err(format!(
                            "format {} input {input:?}: request Err but parse Ok: {model}",
                            format.parse
                        ));
                    }
                }
            }
            None => {
                return Err(format!(
                    "format {} input {input:?}: ok is not boolean: {response}",
                    format.parse
                ));
            }
        }
        Ok(())
    })
    .map_err(|worker| {
        format!(
            "format {} input {context_input:?}: {worker}",
            format.parse
        )
    })?
}

/// Request-only envelope check for the deterministic named shapes.
fn assert_request_envelope(format: FacadeFormat, input: &str) -> Result<(), String> {
    let format_name = format.parse;
    let owned = input.to_owned();
    on_parser_stack(move || -> Result<(), String> {
        let response = plurimath::request(&json!({
            "op": "parse",
            "format": format_name,
            "input": owned,
            "options": {},
        }));
        if response["ok"] == true {
            if !response.get("model").is_some_and(Value::is_object) {
                return Err(format!("ok response without model: {response}"));
            }
            return Ok(());
        }
        let error = &response["error"];
        if error["code"].as_str().is_none_or(str::is_empty)
            || error["message"].as_str().is_none_or(str::is_empty)
        {
            return Err(format!("error envelope without code/message: {response}"));
        }
        Ok(())
    })?
}

// ---------------------------------------------------------------------------
// Round-trip expression strategies: well-formed, same-notation expressions
// for each format whose writer is lossless.
// ---------------------------------------------------------------------------

const LETTERS: &[char] = &['a', 'b', 'c', 'm', 'n', 'x', 'y', 'z'];
const ASCIIMATH_OPS: &[&str] = &["+", "-", "*", "/", "="];
const LATEX_OPS: &[&str] = &["+", "-", "\\cdot", "="];
const UNICODE_OPS: &[&str] = &["+", "-", "*", "/", "="];
const MATHML_OPS: &[&str] = &["+", "-", "="];
const OMML_OPS: &[&str] = &["+", "-", "="];

fn atom() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => prop::sample::select(LETTERS).prop_map(|letter| letter.to_string()),
        2 => (1u32..=99).prop_map(|n| n.to_string()),
        1 => (1u32..=9, 1u32..=9).prop_map(|(whole, fraction)| format!("{whole}.{fraction}")),
    ]
}

fn atoms() -> impl Strategy<Value = Vec<String>> {
    prop::collection::vec(atom(), 2..=3)
}

fn asciimath_expr() -> impl Strategy<Value = String> {
    (
        0u8..=6,
        prop::sample::select(ASCIIMATH_OPS),
        atoms(),
        2u32..=5,
    )
        .prop_map(|(kind, op, values, exponent)| match kind {
            0 => values[0].clone(),
            1 => format!("{}{}{}", values[0], op, values[1]),
            2 => format!("({}{}{})", values[0], op, values[1]),
            3 => format!("frac({})({})", values[0], values[1]),
            4 => format!("sqrt({})", values[0]),
            5 => format!("{}^{}", values[0], exponent),
            _ => format!("sin({})", values[0]),
        })
}

fn latex_expr() -> impl Strategy<Value = String> {
    (0u8..=6, prop::sample::select(LATEX_OPS), atoms(), 2u32..=5).prop_map(
        |(kind, op, values, exponent)| match kind {
            0 => values[0].clone(),
            1 => format!("{} {} {}", values[0], op, values[1]),
            2 => format!("\\frac{{{}}}{{{}}}", values[0], values[1]),
            3 => format!("\\sqrt{{{}}}", values[0]),
            4 => format!("{}^{{{}}}", values[0], exponent),
            5 => format!("\\sin({})", values[0]),
            _ => format!("\\left( {} + {} \\right)", values[0], values[1]),
        },
    )
}

fn unicode_expr() -> impl Strategy<Value = String> {
    (
        0u8..=6,
        prop::sample::select(UNICODE_OPS),
        atoms(),
        2u32..=5,
    )
        .prop_map(|(kind, op, values, exponent)| match kind {
            0 => values[0].clone(),
            1 => format!("{}{}{}", values[0], op, values[1]),
            2 => format!("({}{}{})", values[0], op, values[1]),
            3 => format!("{}/{}", values[0], values[1]),
            4 => format!("{}^{}", values[0], exponent),
            5 => format!("√{}", values[0]),
            _ => format!("{}={}", values[0], values[1]),
        })
}

fn mathml_atom() -> impl Strategy<Value = String> {
    prop_oneof![
        prop::sample::select(LETTERS).prop_map(|letter| format!("<mi>{letter}</mi>")),
        (1u32..=99).prop_map(|n| format!("<mn>{n}</mn>")),
    ]
}

fn mathml_expr() -> impl Strategy<Value = String> {
    (
        0u8..=5,
        prop::sample::select(MATHML_OPS),
        prop::collection::vec(mathml_atom(), 2..=3),
        2u32..=5,
    )
        .prop_map(|(kind, op, values, exponent)| {
            let body = match kind {
                0 => values[0].clone(),
                1 => format!("{}<mo>{}</mo>{}", values[0], op, values[1]),
                2 => format!("<mfrac>{}{}</mfrac>", values[0], values[1]),
                3 => format!("<msqrt>{}</msqrt>", values[0]),
                4 => format!("<msup>{}<mn>{exponent}</mn></msup>", values[0]),
                _ => format!("<mrow>{}<mo>{}</mo>{}</mrow>", values[0], op, values[1]),
            };
            format!("<math>{body}</math>")
        })
}

const OMML_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

fn omml_run(text: &str) -> String {
    format!("<m:r><m:t>{text}</m:t></m:r>")
}

fn omml_expr() -> impl Strategy<Value = String> {
    (0u8..=4, prop::sample::select(OMML_OPS), atoms()).prop_map(|(kind, op, values)| {
        let body = match kind {
            0 => omml_run(&values[0]),
            1 => format!(
                "{}{}{}",
                omml_run(&values[0]),
                omml_run(op),
                omml_run(&values[1])
            ),
            2 => format!(
                "<m:f><m:num>{}</m:num><m:den>{}</m:den></m:f>",
                omml_run(&values[0]),
                omml_run(&values[1])
            ),
            _ => format!(
                "<m:rad><m:radPr><m:degHide m:val=\"1\"/></m:radPr><m:deg/><m:e>{}</m:e></m:rad>",
                omml_run(&values[0])
            ),
        };
        format!("<m:oMath xmlns:m=\"{OMML_NS}\">{body}</m:oMath>")
    })
}

fn strip_input_string(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            fields.remove("input_string");
            for child in fields.values_mut() {
                strip_input_string(child);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(strip_input_string),
        _ => {}
    }
}

/// `parse -> render -> parse` with the same-notation writer leaves the model
/// unchanged (apart from provenance `input_string`) for lossless formats.
fn roundtrip(format: FacadeFormat, input: String) -> Result<(), String> {
    let writer = format
        .writer
        .ok_or_else(|| format!("{} has no lossless writer", format.parse))?;
    let context_input = input.clone();
    on_parser_stack(move || -> Result<(), String> {
        let model = plurimath::parse(&input, format.parse)
            .map_err(|error| format!("parse rejected generated input {input:?}: {error}"))?;
        let written = plurimath::writer::write(&model, writer, &json!({}))
            .map_err(|error| format!("writer {writer} rejected {input:?}: {error}"))?;
        let reparsed = plurimath::parse(&written, format.parse).map_err(|error| {
            format!(
                "writer {writer} output {written:?} did not reparse as {}: {error}",
                format.parse
            )
        })?;
        let mut left = model;
        let mut right = reparsed;
        strip_input_string(&mut left);
        strip_input_string(&mut right);
        if left != right {
            return Err(format!(
                "format {} input {input:?} written {written:?}: model changed on reparse\n  before: {left}\n  after:  {right}",
                format.parse
            ));
        }
        Ok(())
    })
    .map_err(|worker| {
        format!(
            "format {} input {context_input:?}: {worker}",
            format.parse
        )
    })?
}

// ---------------------------------------------------------------------------
// Properties
// ---------------------------------------------------------------------------

// A per-format proptest guarantees every supported format gets its share of
// cases while keeping the slow text stage parsers at a small case count.
macro_rules! envelope_proptest {
    ($name:ident, $format:expr, $cases:expr, $strategy:expr) => {
        proptest! {
            #![proptest_config(config($cases))]
            #[test]
            fn $name(input in $strategy) {
                if let Err(message) = assert_envelopes($format, input) {
                    prop_assert!(false, "{message}");
                }
            }
        }
    };
}

envelope_proptest!(
    arbitrary_utf8_asciimath_never_panics,
    ASCIIMATH,
    4,
    math_text(32)
);
envelope_proptest!(arbitrary_utf8_latex_never_panics, LATEX, 4, math_text(32));
envelope_proptest!(
    arbitrary_utf8_unicode_never_panics,
    UNICODE,
    4,
    math_text(32)
);
envelope_proptest!(arbitrary_utf8_typst_never_panics, TYPST, 32, math_text(32));
envelope_proptest!(
    arbitrary_utf8_mathml_never_panics,
    MATHML,
    32,
    math_text(32)
);
envelope_proptest!(arbitrary_utf8_omml_never_panics, OMML, 32, math_text(32));
envelope_proptest!(
    arbitrary_utf8_unitsml_never_panics,
    UNITSML,
    32,
    math_text(32)
);
envelope_proptest!(arbitrary_utf8_pma_never_panics, PMA, 32, math_text(32));

envelope_proptest!(
    adversarial_asciimath_never_panics,
    ASCIIMATH,
    4,
    adversarial_input()
);
envelope_proptest!(
    adversarial_latex_never_panics,
    LATEX,
    4,
    adversarial_input()
);
envelope_proptest!(
    adversarial_unicode_never_panics,
    UNICODE,
    4,
    adversarial_input()
);
envelope_proptest!(
    adversarial_typst_never_panics,
    TYPST,
    32,
    adversarial_input()
);
envelope_proptest!(
    adversarial_mathml_never_panics,
    MATHML,
    32,
    adversarial_input()
);
envelope_proptest!(adversarial_omml_never_panics, OMML, 32, adversarial_input());
envelope_proptest!(
    adversarial_unitsml_never_panics,
    UNITSML,
    32,
    adversarial_input()
);
envelope_proptest!(adversarial_pma_never_panics, PMA, 32, adversarial_input());

macro_rules! roundtrip_proptest {
    ($name:ident, $format:expr, $cases:expr, $strategy:expr) => {
        proptest! {
            #![proptest_config(config($cases))]
            #[test]
            fn $name(input in $strategy) {
                if let Err(message) = roundtrip($format, input) {
                    prop_assert!(false, "{message}");
                }
            }
        }
    };
}

roundtrip_proptest!(
    asciimath_expressions_roundtrip_losslessly,
    ASCIIMATH,
    3,
    asciimath_expr()
);
roundtrip_proptest!(
    latex_expressions_roundtrip_losslessly,
    LATEX,
    3,
    latex_expr()
);
roundtrip_proptest!(
    unicode_expressions_roundtrip_losslessly,
    UNICODE,
    3,
    unicode_expr()
);
roundtrip_proptest!(
    mathml_expressions_roundtrip_losslessly,
    MATHML,
    16,
    mathml_expr()
);
roundtrip_proptest!(omml_expressions_roundtrip_losslessly, OMML, 16, omml_expr());

#[test]
fn named_adversarial_shapes_keep_their_error_envelopes() {
    let long_digits = "1234567890".repeat(6) + ".5e9";
    let shapes = [
        ("empty", ""),
        ("deep parentheses", "((((((((((x))))))))))"),
        ("unbalanced delimiters", "([{([{[(([[{{"),
        ("very long digit run", long_digits.as_str()),
        ("lone backslashes", "\\\\\\\\"),
        ("partial frac keyword", "frac"),
        ("malformed markup", "<math><mrow><mi>x"),
    ];
    for format in FORMATS {
        for (name, input) in shapes {
            if let Err(message) = assert_request_envelope(*format, input) {
                panic!("{name} for {}: {message}", format.parse);
            }
        }
    }
}

#[test]
fn every_format_listed_is_covered() {
    let names: Vec<&str> = FORMATS.iter().map(|format| format.parse).collect();
    assert_eq!(
        names,
        [
            "asciimath",
            "latex",
            "unicode",
            "typst",
            "mathml",
            "omml",
            "unitsml",
            "pma"
        ]
    );
    let lossless: Vec<&str> = LOSSLESS_FORMATS.iter().map(|format| format.parse).collect();
    assert_eq!(
        lossless,
        ["asciimath", "latex", "unicode", "mathml", "omml"]
    );
}
