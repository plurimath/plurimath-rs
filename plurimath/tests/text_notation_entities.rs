#![cfg(feature = "facade")]
use plurimath::request;
use serde_json::{json, Value};

fn write(input: &str, format: &str) -> String {
    let parsed: Value = request(&json!({"op":"parse","format":"mathml","input":input}));
    assert_eq!(parsed["ok"], true, "{parsed}");
    let written: Value =
        request(&json!({"op":"write","format":format,"model":parsed["model"],"options":{}}));
    assert_eq!(written["ok"], true, "{written}");
    written["output"].as_str().unwrap().to_owned()
}

// plurimath#683: the markup readers keep a token's text as entity references
// so the symbol tables match, and the LaTeX and AsciiMath writers take the
// characters where they wrote the references. The MathML, HTML, OMML and
// UnicodeMath writers are as they were.
#[test]
fn markup_tokens_reach_the_text_notations_as_characters() {
    let cases = [
        ("<math><mi>°C</mi></math>", "°C", "°C", "°C", "&#xb0;C"),
        ("<math><mi>é</mi></math>", "é", "é", "é", "&#xe9;"),
        (
            "<math><mi>αβ</mi></math>",
            "αβ",
            "αβ",
            "αβ",
            "&#x3b1;&#x3b2;",
        ),
        (
            "<math><mtext>°</mtext></math>",
            "\"°\"",
            "\\text{°}",
            "\"°\"",
            "&#xb0;",
        ),
        (
            "<math><mtext>ãb</mtext></math>",
            "\"ãb\"",
            "\\text{ãb}",
            "\"ãb\"",
            "&#xe3;b",
        ),
    ];
    for (input, asciimath, latex, unicodemath, html) in cases {
        assert_eq!(write(input, "asciimath"), asciimath, "{input}");
        assert_eq!(write(input, "latex"), latex, "{input}");
        assert_eq!(write(input, "unicodemath"), unicodemath, "{input}");
        assert_eq!(write(input, "html"), html, "{input}");
        assert!(
            !write(input, "asciimath").contains("&#x") && !write(input, "latex").contains("&#x"),
            "{input}"
        );
    }
    assert!(write("<math><mi>°C</mi></math>", "mathml").contains("<mi>&#xb0;C</mi>"));
    assert!(write("<math><mtext>°</mtext></math>", "mathml").contains("<mtext>&#xb0;</mtext>"));
    assert!(write("<math><mi>°C</mi></math>", "omml").contains("<m:t>&#xb0;C</m:t>"));
}

// A unit is read through MathML, so its symbol reaches the text notations the
// same way: `25.00 \mathrm{°C}` and `30 rm(µm)`, not the references.
#[test]
fn unit_symbols_reach_the_text_notations_as_characters() {
    for (input, format, expected) in [
        ("25.00 \"unitsml(degC)\"", "latex", "25.00 \\mathrm{°C}"),
        ("25.00 \"unitsml(degC)\"", "asciimath", "25.00 rm(°C)"),
        ("30 \"unitsml(um)\"", "latex", "30 \\mathrm{µm}"),
        ("30 \"unitsml(um)\"", "asciimath", "30 rm(µm)"),
    ] {
        let parsed: Value = request(&json!({"op":"parse","format":"asciimath","input":input}));
        assert_eq!(parsed["ok"], true, "{parsed}");
        let written: Value =
            request(&json!({"op":"write","format":format,"model":parsed["model"],"options":{}}));
        assert_eq!(written["ok"], true, "{written}");
        assert_eq!(written["output"], expected, "{input} {format}");
    }
}
