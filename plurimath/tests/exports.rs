#![cfg(all(feature = "facade", feature = "numeric"))]
use plurimath::{numeric, request, request_json};

#[test]
fn exposes_the_format_facade_at_the_crate_root() {
    let parsed = request_json(br#"{"op":"parse","format":"asciimath","input":"x+y"}"#);
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["model"]["class"], "Math::Formula");

    let written = request(&serde_json::json!({
        "op": "write",
        "format": "latex",
        "model": parsed["model"].clone(),
        "options": {},
    }));
    assert_eq!(written["ok"], true);
    assert!(written["output"]
        .as_str()
        .is_some_and(|out| !out.is_empty()));
}

#[test]
fn exposes_the_numeric_kernel_as_a_module() {
    let wire = numeric::evaluate_json(
        r#"{"schema":"plurimath.evaluate.numeric/1","ast":{"type":"number","text":"2.10"}}"#,
    );
    assert!(wire.contains("\"ok\":true"), "{wire}");
}

#[test]
fn facade_and_numeric_modules_are_named() {
    let parsed = plurimath::facade::parse("x+y", "asciimath").unwrap();
    assert_eq!(parsed["class"], "Math::Formula");
}
