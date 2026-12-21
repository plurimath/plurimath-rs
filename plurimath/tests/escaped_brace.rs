#![cfg(feature = "facade")]
use plurimath::request;
use serde_json::{json, Value};

// plurimath 0.12.8: the LaTeX reader builds Paren::Lcurly for an escaped
// `\{`, as it always built Paren::Rcurly for `\}`; every writer then writes
// the brace, where the plain symbol carried the two-character escape.
#[test]
fn escaped_curly_brace_is_the_left_curly_paren() {
    let parsed: Value = request(&json!({"op":"parse","format":"latex","input":"\\{a\\}"}));
    assert_eq!(parsed["ok"], true, "{parsed}");
    let fenced = &parsed["model"]["fields"]["value"][0];
    assert_eq!(fenced["class"], "Math::Function::Fenced", "{parsed}");
    assert_eq!(
        fenced["fields"]["parameter_one"]["class"],
        "Math::Symbols::Paren::Lcurly"
    );
    assert_eq!(
        fenced["fields"]["parameter_three"]["class"],
        "Math::Symbols::Paren::Rcurly"
    );

    let write = |format: &str| -> String {
        let written: Value =
            request(&json!({"op":"write","format":format,"model":parsed["model"],"options":{}}));
        assert_eq!(written["ok"], true, "{written}");
        written["output"].as_str().unwrap().to_owned()
    };
    assert_eq!(write("asciimath"), "{a}");
    assert_eq!(write("latex"), "\\{ a \\}");
    assert_eq!(write("unicodemath"), "{a}");
    assert_eq!(write("html"), "<i>{</i>a<i>}</i>");
    assert!(write("mathml").contains("<mo>{</mo>"));
    let omml = write("omml");
    assert!(omml.contains("<m:begChr m:val=\"{\"/>"), "{omml}");
    assert!(omml.contains("<m:endChr m:val=\"}\"/>"), "{omml}");
    assert!(!omml.contains("\\{"), "{omml}");
}
