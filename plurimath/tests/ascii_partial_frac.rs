#![cfg(feature = "facade")]
use serde_json::{json, Value};

// plurimath-rs#97: a partial AsciiMath `frac` capture (`frac`, `\frac`,
// `frac(1)`, `-mfrac+`) omits an operand. The source Ruby hash yields nil for
// the absent key and Frac accepts nil parameters; the Rust reader indexed the
// capture map directly and panicked with `no entry found for key`.
fn number(value: &str) -> Value {
    json!({
        "class": "Math::Number",
        "fields": {
            "base": null,
            "mini_sub_sized": false,
            "mini_sup_sized": false,
            "value": value,
        },
    })
}

fn symbol(class: &str, value: Option<&str>) -> Value {
    json!({"class": class, "fields": {"value": value}})
}

fn frac(parameter_one: Value, parameter_two: Value) -> Value {
    json!({
        "class": "Math::Function::Frac",
        "fields": {"parameter_one": parameter_one, "parameter_two": parameter_two},
    })
}

fn formula(input: &str, value: Vec<Value>) -> Value {
    json!({
        "class": "Math::Formula",
        "fields": {
            "displaystyle": true,
            "left_right_wrapper": true,
            "value": value,
            "input_string": input,
        },
    })
}

#[test]
fn partial_frac_captures_build_the_source_frac_with_nil_operands() {
    let cases = [
        (
            "frac",
            formula("frac", vec![frac(Value::Null, Value::Null)]),
        ),
        (
            "\\frac",
            formula(
                "\\frac",
                vec![
                    symbol("Math::Symbols::Backslash", None),
                    frac(Value::Null, Value::Null),
                ],
            ),
        ),
        (
            "frac(1)",
            formula("frac(1)", vec![frac(number("1"), Value::Null)]),
        ),
        (
            "-mfrac+",
            formula(
                "-mfrac+",
                vec![
                    symbol("Math::Symbols::Minus", None),
                    symbol("Math::Symbols::Symbol", Some("m")),
                    frac(symbol("Math::Symbols::Plus", None), Value::Null),
                ],
            ),
        ),
        (
            "fracfrac",
            formula(
                "fracfrac",
                vec![frac(frac(Value::Null, Value::Null), Value::Null)],
            ),
        ),
        (
            "\\frac{1}",
            formula(
                "\\frac{1}",
                vec![
                    symbol("Math::Symbols::Backslash", None),
                    frac(number("1"), Value::Null),
                ],
            ),
        ),
    ];
    for (input, expected) in cases {
        let parsed = plurimath::parse(input, "asciimath")
            .unwrap_or_else(|error| panic!("{input:?} should parse: {error}"));
        assert_eq!(parsed, expected, "parse {input:?}");
        let response = plurimath::request(&json!({
            "op": "parse",
            "format": "asciimath",
            "input": input,
            "options": {},
        }));
        assert_eq!(response["ok"], true, "request {input:?}: {response}");
        assert_eq!(response["model"], expected, "request {input:?}");
    }
}
