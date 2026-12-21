//! Round-3 LaTeX vocabulary and prefix-boundary coverage through the facade:
//! bare `~`, `\Upsilon`, `\bm`, `\emph`, `SYMBOL_ALIASES`, and commands that
//! extend `\left` or a stage-command prefix (`\leftarrow`, `\leftrightarrow`,
//! `\notin`, `\angle`, `\smashtimes`).
#![cfg(feature = "facade")]
use serde_json::json;

#[test]
fn round3_latex_vocabulary_and_prefix_boundaries_render() {
    let cases = [
        ("a~b", "mathml", "&#xa0;"),
        ("a~b", "latex", "a \\  b"),
        ("\\Upsilon", "mathml", "<mi>&#x3d2;</mi>"),
        ("\\Upsilon", "latex", "\\Upsilon"),
        ("\\Upsilon", "asciimath", "Upsilon"),
        ("\\Upsilon", "unicodemath", "ϒ"),
        ("\\bm{x}", "mathml", "bold-italic"),
        ("\\emph{y}", "mathml", "<mi>y</mi>"),
        ("\\angl", "mathml", "<mi>∠</mi>"),
        ("\\phase{a}", "mathml", "<mi>∡</mi>"),
        ("\\hdashline", "latex", "\\hline"),
        ("\\lvert x \\rvert", "mathml", "<mo>|</mo>"),
        ("x \\leftarrow y", "mathml", "&#x2190;"),
        ("x \\leftrightarrow y", "mathml", "&#x2194;"),
        ("x \\notin y", "mathml", "&#x2209;"),
        ("x \\angle y", "mathml", "&#x2220;"),
        ("x \\smashtimes y", "mathml", "&#x2a33;"),
    ];

    for (input, target, expected_fragment) in cases {
        let model = plurimath::parse(input, "latex")
            .unwrap_or_else(|err| panic!("parse failed for {input:?}: {err}"));
        let output = plurimath::writer::write(&model, target, &json!({}))
            .unwrap_or_else(|err| panic!("write({target}) failed for {input:?}: {err}"));
        assert!(
            output.contains(expected_fragment),
            "{input:?} -> {target}: expected {expected_fragment:?} in {output:?}"
        );
    }
}
