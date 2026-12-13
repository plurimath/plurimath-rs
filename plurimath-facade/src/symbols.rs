use serde_json::Value;
use std::sync::OnceLock;
pub fn tables() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("symbols.json")).expect("source generated symbol data")
    })
}
pub fn symbol(text: &str) -> Value {
    if let Some(id) = tables()["input"][text].as_str() {
        crate::model::node(
            &format!("Math::Symbols::{id}"),
            serde_json::json!({"value":null}),
        )
    } else {
        crate::model::node("Math::Symbols::Symbol", serde_json::json!({"value":text}))
    }
}

/// Format-specific source lookup; avoid merging namespaces into AsciiMath.
///
/// The LaTeX reader's symbol aliases (Plurimath::Latex::Utility::SYMBOL_ALIASES):
/// spellings the symbol table has no class for, and the spelling that resolves.
/// `\angl`, `\phase`, `\not` and `\Upsilon` carry their glyphs; `\hdashline`
/// reads as `\hline`; the bare `~` is the non-breaking space.
pub fn symbol_for(text: &str, format: &str) -> Value {
    let key = match format {
        "latex" => "latex_input",
        "unicode" | "unicodemath" => "unicode_input",
        _ => "input",
    };
    let normalized =
        text.trim_matches(|c| matches!(c, '\0' | '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' '));
    if format == "latex" {
        if let Some(resolved) = latex_alias(normalized) {
            return resolved;
        }
    }
    if let Some(id) = tables()[key][normalized].as_str() {
        crate::model::node(
            &format!("Math::Symbols::{id}"),
            serde_json::json!({"value":null}),
        )
    } else {
        crate::model::node("Math::Symbols::Symbol", serde_json::json!({"value":text}))
    }
}

/// The LaTeX symbol aliases, as `Plurimath::Latex::Utility::SYMBOL_ALIASES` maps
/// them (None stands for the Ruby nil that carries the glyph as its value).
fn latex_alias(normalized: &str) -> Option<Value> {
    match normalized {
        // \Upsilon: the stage spelling of the capital upsilon glyph (U+03D2),
        // a symbol class of its own, as UpcaseGamma is for \Gamma.
        "Upsilon" => Some(crate::model::node(
            "Math::Symbols::UpcaseUpsilon",
            serde_json::json!({"value":null}),
        )),
        // The symbol-table spellings the latex_input index lacks: a match
        // resolves to the class the spelling's glyph resolves to.
        "lvert" | "rvert" => Some(symbol_for("|", "latex")),
        "hdashline" => Some(symbol_for("hline", "latex")),
        "angl" => Some(plain_symbol("∠")),
        "phase" => Some(plain_symbol("∡")),
        "not" => Some(plain_symbol("̸")),
        "~" => Some(symbol_for("&#xa0;", "latex")),
        _ => None,
    }
}

fn plain_symbol(glyph: &str) -> Value {
    crate::model::node("Math::Symbols::Symbol", serde_json::json!({"value":glyph}))
}
