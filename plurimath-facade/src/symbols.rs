use serde_json::Value;
use std::sync::OnceLock;
pub fn tables() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut tables: Value = serde_json::from_str(include_str!("symbols.json"))
            .expect("source generated symbol data");
        // UpcaseUpsilon (plurimath#712): the generated symbols.json predates
        // this symbol class, so the writer and input entries are spliced in
        // once at init alongside UpcaseGamma.
        for (format, value) in [
            ("asciimath", serde_json::json!("Upsilon")),
            ("latex", serde_json::json!("\\Upsilon")),
            ("unicodemath", serde_json::json!("ϒ")),
            ("canonical", serde_json::json!("ϒ")),
            (
                "mathml",
                serde_json::json!({"tag": "mi", "text": "&#x3d2;"}),
            ),
            ("omml", serde_json::json!("&#x3d2;")),
            ("html", serde_json::json!("&#x3d2;")),
        ] {
            if let Some(map) = tables.get_mut(format).and_then(Value::as_object_mut) {
                map.entry("UpcaseUpsilon").or_insert(value);
            }
        }
        for (table, spellings) in [
            ("input", &["Upsilon", "&#x3d2;", "\"P{upUpsilon}\""][..]),
            ("latex_input", &["upUpsilon", "Upsilon", "&#x3d2;"][..]),
            (
                "unicode_input",
                &["Upsilon", "&#x3d2;", "\"P{upUpsilon}\""][..],
            ),
        ] {
            if let Some(map) = tables.get_mut(table).and_then(Value::as_object_mut) {
                for &spelling in spellings {
                    map.entry(spelling)
                        .or_insert_with(|| serde_json::json!("UpcaseUpsilon"));
                }
            }
        }
        tables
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
