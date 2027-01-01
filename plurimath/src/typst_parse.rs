//! Typst math notation reader: Typst math source -> the source common-node wire.
//!
//! The reader follows Typst's math grammar (`typst-syntax`'s `math_expr_prec`):
//! a sequence of expressions built from atoms with attachment operators (`_`,
//! `^`, `'`), the fraction slash `/`, the postfix factorial `!`, prefix roots
//! (`√`, `∛`, `∜`), delimited groups, math shorthand tokens (`->`, `<=`, `!=`,
//! `...`, ...) and math function calls (`frac(a, b)`, `mat(1, 2; 3, 4)`, ...).
//! Like Typst, the slash and attachment operands are de-parenthesized one
//! round-paren level (`x^(i+1)` and `(a+b)/c` carry their operands without the
//! grouping parens; nesting `((i+1))` keeps one pair).
//!
//! The output is the same source common model the other readers produce: the
//! `{class, fields}` nodes of `plurimath::model`. Mapping notes:
//!
//! * Delimited groups `(...)`, `[...]`, `{...}`, `⟨...⟩`, `⌊...⌋`, `⌈...⌉`,
//!   `⟦...⟧` become `Math::Function::Fenced` with the corresponding
//!   `Math::Symbols::Paren::*` delimiters; bare `|...|` is two
//!   `Math::Symbols::Paren::Vert` tokens, as the LaTeX reader builds it.
//! * `sum`, `product`, `integral`, `integral.cont` (and the `∑`, `∏`, `∫`,
//!   `∮` glyphs) are `Math::Function::Sum`/`Prod`/`Int`/`Oint` with their
//!   lower and upper limits in `parameter_one`/`parameter_two`. Typst has no
//!   syntactic operand of a large operator, so `parameter_three` stays null
//!   and following terms stay in the row (the rendered result is the same).
//! * `abs`, `norm`, `floor`, `ceil` become `Fenced` groups with the matching
//!   fences, the shape the LaTeX reader produces for `\left|...\right|`,
//!   `\lfloor...\rfloor` and `\lceil...\rceil`.
//! * `mat` is `Math::Function::Table::Pmatrix` by default (Typst's default
//!   delimiter pair is `("(", ")")`), `Table::Bmatrix` for `delim: "["`,
//!   `Table::Vmatrix` for bars and `Table::Matrix` for `delim: none` or any
//!   other pair. `cases` is `Table::Cases` with its default brace pair.
//!   `vec(...)` with several arguments is a column vector (the same table
//!   with one column); with a single argument it is the `Vec` accent, as the
//!   LaTeX `\vec` reader produces.
//! * `lr(...)` keeps the group's own delimiters when its argument is one
//!   delimited group, and otherwise takes the first and last argument tokens
//!   as its fences when both are delimiters.
//! * `lim`, `inf`, `log` carry their limits/base in `parameter_one`/
//!   `parameter_two`; the other named operators (`sin`, `cos`, ...) bind the
//!   following term as `parameter_one`, matching the LaTeX reader's shape.
//!   Operator words with no common-model function class (`sup`, `arg`, `im`,
//!   `mod`, ...) cross as upright `Math::Function::Text`.
//! * `upright`/`italic`/`bold`/... are `Math::Function::FontStyle::*` nodes
//!   with the MathML variant spelling in `parameter_two`; `display`/`inline`/
//!   `script`/`sscript` carry the size command spelling.
//! * `space`/`thin`/`med`/`thick`/`quad`/`wide` are the source's space symbol
//!   classes.
//! * A `#` embedded code expression in the math body is refused with an
//!   unported-capability error; embedded code in a named argument value
//!   (`size: #50%`) is skipped with the argument. Unknown function names that
//!   Typst itself defines (`highlight`, `color`, ...) refuse the same way.
//!   Unknown plain identifiers split into single-letter symbols, the way the
//!   LaTeX reader reads an unbraced run of letters.

use crate::model::{formula, node, number};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Deepest expression nesting the recursive-descent reader accepts. Kept
/// small enough that the default test-thread stack holds the recursion in an
/// unoptimized build.
const MAX_DEPTH: usize = 64;
/// Most primes one `'` run may expand to.
const MAX_PRIMES: usize = 64;

/// Parse a Typst math expression into the source common model.
///
/// `input` may carry one surrounding pair of `$` equation delimiters; the
/// expression inside is read. `options` follows the facade's parse-option
/// contract (only `{}` or `null` is accepted for Typst).
pub fn parse(input: &str, options: &Value) -> Result<Value, Value> {
    crate::parse_options::normalize("typst", Some(options).filter(|o| !o.is_null()))?;
    let leading = input.len() - input.trim_start().len();
    let trailing = input.len() - input.trim_end().len();
    let mut start = leading;
    let mut end = input.len() - trailing;
    if end >= start + 2 && input[start..].starts_with('$') && input[start..end].ends_with('$') {
        start += 1;
        end -= 1;
    }
    let tokens = lex(input, start, end).map_err(ParseError::into_json)?;
    let mut parser = Parser::new(tokens);
    let values = parser
        .parse_sequence(Stops::default())
        .map_err(ParseError::into_json)?;
    if !parser.at_eof() {
        return Err(parser
            .syntax("unexpected trailing input", parser.peek().start)
            .into_json());
    }
    let mut model = formula(values);
    model["fields"]["input_string"] = json!(input);
    Ok(model)
}

#[derive(Debug)]
struct ParseError {
    code: &'static str,
    message: String,
    offset: Option<usize>,
    resource: Option<(u32, u32)>,
}

impl ParseError {
    fn syntax(message: impl Into<String>, offset: usize) -> Self {
        Self {
            code: "PARSE_ERROR",
            message: message.into(),
            offset: Some(offset),
            resource: None,
        }
    }
    fn unported(message: impl Into<String>) -> Self {
        Self {
            code: "unported_capability",
            message: message.into(),
            offset: None,
            resource: None,
        }
    }
    fn resource(message: impl Into<String>, depth: usize, max_depth: usize) -> Self {
        Self {
            code: "resource_limit",
            message: message.into(),
            offset: None,
            resource: Some((depth as u32, max_depth as u32)),
        }
    }
    fn into_json(self) -> Value {
        let mut value = json!({"code": self.code, "message": self.message});
        if let Some(offset) = self.offset {
            value["byte_offset"] = json!(offset);
            value["offset_policy"] = json!("caller_utf8_bytes_when_reported");
        }
        if let Some((depth, max_depth)) = self.resource {
            value["resource"] = json!({
                "kind": "recursion_limit",
                "depth": depth,
                "max_depth": max_depth,
            });
        }
        value
    }
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Ident(String),
    Number(String),
    Text(String),
    Symbol(String),
    Open(char),
    Close(char),
    Comma,
    Semicolon,
    Colon,
    Amp,
    Slash,
    Hat,
    Underscore,
    Primes(usize),
    Bang,
    Linebreak,
    Hash,
    Eof,
}

#[derive(Clone, Debug)]
struct Token {
    kind: Kind,
    start: usize,
    end: usize,
    space_before: bool,
}

fn token(kind: Kind, start: usize, end: usize, space_before: bool) -> Token {
    Token {
        kind,
        start,
        end,
        space_before,
    }
}

/// Typst's math shorthand tokens (`typst-syntax` `MathShorthand::LIST`),
/// longest first so a greedy prefix match consumes the right token.
const SHORTHANDS: &[(&str, &str)] = &[
    ("<-->", "⟷"),
    ("<==>", "⟺"),
    ("...", "…"),
    ("-->", "⟶"),
    ("|->", "↦"),
    (">->", "↣"),
    ("->>", "↠"),
    ("<--", "⟵"),
    ("<-<", "↢"),
    ("<<-", "↞"),
    ("<->", "↔"),
    ("~~>", "⟿"),
    ("<~~", "⬳"),
    ("::=", "⩴"),
    ("<<<", "⋘"),
    (">>>", "⋙"),
    ("==>", "⟹"),
    ("<==", "⟸"),
    ("<=>", "⇔"),
    ("|=>", "⤇"),
    ("~>", "⇝"),
    ("<~", "⇜"),
    ("=>", "⇒"),
    ("<=", "≤"),
    (">=", "≥"),
    ("->", "→"),
    ("<-", "←"),
    ("!=", "≠"),
    (":=", "≔"),
    ("=:", "≕"),
    ("<<", "≪"),
    (">>", "≫"),
    ("[|", "⟦"),
    ("|]", "⟧"),
    ("||", "‖"),
    ("-", "−"),
    ("*", "∗"),
    ("~", "∼"),
];

fn shorthand(rest: &str) -> Option<(&'static str, &'static str)> {
    SHORTHANDS
        .iter()
        .find(|(text, _)| rest.starts_with(text))
        .copied()
}

fn is_id_start(c: char) -> bool {
    c.is_alphabetic()
}

fn is_id_continue(c: char) -> bool {
    c.is_alphanumeric() && c != '_'
}

fn is_opening_delim(c: char) -> bool {
    matches!(
        c,
        '(' | '[' | '{' | '⟨' | '〈' | '⌊' | '⌈' | '⟦' | '⟮' | '⦃' | '⦇' | '⦅'
    )
}

fn is_closing_delim(c: char) -> bool {
    matches!(
        c,
        ')' | ']' | '}' | '⟩' | '〉' | '⌋' | '⌉' | '⟧' | '⟯' | '⦄' | '⦈' | '⦆'
    )
}

fn is_delimiter_glyph(c: char) -> bool {
    matches!(
        c,
        '(' | ')'
            | '['
            | ']'
            | '{'
            | '}'
            | '|'
            | '‖'
            | '⟨'
            | '⟩'
            | '〈'
            | '〉'
            | '⌊'
            | '⌋'
            | '⌈'
            | '⌉'
            | '⟦'
            | '⟧'
    )
}

fn eat_digits(src: &str, mut j: usize, end: usize) -> usize {
    while j < end {
        match src[j..end].chars().next() {
            Some(c) if c.is_ascii_digit() => j += 1,
            _ => break,
        }
    }
    j
}

fn lex_string(src: &str, start: usize, end: usize) -> Result<(String, usize), ParseError> {
    let mut out = String::new();
    let mut j = start + 1;
    loop {
        let Some(ch) = src[j..end].chars().next() else {
            return Err(ParseError::syntax("unclosed string", start));
        };
        j += ch.len_utf8();
        match ch {
            '"' => return Ok((out, j)),
            '\\' => {
                let Some(esc) = src[j..end].chars().next() else {
                    return Err(ParseError::syntax("unclosed string escape", start));
                };
                j += esc.len_utf8();
                match esc {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    '\'' => out.push('\''),
                    'u' => {
                        if !src[j..end].starts_with('{') {
                            return Err(ParseError::syntax("invalid Unicode escape", start));
                        }
                        j += 1;
                        let Some(close) = src[j..end].find('}') else {
                            return Err(ParseError::syntax("unclosed Unicode escape", start));
                        };
                        let Some(c) = u32::from_str_radix(&src[j..j + close], 16)
                            .ok()
                            .and_then(char::from_u32)
                        else {
                            return Err(ParseError::syntax("invalid Unicode escape", start));
                        };
                        out.push(c);
                        j += close + 1;
                    }
                    other => {
                        return Err(ParseError::syntax(
                            format!("invalid string escape `\\{other}`"),
                            start,
                        ))
                    }
                }
            }
            other => out.push(other),
        }
    }
}

fn lex(src: &str, start: usize, end: usize) -> Result<Vec<Token>, ParseError> {
    let mut tokens = Vec::new();
    let mut i = start;
    let mut spaced = false;
    while i < end {
        let rest = &src[i..end];
        let c = rest.chars().next().unwrap();
        if c.is_whitespace() {
            i += c.len_utf8();
            spaced = true;
            continue;
        }
        if rest.starts_with("//") {
            i = match rest.find('\n') {
                Some(k) => i + k + 1,
                None => end,
            };
            spaced = true;
            continue;
        }
        if let Some(comment) = rest.strip_prefix("/*") {
            let Some(k) = comment.find("*/") else {
                return Err(ParseError::syntax("unclosed comment", i));
            };
            i = i + 2 + k + 2;
            spaced = true;
            continue;
        }
        let token_start = i;
        if c == '\\' {
            let after = &src[i + 1..end];
            if after.is_empty() {
                i += 1;
                tokens.push(token(Kind::Linebreak, token_start, i, spaced));
                spaced = false;
                continue;
            }
            let next = after.chars().next().unwrap();
            if next.is_whitespace() {
                i += 1;
                tokens.push(token(Kind::Linebreak, token_start, i, spaced));
                spaced = false;
                continue;
            }
            if let Some(hex_rest) = after.strip_prefix("u{") {
                let Some(close) = hex_rest.find('}') else {
                    return Err(ParseError::syntax("unclosed Unicode escape", token_start));
                };
                let Some(ch) = u32::from_str_radix(&hex_rest[..close], 16)
                    .ok()
                    .and_then(char::from_u32)
                else {
                    return Err(ParseError::syntax("invalid Unicode escape", token_start));
                };
                i = i + 1 + 2 + close + 1;
                tokens.push(token(Kind::Symbol(ch.to_string()), token_start, i, spaced));
                spaced = false;
                continue;
            }
            i += 1 + next.len_utf8();
            tokens.push(token(
                Kind::Symbol(next.to_string()),
                token_start,
                i,
                spaced,
            ));
            spaced = false;
            continue;
        }
        if let Some((text, glyph)) = shorthand(rest) {
            i += text.len();
            tokens.push(token(
                Kind::Symbol(glyph.to_string()),
                token_start,
                i,
                spaced,
            ));
            spaced = false;
            continue;
        }
        if c == '"' {
            let (value, next_index) = lex_string(src, i, end)?;
            i = next_index;
            tokens.push(token(Kind::Text(value), token_start, i, spaced));
            spaced = false;
            continue;
        }
        if c == '\'' {
            let mut j = i;
            while j < end && src[j..end].starts_with('\'') {
                j += 1;
            }
            let count = j - i;
            i = j;
            tokens.push(token(Kind::Primes(count), token_start, i, spaced));
            spaced = false;
            continue;
        }
        if c.is_ascii_digit() {
            let mut j = eat_digits(src, i, end);
            let after = &src[j..end];
            if let Some(frac) = after.strip_prefix('.') {
                if frac.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
                    j = eat_digits(src, j + 1, end);
                }
            }
            let text = src[i..j].to_string();
            i = j;
            tokens.push(token(Kind::Number(text), token_start, i, spaced));
            spaced = false;
            continue;
        }
        if is_id_start(c) {
            let mut j = i;
            loop {
                while let Some(ch) = src[j..end].chars().next() {
                    if is_id_continue(ch) {
                        j += ch.len_utf8();
                    } else {
                        break;
                    }
                }
                let rest = &src[j..end];
                if let Some(after_dot) = rest.strip_prefix('.') {
                    if after_dot.chars().next().is_some_and(is_id_start) {
                        j += 1;
                        continue;
                    }
                }
                break;
            }
            let text = src[i..j].to_string();
            i = j;
            tokens.push(token(Kind::Ident(text), token_start, i, spaced));
            spaced = false;
            continue;
        }
        let (kind, len) = match c {
            '(' => (Kind::Open('('), 1),
            ')' => (Kind::Close(')'), 1),
            '[' => (Kind::Open('['), 1),
            ']' => (Kind::Close(']'), 1),
            '{' => (Kind::Open('{'), 1),
            '}' => (Kind::Close('}'), 1),
            ',' => (Kind::Comma, 1),
            ';' => (Kind::Semicolon, 1),
            ':' => (Kind::Colon, 1),
            '&' => (Kind::Amp, 1),
            '/' => (Kind::Slash, 1),
            '^' => (Kind::Hat, 1),
            '_' => (Kind::Underscore, 1),
            '!' => (Kind::Bang, 1),
            '#' => (Kind::Hash, 1),
            '$' => {
                return Err(ParseError::syntax(
                    "unexpected `$` inside a Typst math expression",
                    token_start,
                ))
            }
            ch if is_opening_delim(ch) => (Kind::Open(ch), ch.len_utf8()),
            ch if is_closing_delim(ch) => (Kind::Close(ch), ch.len_utf8()),
            ch => (Kind::Symbol(ch.to_string()), ch.len_utf8()),
        };
        i += len;
        tokens.push(token(kind, token_start, i, spaced));
        spaced = false;
    }
    tokens.push(Token {
        kind: Kind::Eof,
        start: end,
        end,
        space_before: spaced,
    });
    Ok(tokens)
}

// ---------------------------------------------------------------------------
// Symbol resolution
// ---------------------------------------------------------------------------

/// The Typst math symbol names this reader resolves (`sym` module entries
/// from `typst/codex` `sym.txt`, with a bare name defaulting to its first
/// variant), sorted by name for binary search.
const TYPST_SYMBOLS: &[(&str, &str)] = &[
    ("AA", "𝔸"),
    ("Alpha", "Α"),
    ("Beta", "Β"),
    ("CC", "ℂ"),
    ("Chi", "Χ"),
    ("Delta", "Δ"),
    ("Epsilon", "Ε"),
    ("Eta", "Η"),
    ("Gamma", "Γ"),
    ("Im", "ℑ"),
    ("Iota", "Ι"),
    ("Kappa", "Κ"),
    ("Lambda", "Λ"),
    ("Mu", "Μ"),
    ("NN", "ℕ"),
    ("Nu", "Ν"),
    ("Omega", "Ω"),
    ("Omicron", "Ο"),
    ("Phi", "Φ"),
    ("Pi", "Π"),
    ("Psi", "Ψ"),
    ("QQ", "ℚ"),
    ("RR", "ℝ"),
    ("Re", "ℜ"),
    ("Rho", "Ρ"),
    ("Sigma", "Σ"),
    ("Tau", "Τ"),
    ("Theta", "Θ"),
    ("Upsilon", "Υ"),
    ("Xi", "Ξ"),
    ("ZZ", "ℤ"),
    ("Zeta", "Ζ"),
    ("acute", "´"),
    ("aleph", "א"),
    ("alpha", "α"),
    ("and", "∧"),
    ("angle", "∠"),
    ("approx", "≈"),
    ("approx.eq", "≊"),
    ("approx.not", "≉"),
    ("arrow", "→"),
    ("arrow.l", "←"),
    ("arrow.l.bar", "↤"),
    ("arrow.l.double", "⇐"),
    ("arrow.l.double.long", "⟸"),
    ("arrow.l.hook", "↩"),
    ("arrow.l.long", "⟵"),
    ("arrow.l.r", "↔"),
    ("arrow.l.r.double", "⇔"),
    ("arrow.l.r.long", "⟷"),
    ("arrow.l.squiggly", "⇜"),
    ("arrow.r", "→"),
    ("arrow.r.bar", "↦"),
    ("arrow.r.double", "⇒"),
    ("arrow.r.double.long", "⟹"),
    ("arrow.r.double.long.bar", "⟾"),
    ("arrow.r.double.not", "⇏"),
    ("arrow.r.hook", "↪"),
    ("arrow.r.long", "⟶"),
    ("arrow.r.not", "↛"),
    ("arrow.r.squiggly", "⇝"),
    ("arrow.r.tail", "↣"),
    ("arrow.r.triple", "⇛"),
    ("arrow.r.twohead", "↠"),
    ("ast.op", "∗"),
    ("asymp", "≍"),
    ("bar", "|"),
    ("bar.v", "|"),
    ("bar.v.double", "‖"),
    ("beta", "β"),
    ("bot", "⊥"),
    ("breve", "˘"),
    ("bullet", "•"),
    ("caron", "ˇ"),
    ("checkmark", "✓"),
    ("chi", "χ"),
    ("circle.stroked.tiny", "∘"),
    ("colon.double.eq", "⩴"),
    ("colon.eq", "≔"),
    ("compose", "∘"),
    ("dagger", "†"),
    ("dagger.double", "‡"),
    ("degree", "°"),
    ("delta", "δ"),
    ("diaer", "¨"),
    ("div", "÷"),
    ("divides", "∣"),
    ("dot", "⋅"),
    ("dot.c", "·"),
    ("dot.double", "¨"),
    ("dot.o", "⊙"),
    ("dot.o.big", "⨀"),
    ("dot.op", "⋅"),
    ("dot.quad", "⃜"),
    ("dot.triple", "⃛"),
    ("dots.down", "⋱"),
    ("dots.h", "…"),
    ("dots.h.c", "⋯"),
    ("dots.up", "⋰"),
    ("dots.v", "⋮"),
    ("ell", "ℓ"),
    ("emptyset", "∅"),
    ("epsilon", "ε"),
    ("epsilon.alt", "ϵ"),
    ("eq", "="),
    ("eq.colon", "≕"),
    ("eq.def", "≝"),
    ("eq.not", "≠"),
    ("equiv", "≡"),
    ("equiv.not", "≢"),
    ("eta", "η"),
    ("exists", "∃"),
    ("exists.not", "∄"),
    ("forall", "∀"),
    ("gamma", "γ"),
    ("gradient", "∇"),
    ("grave", "`"),
    ("gt", ">"),
    ("gt.approx", "⪆"),
    ("gt.double", "≫"),
    ("gt.eq", "≥"),
    ("gt.eq.not", "≱"),
    ("gt.eq.slant", "⩾"),
    ("gt.tilde", "≳"),
    ("hat", "^"),
    ("in", "∈"),
    ("in.not", "∉"),
    ("in.rev", "∋"),
    ("in.rev.not", "∌"),
    ("infinity", "∞"),
    ("integral", "∫"),
    ("integral.cont", "∮"),
    ("integral.double", "∬"),
    ("integral.triple", "∭"),
    ("inter", "∩"),
    ("inter.big", "⋂"),
    ("inter.dot", "⩀"),
    ("iota", "ι"),
    ("kappa", "κ"),
    ("lambda", "λ"),
    ("lt", "<"),
    ("lt.approx", "⪅"),
    ("lt.double", "≪"),
    ("lt.eq", "≤"),
    ("lt.eq.not", "≰"),
    ("lt.eq.slant", "⩽"),
    ("lt.tilde", "≲"),
    ("macron", "¯"),
    ("minus", "−"),
    ("minus.o", "⊖"),
    ("minus.plus", "∓"),
    ("models", "⊧"),
    ("mu", "μ"),
    ("nabla", "∇"),
    ("not", "¬"),
    ("nothing", "∅"),
    ("nu", "ν"),
    ("omega", "ω"),
    ("omicron", "ο"),
    ("oo", "∞"),
    ("or", "∨"),
    ("parallel", "∥"),
    ("partial", "∂"),
    ("perp", "⟂"),
    ("phi", "φ"),
    ("phi.alt", "ϕ"),
    ("pi", "π"),
    ("pi.alt", "ϖ"),
    ("planck", "ħ"),
    ("plus", "+"),
    ("plus.minus", "±"),
    ("plus.o", "⊕"),
    ("prec", "≺"),
    ("prime", "′"),
    ("prime.double", "″"),
    ("prime.triple", "‴"),
    ("product", "∏"),
    ("prop", "∝"),
    ("psi", "ψ"),
    ("rho", "ρ"),
    ("rho.alt", "ϱ"),
    ("sigma", "σ"),
    ("sigma.alt", "ς"),
    ("square.filled", "■"),
    ("square.stroked", "□"),
    ("star", "⋆"),
    ("subset", "⊂"),
    ("subset.double", "⋐"),
    ("subset.eq", "⊆"),
    ("subset.eq.not", "⊈"),
    ("subset.not", "⊄"),
    ("succ", "≻"),
    ("sum", "∑"),
    ("supset", "⊃"),
    ("supset.double", "⋑"),
    ("supset.eq", "⊇"),
    ("supset.eq.not", "⊉"),
    ("supset.not", "⊅"),
    ("tack.l", "⊣"),
    ("tack.r", "⊢"),
    ("tau", "τ"),
    ("theta", "θ"),
    ("theta.alt", "ϑ"),
    ("tilde", "∼"),
    ("tilde.eq", "≃"),
    ("tilde.equiv", "≅"),
    ("tilde.op", "∼"),
    ("times", "×"),
    ("times.o", "⊗"),
    ("top", "⊤"),
    ("triangle.stroked.t", "△"),
    ("union", "∪"),
    ("union.big", "⋃"),
    ("union.dot", "⊍"),
    ("upsilon", "υ"),
    ("without", "∖"),
    ("xi", "ξ"),
    ("xor", "⊕"),
    ("zeta", "ζ"),
];

fn typst_symbol_glyph(name: &str) -> Option<&'static str> {
    TYPST_SYMBOLS
        .binary_search_by(|(probe, _)| probe.cmp(&name))
        .ok()
        .map(|at| TYPST_SYMBOLS[at].1)
}

/// The source symbol class whose canonical glyph is `glyph`: the
/// `symbols.json` canonical table in source order (first class wins).
fn canonical_class(glyph: &str) -> Option<&'static str> {
    static INDEX: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    let index = INDEX.get_or_init(|| {
        let mut map = HashMap::new();
        if let Some(canonical) = crate::symbols::tables()["canonical"].as_object() {
            for (class, value) in canonical {
                if let Some(glyph) = value.as_str() {
                    map.entry(glyph).or_insert(class.as_str());
                }
            }
        }
        map
    });
    index.get(glyph).copied()
}

fn glyph_for_class(class: &str) -> Option<String> {
    crate::symbols::tables()["canonical"]
        .as_object()
        .and_then(|canonical| canonical.get(class))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

fn symbol_node(glyph: &str) -> Value {
    match canonical_class(glyph) {
        Some(class) => node(&format!("Math::Symbols::{class}"), json!({"value": null})),
        None => node("Math::Symbols::Symbol", json!({"value": glyph})),
    }
}

fn symbol_class_node(class: &str) -> Value {
    node(&format!("Math::Symbols::{class}"), json!({"value": null}))
}

fn paren_node(name: &str) -> Value {
    node(
        &format!("Math::Symbols::Paren::{name}"),
        json!({"value": null}),
    )
}

fn delimiter_node_from_char(c: char) -> Value {
    match c {
        '(' => paren_node("Lround"),
        ')' => paren_node("Rround"),
        '[' => paren_node("Lsquare"),
        ']' => paren_node("Rsquare"),
        '{' => paren_node("Lcurly"),
        '}' => paren_node("Rcurly"),
        '|' => paren_node("Vert"),
        '‖' => paren_node("Norm"),
        '⟨' | '〈' => paren_node("Langle"),
        '⟩' | '〉' => paren_node("Rangle"),
        '⌊' => paren_node("Lfloor"),
        '⌋' => paren_node("Rfloor"),
        '⌈' => paren_node("Lceil"),
        '⌉' => paren_node("Rceil"),
        '⟦' => paren_node("Lbbrack"),
        '⟧' => paren_node("Rbbrack"),
        _ => symbol_node(&c.to_string()),
    }
}

/// A one-glyph delimiter string as a delimiter node (Paren classes for the
/// known delimiters, a plain symbol otherwise).
fn delimiter_node_for(text: &str) -> Value {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => delimiter_node_from_char(c),
        _ => node("Math::Symbols::Symbol", json!({"value": text})),
    }
}

fn nary_function(class: &str) -> Value {
    node(
        class,
        json!({"parameter_one": null, "parameter_two": null, "parameter_three": null}),
    )
}

/// A glyph atom: delimiters, the large operators that carry limits, or the
/// source symbol class its canonical glyph names.
fn glyph_node(glyph: &str) -> Value {
    let mut chars = glyph.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if is_delimiter_glyph(c) {
            return delimiter_node_from_char(c);
        }
        match c {
            '∑' => return nary_function("Math::Function::Sum"),
            '∏' => return nary_function("Math::Function::Prod"),
            '∫' => return nary_function("Math::Function::Int"),
            '∮' => return nary_function("Math::Function::Oint"),
            _ => {}
        }
    }
    symbol_node(glyph)
}

fn text_node(text: &str) -> Value {
    node(
        "Math::Function::Text",
        json!({"lang": null, "parameter_one": text}),
    )
}

fn linebreak_node() -> Value {
    node(
        "Math::Function::Linebreak",
        json!({"attributes": {}, "parameter_one": null}),
    )
}

fn fenced(open: Value, body: Vec<Value>, close: Value) -> Value {
    node(
        "Math::Function::Fenced",
        json!({
            "options": {},
            "parameter_one": open,
            "parameter_two": body,
            "parameter_three": close,
        }),
    )
}

fn split_ampersand(values: Vec<Value>) -> Vec<Vec<Value>> {
    let mut cells = vec![Vec::new()];
    for value in values {
        if value.get("class").and_then(Value::as_str) == Some("Math::Symbols::Ampersand") {
            cells.push(Vec::new());
        } else if let Some(last) = cells.last_mut() {
            last.push(value);
        }
    }
    cells
}

fn td_node(cell: Vec<Value>) -> Value {
    node(
        "Math::Function::Td",
        json!({"parameter_one": cell, "parameter_two": null}),
    )
}

// ---------------------------------------------------------------------------
// Model helpers
// ---------------------------------------------------------------------------

fn single(mut values: Vec<Value>) -> Value {
    match values.len() {
        0 => Value::Null,
        1 => values.pop().unwrap(),
        _ => formula(values),
    }
}

/// A content slot that must carry a node: an empty argument is the empty
/// formula rather than null (some node classes do not accept a null slot).
fn content_value(values: Vec<Value>) -> Value {
    if values.is_empty() {
        formula(Vec::new())
    } else {
        single(values)
    }
}

fn is_paren_group(value: &Value) -> bool {
    value.get("class").and_then(Value::as_str) == Some("Math::Function::Fenced")
        && value["fields"]["parameter_one"]["class"] == "Math::Symbols::Paren::Lround"
        && value["fields"]["parameter_three"]["class"] == "Math::Symbols::Paren::Rround"
}

/// Typst's `math_unparen`: one round-parenthesis group loses its parens.
fn deparenthesize(values: Vec<Value>) -> Vec<Value> {
    if values.len() == 1 && is_paren_group(&values[0]) {
        if let Some(body) = values[0]["fields"]["parameter_two"].as_array() {
            return body.clone();
        }
    }
    values
}

/// Apply Typst's attachment operators to a base node and append the result.
fn apply_attach_to(
    base: Value,
    sub: Option<Vec<Value>>,
    sup: Option<Vec<Value>>,
    out: &mut Vec<Value>,
) {
    let class = base
        .get("class")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    match class.as_str() {
        "Math::Function::Sum"
        | "Math::Function::Prod"
        | "Math::Function::Int"
        | "Math::Function::Oint"
        | "Math::Function::Lim"
        | "Math::Function::Inf"
        | "Math::Function::Log"
        | "Math::Function::Nary" => {
            let mut merged = base;
            if class == "Math::Function::Nary" {
                if let Some(values) = sub {
                    merged["fields"]["parameter_two"] = content_value(values);
                }
                if let Some(values) = sup {
                    merged["fields"]["parameter_three"] = content_value(values);
                }
            } else {
                if let Some(values) = sub {
                    merged["fields"]["parameter_one"] = content_value(values);
                }
                if let Some(values) = sup {
                    merged["fields"]["parameter_two"] = content_value(values);
                }
            }
            out.push(merged);
        }
        _ => match (sub, sup) {
            (None, None) => out.push(base),
            (Some(values), None) => out.push(node(
                "Math::Function::Base",
                json!({"parameter_one": base, "parameter_two": content_value(values)}),
            )),
            (None, Some(values)) => out.push(node(
                "Math::Function::Power",
                json!({"parameter_one": base, "parameter_two": content_value(values)}),
            )),
            (Some(sub_values), Some(sup_values)) => out.push(node(
                "Math::Function::PowerBase",
                json!({
                    "parameter_one": base,
                    "parameter_two": content_value(sub_values),
                    "parameter_three": content_value(sup_values),
                }),
            )),
        },
    }
}

// ---------------------------------------------------------------------------
// Operator words and function table
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum OpKind {
    Bind(&'static str),
    Limit(&'static str),
    Log,
    Text,
}

/// Typst's predefined operators (`typst-library` `math/op.rs`).
fn operator_word(name: &str) -> Option<OpKind> {
    Some(match name {
        "sin" => OpKind::Bind("Math::Function::Sin"),
        "cos" => OpKind::Bind("Math::Function::Cos"),
        "tan" => OpKind::Bind("Math::Function::Tan"),
        "sec" => OpKind::Bind("Math::Function::Sec"),
        "csc" => OpKind::Bind("Math::Function::Csc"),
        "cot" => OpKind::Bind("Math::Function::Cot"),
        "sinh" => OpKind::Bind("Math::Function::Sinh"),
        "cosh" => OpKind::Bind("Math::Function::Cosh"),
        "tanh" => OpKind::Bind("Math::Function::Tanh"),
        "sech" => OpKind::Bind("Math::Function::Sech"),
        "csch" => OpKind::Bind("Math::Function::Csch"),
        "coth" => OpKind::Bind("Math::Function::Coth"),
        "arcsin" => OpKind::Bind("Math::Function::Arcsin"),
        "arccos" => OpKind::Bind("Math::Function::Arccos"),
        "arctan" => OpKind::Bind("Math::Function::Arctan"),
        "ln" => OpKind::Bind("Math::Function::Ln"),
        "exp" => OpKind::Bind("Math::Function::Exp"),
        "det" => OpKind::Bind("Math::Function::Det"),
        "gcd" => OpKind::Bind("Math::Function::Gcd"),
        "lcm" => OpKind::Bind("Math::Function::Lcm"),
        "max" => OpKind::Bind("Math::Function::Max"),
        "min" => OpKind::Bind("Math::Function::Min"),
        "hom" => OpKind::Bind("Math::Function::Hom"),
        "ker" => OpKind::Bind("Math::Function::Ker"),
        "deg" => OpKind::Bind("Math::Function::Deg"),
        "dim" => OpKind::Bind("Math::Function::Dim"),
        "lg" => OpKind::Bind("Math::Function::Lg"),
        "liminf" => OpKind::Bind("Math::Function::Liminf"),
        "limsup" => OpKind::Bind("Math::Function::Limsup"),
        "lim" => OpKind::Limit("Math::Function::Lim"),
        "inf" => OpKind::Limit("Math::Function::Inf"),
        "log" => OpKind::Log,
        "arg" | "im" | "id" | "mod" | "Pr" | "sinc" | "tg" | "ctg" | "sup" | "tr" => OpKind::Text,
        _ => return None,
    })
}

fn operator_word_node(name: &str, kind: OpKind) -> Value {
    match kind {
        OpKind::Bind(class) => node(class, json!({"parameter_one": null})),
        OpKind::Limit(class) => node(class, json!({"parameter_one": null, "parameter_two": null})),
        OpKind::Log => node(
            "Math::Function::Log",
            json!({"parameter_one": null, "parameter_two": null}),
        ),
        OpKind::Text => text_node(name),
    }
}

fn is_implemented_function(name: &str) -> bool {
    matches!(
        name,
        "frac"
            | "sqrt"
            | "root"
            | "binom"
            | "mat"
            | "vec"
            | "cases"
            | "lr"
            | "mid"
            | "abs"
            | "norm"
            | "floor"
            | "ceil"
            | "accent"
            | "hat"
            | "tilde"
            | "dot"
            | "dot.double"
            | "ddot"
            | "bar"
            | "macron"
            | "arrow"
            | "overline"
            | "underline"
            | "overbrace"
            | "underbrace"
            | "upright"
            | "italic"
            | "bold"
            | "sans"
            | "serif"
            | "mono"
            | "frak"
            | "bb"
            | "cal"
            | "scr"
            | "display"
            | "inline"
            | "script"
            | "sscript"
            | "cancel"
            | "op"
            | "attach"
            | "class"
            | "stretch"
            | "limits"
            | "scripts"
            | "primes"
            | "text"
    )
}

/// Typst math functions this reader knowingly does not convert.
fn is_unimplemented_function(name: &str) -> bool {
    matches!(
        name,
        "highlight"
            | "color"
            | "box"
            | "hide"
            | "strike"
            | "overbracket"
            | "underbracket"
            | "underparen"
            | "overparen"
            | "undershell"
            | "overshell"
            | "atop"
            | "round"
            | "equation"
            | "move"
            | "place"
            | "rotate"
            | "scale"
            | "layout"
    )
}

/// Spacing words and the upright differential operators Typst defines
/// outside the symbol table (`math.spacing`, `math.op`'s `dif`/`Dif`).
fn special_ident_nodes(name: &str) -> Option<Vec<Value>> {
    Some(match name {
        "space"
        | "space.nobreak"
        | "space.nobreak.narrow"
        | "space.en"
        | "space.third"
        | "space.quarter"
        | "space.sixth"
        | "space.fig"
        | "space.punct"
        | "space.thin"
        | "space.hair"
        | "thin"
        | "thick" => {
            vec![symbol_class_node("Space")]
        }
        "med" | "space.med" => vec![symbol_class_node("Medsp")],
        "quad" | "space.quad" => vec![symbol_class_node("Quad")],
        "wide" => vec![symbol_class_node("Quad"), symbol_class_node("Quad")],
        "dif" => vec![text_node("d")],
        "Dif" => vec![text_node("D")],
        _ => return None,
    })
}

fn ident_letters(name: &str) -> Vec<Value> {
    name.chars()
        .map(|ch| {
            if ch.is_ascii_digit() {
                number(&ch.to_string())
            } else {
                glyph_node(&ch.to_string())
            }
        })
        .collect()
}

/// Whether the next token begins a term an operator word can bind as its
/// argument (an atom or group, not a binary/relational operator symbol).
fn is_binary_symbol(glyph: &str) -> bool {
    matches!(
        glyph,
        "+" | "−"
            | "="
            | "<"
            | ">"
            | "≤"
            | "≥"
            | "≠"
            | "±"
            | "∓"
            | "×"
            | "⋅"
            | "÷"
            | "→"
            | "←"
            | "↔"
            | "⇒"
            | "⇔"
            | "⟶"
            | "⟵"
            | "⟷"
            | "⟹"
            | "⟸"
            | "⟺"
            | "∼"
            | "≈"
            | "≡"
            | "∈"
            | "∉"
            | "∋"
            | "⊂"
            | "⊃"
            | "⊆"
            | "⊇"
            | "∪"
            | "∩"
            | "∧"
            | "∨"
            | "¬"
            | "∝"
            | "≪"
            | "≫"
            | ","
            | ";"
            | ":"
            | "&"
    )
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Default)]
struct Stops {
    comma: bool,
    semicolon: bool,
    /// `)` closes an argument list (other closing delimiters stay literal
    /// symbols there, as Typst's `math_args` does).
    close_paren: bool,
    /// Any closing delimiter ends a delimited group (`math_delimited`).
    close_any: bool,
    hat: bool,
    underscore: bool,
}

#[derive(Clone, Debug)]
enum DelimSpec {
    None,
    Pair(String, String),
}

#[derive(Default)]
struct Args {
    rows: Vec<Vec<Vec<Value>>>,
    row: Vec<Vec<Value>>,
    delim: Option<DelimSpec>,
    named: Vec<(String, Vec<Value>)>,
}

impl Args {
    fn push_arg(&mut self, values: Vec<Value>) {
        self.row.push(values);
    }
    fn row_break(&mut self) {
        let row = std::mem::take(&mut self.row);
        self.rows.push(row);
    }
    fn finish(mut self) -> Self {
        if !self.row.is_empty() {
            let row = std::mem::take(&mut self.row);
            self.rows.push(row);
        }
        self
    }
    fn flat(&self) -> Vec<Vec<Value>> {
        self.rows.iter().flatten().cloned().collect()
    }
}

fn matching_delim(open: char) -> char {
    match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '⟨' | '〈' => '⟩',
        '⌊' => '⌋',
        '⌈' => '⌉',
        '⟦' => '⟧',
        other => other,
    }
}

fn matching_open(close: char) -> char {
    match close {
        ')' => '(',
        ']' => '[',
        '}' => '{',
        '⟩' | '〉' => '⟨',
        '⌋' => '⌊',
        '⌉' => '⌈',
        '⟧' => '⟦',
        other => other,
    }
}

fn delim_spec_from_string(text: &str) -> Option<DelimSpec> {
    if text == "none" {
        return Some(DelimSpec::None);
    }
    let chars: Vec<char> = text.chars().collect();
    match chars.as_slice() {
        [] => None,
        [c] => {
            if is_opening_delim(*c) {
                Some(DelimSpec::Pair(
                    c.to_string(),
                    matching_delim(*c).to_string(),
                ))
            } else if is_closing_delim(*c) {
                Some(DelimSpec::Pair(
                    matching_open(*c).to_string(),
                    c.to_string(),
                ))
            } else {
                Some(DelimSpec::Pair(c.to_string(), c.to_string()))
            }
        }
        _ => Some(DelimSpec::Pair(
            chars[0].to_string(),
            chars[chars.len() - 1].to_string(),
        )),
    }
}

struct Parser {
    tokens: Vec<Token>,
    index: usize,
    depth: usize,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self {
            tokens,
            index: 0,
            depth: 0,
        }
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.index.min(self.tokens.len() - 1)]
    }

    fn peek_at(&self, offset: usize) -> &Token {
        &self.tokens[(self.index + offset).min(self.tokens.len() - 1)]
    }

    fn bump(&mut self) -> Token {
        let current = self.peek().clone();
        if self.index + 1 < self.tokens.len() {
            self.index += 1;
        }
        current
    }

    fn at_eof(&self) -> bool {
        matches!(self.peek().kind, Kind::Eof)
    }

    fn syntax(&self, message: impl Into<String>, offset: usize) -> ParseError {
        ParseError::syntax(message, offset)
    }

    fn at_stop(&self, stops: Stops) -> bool {
        match &self.peek().kind {
            Kind::Eof => true,
            Kind::Comma => stops.comma,
            Kind::Semicolon => stops.semicolon,
            Kind::Close(')') => stops.close_paren || stops.close_any,
            Kind::Close(_) => stops.close_any,
            Kind::Hat => stops.hat,
            Kind::Underscore => stops.underscore,
            _ => false,
        }
    }

    fn starts_bindable_atom(&self) -> bool {
        match &self.peek().kind {
            Kind::Ident(_) | Kind::Number(_) | Kind::Text(_) | Kind::Open(_) => true,
            Kind::Symbol(glyph) => !is_binary_symbol(glyph),
            _ => false,
        }
    }

    fn parse_sequence(&mut self, stops: Stops) -> Result<Vec<Value>, ParseError> {
        let mut out = Vec::new();
        loop {
            if self.at_stop(stops) {
                break;
            }
            let before = self.index;
            let values = self.parse_expr(0, stops)?;
            if self.index == before {
                return Err(self.syntax("unexpected token in expression", self.peek().start));
            }
            out.extend(values);
        }
        Ok(out)
    }

    fn parse_expr(&mut self, min_prec: u8, stops: Stops) -> Result<Vec<Value>, ParseError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            let depth = self.depth;
            self.depth -= 1;
            return Err(ParseError::resource(
                format!("Typst math expression nesting exceeds {MAX_DEPTH}"),
                depth,
                MAX_DEPTH,
            ));
        }
        let result = self.parse_expr_inner(min_prec, stops);
        self.depth -= 1;
        result
    }

    fn parse_expr_inner(&mut self, min_prec: u8, stops: Stops) -> Result<Vec<Value>, ParseError> {
        let mut lhs = self.parse_primary(stops)?;
        loop {
            if self.at_stop(stops) {
                break;
            }
            let tok = self.peek().clone();
            match tok.kind {
                Kind::Slash if min_prec <= 1 => {
                    self.bump();
                    lhs = deparenthesize(std::mem::take(&mut lhs));
                    let mut rhs = self.parse_expr(2, stops)?;
                    rhs = deparenthesize(rhs);
                    let numerator = single(std::mem::take(&mut lhs));
                    let denominator = single(rhs);
                    lhs = vec![node(
                        "Math::Function::Frac",
                        json!({"parameter_one": numerator, "parameter_two": denominator}),
                    )];
                }
                Kind::Underscore | Kind::Hat if min_prec <= 2 => {
                    let is_sub = matches!(tok.kind, Kind::Underscore);
                    self.bump();
                    let mut rhs_stops = stops;
                    if is_sub {
                        rhs_stops.hat = true;
                    } else {
                        rhs_stops.underscore = true;
                    }
                    let rhs = self.parse_expr(2, rhs_stops)?;
                    let rhs = deparenthesize(rhs);
                    let other = if is_sub {
                        matches!(self.peek().kind, Kind::Hat)
                    } else {
                        matches!(self.peek().kind, Kind::Underscore)
                    };
                    let (mut sub, mut sup) = if is_sub {
                        (Some(rhs), None)
                    } else {
                        (None, Some(rhs))
                    };
                    if other && !self.at_stop(stops) {
                        self.bump();
                        let chain_stops = Stops {
                            hat: false,
                            underscore: false,
                            ..stops
                        };
                        let chain_rhs = self.parse_expr(2, chain_stops)?;
                        let chain_rhs = deparenthesize(chain_rhs);
                        if is_sub {
                            sup = Some(chain_rhs);
                        } else {
                            sub = Some(chain_rhs);
                        }
                    }
                    let base = lhs
                        .pop()
                        .ok_or_else(|| self.syntax("attachment without a base", tok.start))?;
                    apply_attach_to(base, sub, sup, &mut lhs);
                }
                Kind::Primes(count) if !tok.space_before && min_prec <= 2 => {
                    self.bump();
                    for _ in 0..count.min(MAX_PRIMES) {
                        lhs.push(glyph_node("′"));
                    }
                }
                Kind::Bang if !tok.space_before && min_prec <= 3 => {
                    self.bump();
                    lhs.push(glyph_node("!"));
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn parse_primary(&mut self, stops: Stops) -> Result<Vec<Value>, ParseError> {
        let tok = self.peek().clone();
        match tok.kind {
            Kind::Ident(name) => self.parse_ident(name, stops),
            Kind::Number(text) => {
                self.bump();
                Ok(vec![number(&text)])
            }
            Kind::Text(text) => {
                self.bump();
                Ok(vec![text_node(&text)])
            }
            Kind::Symbol(glyph) => {
                self.bump();
                Ok(vec![glyph_node(&glyph)])
            }
            Kind::Open(_) => self.parse_group(),
            Kind::Close(c) => {
                self.bump();
                Ok(vec![delimiter_node_from_char(c)])
            }
            Kind::Comma => {
                self.bump();
                Ok(vec![glyph_node(",")])
            }
            Kind::Semicolon => {
                self.bump();
                Ok(vec![glyph_node(";")])
            }
            Kind::Colon => {
                self.bump();
                Ok(vec![glyph_node(":")])
            }
            Kind::Amp => {
                self.bump();
                Ok(vec![glyph_node("&")])
            }
            Kind::Bang => {
                self.bump();
                Ok(vec![glyph_node("!")])
            }
            Kind::Primes(count) => {
                self.bump();
                Ok((0..count.min(MAX_PRIMES))
                    .map(|_| glyph_node("′"))
                    .collect())
            }
            Kind::Linebreak => {
                self.bump();
                Ok(vec![linebreak_node()])
            }
            Kind::Hash => Err(ParseError::unported(
                "embedded Typst code expressions are not supported in math",
            )),
            Kind::Hat | Kind::Underscore => Err(self.syntax(
                "expected an expression before an attachment operator",
                tok.start,
            )),
            Kind::Slash => Err(self.syntax("expected an expression before `/`", tok.start)),
            Kind::Eof => Err(self.syntax("expected an expression", tok.start)),
        }
    }

    fn parse_ident(&mut self, name: String, stops: Stops) -> Result<Vec<Value>, ParseError> {
        if matches!(self.peek_at(1).kind, Kind::Open('('))
            && self.peek().end == self.peek_at(1).start
        {
            self.bump();
            return self.parse_call_or_operator(&name);
        }
        self.bump();
        if let Some(kind) = operator_word(&name) {
            let word = operator_word_node(&name, kind);
            if let OpKind::Bind(_) = kind {
                let next = self.peek().clone();
                let attached_next = matches!(next.kind, Kind::Hat | Kind::Underscore)
                    || (matches!(next.kind, Kind::Primes(_) | Kind::Bang) && !next.space_before);
                if !attached_next && self.starts_bindable_atom() {
                    let arg = self.parse_expr(2, stops)?;
                    let mut bound = word;
                    bound["fields"]["parameter_one"] = content_value(arg);
                    return Ok(vec![bound]);
                }
            }
            return Ok(vec![word]);
        }
        Ok(self.bare_ident_nodes(&name))
    }

    fn parse_call_or_operator(&mut self, name: &str) -> Result<Vec<Value>, ParseError> {
        if is_implemented_function(name) {
            let args = self.parse_call_args()?;
            return build_call(name, args);
        }
        if is_unimplemented_function(name) {
            return Err(ParseError::unported(format!(
                "unported Typst function `{name}`"
            )));
        }
        if let Some(kind) = operator_word(name) {
            let args = self.parse_call_args()?;
            let group = fenced_from_args(&args);
            return Ok(match kind {
                OpKind::Bind(class) => vec![node(class, json!({"parameter_one": group}))],
                OpKind::Limit(class) => vec![
                    node(class, json!({"parameter_one": null, "parameter_two": null})),
                    group,
                ],
                OpKind::Log => vec![
                    node(
                        "Math::Function::Log",
                        json!({"parameter_one": null, "parameter_two": null}),
                    ),
                    group,
                ],
                OpKind::Text => vec![text_node(name), group],
            });
        }
        let mut values = self.bare_ident_nodes(name);
        let group = self.parse_group()?;
        values.extend(group);
        Ok(values)
    }

    /// Bare identifier resolution: spacing words, the Typst symbol table
    /// (with an optional `sym.` prefix), known function names displayed as
    /// words, and finally a split into single-letter symbols.
    fn bare_ident_nodes(&self, name: &str) -> Vec<Value> {
        if let Some(nodes) = special_ident_nodes(name) {
            return nodes;
        }
        let key = name.strip_prefix("sym.").unwrap_or(name);
        if let Some(glyph) = typst_symbol_glyph(key) {
            return vec![glyph_node(glyph)];
        }
        if is_implemented_function(name) || is_unimplemented_function(name) {
            return vec![text_node(name)];
        }
        ident_letters(name)
    }

    fn parse_group(&mut self) -> Result<Vec<Value>, ParseError> {
        let open = self.bump();
        let c = match open.kind {
            Kind::Open(c) => c,
            _ => return Err(self.syntax("expected an opening delimiter", open.start)),
        };
        let body = self.parse_sequence(Stops {
            close_any: true,
            ..Default::default()
        })?;
        if let Kind::Close(c2) = self.peek().kind.clone() {
            self.bump();
            Ok(vec![fenced(
                delimiter_node_from_char(c),
                body,
                delimiter_node_from_char(c2),
            )])
        } else {
            let mut values = vec![delimiter_node_from_char(c)];
            values.extend(body);
            Ok(values)
        }
    }

    fn parse_call_args(&mut self) -> Result<Args, ParseError> {
        let open = self.peek().start;
        if !matches!(self.peek().kind, Kind::Open('(')) {
            return Err(self.syntax("expected `(` to open a Typst function call", open));
        }
        self.bump();
        let mut args = Args::default();
        loop {
            match self.peek().kind.clone() {
                Kind::Close(')') => {
                    self.bump();
                    return Ok(args.finish());
                }
                Kind::Eof => return Err(self.syntax("unclosed argument list", open)),
                Kind::Comma => {
                    self.bump();
                    args.push_arg(Vec::new());
                    continue;
                }
                Kind::Semicolon => {
                    self.bump();
                    args.row_break();
                    continue;
                }
                _ => {}
            }
            let is_named = matches!(self.peek().kind, Kind::Ident(_))
                && matches!(self.peek_at(1).kind, Kind::Colon)
                && self.peek().end == self.peek_at(1).start;
            if is_named {
                let name = match self.peek().kind.clone() {
                    Kind::Ident(name) => name,
                    _ => String::new(),
                };
                self.bump();
                self.bump();
                if name == "delim" {
                    args.delim = self.parse_delim_value()?;
                } else {
                    let value = self.parse_named_value()?;
                    args.named.push((name, value));
                }
            } else {
                let before = self.index;
                let values = self.parse_sequence(Stops {
                    comma: true,
                    semicolon: true,
                    close_paren: true,
                    ..Default::default()
                })?;
                if self.index == before {
                    return Err(self.syntax("expected an argument expression", self.peek().start));
                }
                args.push_arg(values);
            }
            match self.peek().kind.clone() {
                Kind::Comma => {
                    self.bump();
                }
                Kind::Semicolon => {
                    self.bump();
                    args.row_break();
                }
                Kind::Close(')') => {
                    self.bump();
                    return Ok(args.finish());
                }
                Kind::Eof => return Err(self.syntax("unclosed argument list", open)),
                _ => {
                    return Err(self.syntax(
                        "expected `,`, `;` or `)` in a Typst argument list",
                        self.peek().start,
                    ))
                }
            }
        }
    }

    fn at_argument_boundary(&self) -> bool {
        matches!(
            self.peek().kind,
            Kind::Comma | Kind::Semicolon | Kind::Close(_) | Kind::Eof
        )
    }

    fn parse_delim_value(&mut self) -> Result<Option<DelimSpec>, ParseError> {
        let tok = self.peek().clone();
        let spec = match &tok.kind {
            Kind::Text(text) => {
                self.bump();
                delim_spec_from_string(text)
            }
            Kind::Open(c) => {
                self.bump();
                Some(DelimSpec::Pair(
                    c.to_string(),
                    matching_delim(*c).to_string(),
                ))
            }
            Kind::Close(c) => {
                self.bump();
                Some(DelimSpec::Pair(
                    matching_open(*c).to_string(),
                    c.to_string(),
                ))
            }
            Kind::Symbol(glyph) => {
                self.bump();
                delim_spec_from_string(glyph)
            }
            Kind::Ident(id) if id == "none" => {
                self.bump();
                Some(DelimSpec::None)
            }
            Kind::Ident(id) => {
                self.bump();
                let key = id.strip_prefix("sym.").unwrap_or(id.as_str());
                typst_symbol_glyph(key).and_then(delim_spec_from_string)
            }
            Kind::Hash => {
                self.skip_hash_code()?;
                None
            }
            _ => None,
        };
        if !self.at_argument_boundary() {
            let before = self.index;
            let _ = self.parse_sequence(Stops {
                comma: true,
                semicolon: true,
                close_paren: true,
                ..Default::default()
            })?;
            if self.index == before {
                return Err(self.syntax("malformed `delim` argument", self.peek().start));
            }
        }
        Ok(spec)
    }

    fn parse_named_value(&mut self) -> Result<Vec<Value>, ParseError> {
        if matches!(self.peek().kind, Kind::Hash) {
            self.skip_hash_code()?;
            return Ok(Vec::new());
        }
        self.parse_sequence(Stops {
            comma: true,
            semicolon: true,
            close_paren: true,
            ..Default::default()
        })
    }

    /// Skip a `#`-embedded code expression inside a math argument list: the
    /// code tokens up to the enclosing separator (balanced group parens are
    /// followed through). The value is not converted.
    fn skip_hash_code(&mut self) -> Result<(), ParseError> {
        let hash = self.bump();
        let mut depth = 0usize;
        loop {
            match self.peek().kind.clone() {
                Kind::Eof => {
                    return Err(self.syntax("unclosed `#` code expression", hash.start));
                }
                Kind::Open(_) => {
                    depth += 1;
                    self.bump();
                }
                Kind::Close(_) if depth > 0 => {
                    depth -= 1;
                    self.bump();
                }
                Kind::Comma | Kind::Semicolon | Kind::Close(_) if depth == 0 => return Ok(()),
                _ => {
                    self.bump();
                }
            }
        }
    }
}

fn fenced_from_args(args: &Args) -> Value {
    let mut body = Vec::new();
    let mut first = true;
    for row in &args.rows {
        for arg in row {
            if !first {
                body.push(glyph_node(","));
            }
            first = false;
            body.extend(arg.iter().cloned());
        }
    }
    fenced(
        delimiter_node_from_char('('),
        body,
        delimiter_node_from_char(')'),
    )
}

fn is_delimiter_node(value: &Value) -> bool {
    let class = value.get("class").and_then(Value::as_str).unwrap_or("");
    if class.starts_with("Math::Symbols::Paren::") {
        return true;
    }
    if class == "Math::Symbols::Symbol" {
        if let Some(text) = value["fields"]["value"].as_str() {
            let mut chars = text.chars();
            if let (Some(c), None) = (chars.next(), chars.next()) {
                return is_delimiter_glyph(c);
            }
        }
    }
    false
}

fn lr_node(body: Vec<Value>) -> Vec<Value> {
    if body.len() == 1 && body[0]["class"] == "Math::Function::Fenced" {
        return body;
    }
    if body.len() >= 2 && is_delimiter_node(&body[0]) && is_delimiter_node(&body[body.len() - 1]) {
        let open = body[0].clone();
        let close = body[body.len() - 1].clone();
        let middle = body[1..body.len() - 1].to_vec();
        return vec![fenced(open, middle, close)];
    }
    body
}

fn build_matrix(spec: &DelimSpec, rows: Vec<Vec<Vec<Value>>>) -> Value {
    let (class, open, close) = match spec {
        DelimSpec::None => ("Math::Function::Table::Matrix", Value::Null, Value::Null),
        DelimSpec::Pair(o, c) => {
            let class = match (o.as_str(), c.as_str()) {
                ("(", ")") => "Math::Function::Table::Pmatrix",
                ("[", "]") => "Math::Function::Table::Bmatrix",
                ("|", "|") => "Math::Function::Table::Vmatrix",
                _ => "Math::Function::Table::Matrix",
            };
            (class, delimiter_node_for(o), delimiter_node_for(c))
        }
    };
    let mut trs = Vec::new();
    for row_args in rows {
        let mut cells: Vec<Vec<Value>> = Vec::new();
        for arg in row_args {
            cells.extend(split_ampersand(arg));
        }
        if cells.is_empty() {
            continue;
        }
        let tds: Vec<Value> = cells.into_iter().map(td_node).collect();
        trs.push(node("Math::Function::Tr", json!({"parameter_one": tds})));
    }
    node(
        class,
        json!({
            "options": {},
            "open_paren": open,
            "close_paren": close,
            "value": trs,
        }),
    )
}

fn build_cases(spec: &DelimSpec, branches: Vec<Vec<Value>>) -> Value {
    let (open, close) = match spec {
        DelimSpec::None => (Value::Null, Value::Null),
        DelimSpec::Pair(o, c) => (delimiter_node_for(o), delimiter_node_for(c)),
    };
    let mut trs = Vec::new();
    for branch in branches {
        let cells = split_ampersand(branch);
        let tds: Vec<Value> = cells.into_iter().map(td_node).collect();
        trs.push(node("Math::Function::Tr", json!({"parameter_one": tds})));
    }
    node(
        "Math::Function::Table::Cases",
        json!({
            "options": {},
            "open_paren": open,
            "close_paren": close,
            "value": trs,
        }),
    )
}

fn accent_node(class: &str, content: Value) -> Value {
    node(
        &format!("Math::Function::{class}"),
        json!({"parameter_one": content, "attributes": {}}),
    )
}

fn accent_class_for_glyph(glyph: &str) -> &'static str {
    match glyph {
        "→" | "⟶" | "↦" | "↪" => "Vec",
        "^" | "ˆ" | "̂" => "Hat",
        "~" | "∼" | "˜" | "≃" => "Tilde",
        "." | "⋅" | "·" | "̇" => "Dot",
        "¨" | "̈" => "Ddot",
        _ => "Bar",
    }
}

fn accent_name_of(values: &[Value]) -> Option<String> {
    let value = single(values.to_vec());
    let class = value.get("class").and_then(Value::as_str)?;
    if class == "Math::Symbols::Symbol" {
        return value["fields"]["value"].as_str().map(str::to_owned);
    }
    glyph_for_class(class.strip_prefix("Math::Symbols::")?)
}

fn op_text(values: &[Value]) -> String {
    let value = single(values.to_vec());
    match value.get("class").and_then(Value::as_str) {
        Some("Math::Function::Text") => value["fields"]["parameter_one"]
            .as_str()
            .unwrap_or("")
            .to_owned(),
        Some("Math::Symbols::Symbol") => value["fields"]["value"].as_str().unwrap_or("").to_owned(),
        Some(class) => class
            .strip_prefix("Math::Symbols::")
            .and_then(glyph_for_class)
            .unwrap_or_default(),
        None => String::new(),
    }
}

fn font_style_node(class: &str, content: Value, spelling: &str) -> Value {
    node(
        class,
        json!({"parameter_one": content, "parameter_two": spelling}),
    )
}

fn build_text_call(content: Vec<Value>) -> Vec<Value> {
    if content.len() == 1 && content[0]["class"] == "Math::Function::Text" {
        return content;
    }
    if content.is_empty() {
        return vec![text_node("")];
    }
    content
}

fn build_call(name: &str, args: Args) -> Result<Vec<Value>, ParseError> {
    let pos = args.flat();
    match name {
        "frac" => Ok(vec![node(
            "Math::Function::Frac",
            json!({
                "parameter_one": pos.first().cloned().map(single).unwrap_or(Value::Null),
                "parameter_two": pos.get(1).cloned().map(single).unwrap_or(Value::Null),
            }),
        )]),
        "sqrt" => Ok(vec![node(
            "Math::Function::Sqrt",
            json!({
                "parameter_one": pos.first().cloned().map(single).unwrap_or(Value::Null),
            }),
        )]),
        "root" => {
            if pos.len() >= 2 {
                Ok(vec![node(
                    "Math::Function::Root",
                    json!({
                        "parameter_one": single(pos[0].clone()),
                        "parameter_two": single(pos[1].clone()),
                    }),
                )])
            } else {
                Ok(vec![node(
                    "Math::Function::Sqrt",
                    json!({
                        "parameter_one": pos.first().cloned().map(single).unwrap_or(Value::Null),
                    }),
                )])
            }
        }
        "binom" => {
            let rows = vec![
                vec![pos.first().cloned().unwrap_or_default()],
                vec![pos.get(1).cloned().unwrap_or_default()],
            ];
            Ok(vec![build_matrix(
                &DelimSpec::Pair("(".to_string(), ")".to_string()),
                rows,
            )])
        }
        "mat" | "vec" => {
            if name == "vec" && pos.len() == 1 && args.rows.len() <= 1 && args.delim.is_none() {
                return Ok(vec![accent_node("Vec", content_value(pos[0].clone()))]);
            }
            let spec = args
                .delim
                .clone()
                .unwrap_or(DelimSpec::Pair("(".to_string(), ")".to_string()));
            let rows: Vec<Vec<Vec<Value>>> = if name == "vec" && args.rows.len() <= 1 {
                pos.iter().map(|arg| vec![arg.clone()]).collect()
            } else {
                args.rows.clone()
            };
            Ok(vec![build_matrix(&spec, rows)])
        }
        "cases" => {
            let spec = args
                .delim
                .clone()
                .unwrap_or(DelimSpec::Pair("{".to_string(), "}".to_string()));
            Ok(vec![build_cases(&spec, pos)])
        }
        "abs" | "norm" | "floor" | "ceil" => {
            let body = pos.first().cloned().unwrap_or_default();
            let (open, close) = match name {
                "abs" => ('|', '|'),
                "norm" => ('‖', '‖'),
                "floor" => ('⌊', '⌋'),
                _ => ('⌈', '⌉'),
            };
            Ok(vec![fenced(
                delimiter_node_from_char(open),
                body,
                delimiter_node_from_char(close),
            )])
        }
        "lr" => Ok(lr_node(pos.first().cloned().unwrap_or_default())),
        "mid" | "stretch" | "limits" | "scripts" => Ok(pos.first().cloned().unwrap_or_default()),
        "class" => Ok(pos.last().cloned().unwrap_or_default()),
        "text" => Ok(build_text_call(pos.first().cloned().unwrap_or_default())),
        "accent" => {
            let base = content_value(pos.first().cloned().unwrap_or_default());
            let glyph = pos
                .get(1)
                .and_then(|values| accent_name_of(values))
                .unwrap_or_default();
            let class = accent_class_for_glyph(&glyph);
            Ok(vec![accent_node(class, base)])
        }
        "hat" | "tilde" | "dot" | "dot.double" | "ddot" | "bar" | "macron" | "arrow"
        | "overline" | "underline" | "overbrace" | "underbrace" => {
            let base = content_value(pos.first().cloned().unwrap_or_default());
            let class = match name {
                "hat" => "Hat",
                "tilde" => "Tilde",
                "dot" => "Dot",
                "dot.double" | "ddot" => "Ddot",
                "bar" | "macron" | "overline" => "Bar",
                "arrow" => "Vec",
                "underline" => "Ul",
                "overbrace" => "Obrace",
                _ => "Ubrace",
            };
            let mut result = accent_node(class, base);
            if matches!(name, "underbrace" | "overbrace") {
                if let Some(annotation) = pos.get(1).filter(|values| !values.is_empty()) {
                    let note = content_value(annotation.clone());
                    result = if name == "underbrace" {
                        node(
                            "Math::Function::Underset",
                            json!({
                                "options": {},
                                "parameter_one": note,
                                "parameter_two": result,
                            }),
                        )
                    } else {
                        node(
                            "Math::Function::Overset",
                            json!({
                                "options": {},
                                "parameter_one": note,
                                "parameter_two": result,
                            }),
                        )
                    };
                }
            }
            Ok(vec![result])
        }
        "upright" | "italic" | "bold" | "sans" | "serif" | "mono" | "frak" | "bb" | "cal"
        | "scr" => {
            let content = content_value(pos.first().cloned().unwrap_or_default());
            let (class, spelling) = match name {
                "upright" | "serif" => ("Math::Function::FontStyle::Normal", "normal"),
                "italic" => ("Math::Function::FontStyle::Italic", "italic"),
                "bold" => ("Math::Function::FontStyle::Bold", "bold"),
                "sans" => ("Math::Function::FontStyle::SansSerif", "sans-serif"),
                "mono" => ("Math::Function::FontStyle::Monospace", "monospace"),
                "frak" => ("Math::Function::FontStyle::Fraktur", "fraktur"),
                "bb" => ("Math::Function::FontStyle::DoubleStruck", "double-struck"),
                _ => ("Math::Function::FontStyle::Script", "script"),
            };
            Ok(vec![font_style_node(class, content, spelling)])
        }
        "display" | "inline" | "script" | "sscript" => {
            let content = content_value(pos.first().cloned().unwrap_or_default());
            let spelling = match name {
                "display" => "displaystyle",
                "inline" => "textstyle",
                "script" => "scriptstyle",
                _ => "scriptscriptstyle",
            };
            Ok(vec![font_style_node(
                "Math::Function::FontStyle",
                content,
                spelling,
            )])
        }
        "cancel" => {
            let content = content_value(pos.first().cloned().unwrap_or_default());
            Ok(vec![node(
                "Math::Function::Cancel",
                json!({"parameter_one": content}),
            )])
        }
        "op" => {
            let text = pos
                .first()
                .map(|values| op_text(values))
                .unwrap_or_default();
            Ok(vec![text_node(&text)])
        }
        "attach" => {
            let base = content_value(pos.first().cloned().unwrap_or_default());
            let mut sub = None;
            let mut sup = None;
            for (arg_name, values) in &args.named {
                if values.is_empty() {
                    continue;
                }
                if arg_name == "b" {
                    sub = Some(values.clone());
                } else if arg_name == "t" {
                    sup = Some(values.clone());
                }
            }
            let mut out = Vec::new();
            apply_attach_to(base, sub, sup, &mut out);
            Ok(out)
        }
        "primes" => {
            let count = pos
                .first()
                .and_then(|values| {
                    let value = single(values.clone());
                    value["fields"]["value"]
                        .as_str()
                        .and_then(|text| text.parse::<usize>().ok())
                })
                .unwrap_or(1)
                .min(MAX_PRIMES);
            Ok((0..count).map(|_| glyph_node("′")).collect())
        }
        _ => Err(ParseError::unported(format!(
            "unported Typst function `{name}`"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shorthands_match_longest_first() {
        let kind = |src: &str| match lex(src, 0, src.len()).unwrap()[0].kind.clone() {
            Kind::Symbol(glyph) => glyph,
            other => panic!("{src}: {other:?}"),
        };
        assert_eq!(kind("<==>"), "⟺");
        assert_eq!(kind("<=>"), "⇔");
        assert_eq!(kind("<=="), "⟸");
        assert_eq!(kind("<=>"), "⇔");
        assert_eq!(kind("<=>"), "⇔");
        assert_eq!(kind("<-->"), "⟷");
        assert_eq!(kind("-->"), "⟶");
        assert_eq!(kind("->>"), "↠");
        assert_eq!(kind("->"), "→");
        assert_eq!(kind("<-"), "←");
        assert_eq!(kind("|->"), "↦");
        assert_eq!(kind("|=>"), "⤇");
        assert_eq!(kind("<~"), "⇜");
        assert_eq!(kind("::="), "⩴");
        assert_eq!(kind(":="), "≔");
        assert_eq!(kind("=:"), "≕");
        assert_eq!(kind("..."), "…");
        assert_eq!(kind("||"), "‖");
        assert_eq!(kind("[|"), "⟦");
        assert_eq!(kind("|]"), "⟧");
        assert_eq!(kind("-"), "−");
        assert_eq!(kind("*"), "∗");
        assert_eq!(kind("~"), "∼");
    }

    #[test]
    fn escapes_strings_primes_and_comments() {
        let src = "α \\ x \\u{3b1} '\"hi\\n\\u{21}\" // c\nx /* c */ y";
        let tokens = lex(src, 0, src.len()).unwrap();
        let kinds: Vec<Kind> = tokens.into_iter().map(|t| t.kind).collect();
        assert_eq!(
            kinds,
            vec![
                Kind::Ident("α".into()),
                Kind::Linebreak,
                Kind::Ident("x".into()),
                Kind::Symbol("α".into()),
                Kind::Primes(1),
                Kind::Text("hi\n!".into()),
                Kind::Ident("x".into()),
                Kind::Ident("y".into()),
                Kind::Eof,
            ]
        );
        let linebreak = lex("a \\ b", 0, 5).unwrap();
        assert_eq!(linebreak[1].kind, Kind::Linebreak);
    }

    #[test]
    fn canonical_classes_and_delimiter_nodes() {
        assert_eq!(canonical_class("→"), Some("Rightarrow"));
        assert_eq!(canonical_class("≤"), Some("Le"));
        assert_eq!(canonical_class("α"), Some("Alpha"));
        assert_eq!(canonical_class("∞"), Some("Oo"));
        assert_eq!(glyph_node("|")["class"], "Math::Symbols::Paren::Vert");
        assert_eq!(glyph_node("‖")["class"], "Math::Symbols::Paren::Norm");
        assert_eq!(glyph_node("∑")["class"], "Math::Function::Sum");
        assert_eq!(glyph_node("∫")["class"], "Math::Function::Int");
        assert_eq!(glyph_node("x")["class"], "Math::Symbols::Symbol");
        assert_eq!(glyph_node("x")["fields"]["value"], serde_json::json!("x"));
    }

    #[test]
    fn typst_symbol_names_resolve() {
        assert_eq!(typst_symbol_glyph("alpha"), Some("α"));
        assert_eq!(typst_symbol_glyph("arrow.r.double"), Some("⇒"));
        assert_eq!(typst_symbol_glyph("oo"), Some("∞"));
        assert_eq!(typst_symbol_glyph("dot"), Some("⋅"));
        assert_eq!(typst_symbol_glyph("not-a-symbol"), None);
    }

    #[test]
    fn nesting_depth_is_bounded() {
        let nested = format!(
            "{}x{}",
            "(".repeat(MAX_DEPTH + 8),
            ")".repeat(MAX_DEPTH + 8)
        );
        let error = parse(&nested, &serde_json::json!({})).unwrap_err();
        assert_eq!(error["code"], "resource_limit");
        assert_eq!(error["resource"]["max_depth"], MAX_DEPTH);
    }

    #[test]
    fn malformed_inputs_return_error_envelopes() {
        for input in [
            "",
            "$",
            "x^",
            "_x",
            "/x",
            "frac(1",
            "frac(1,",
            "sin(",
            "\\u{zzzz}",
            "\"unterminated",
            "/* open",
            "#let x = 1",
            "x |] y",
            "((((((",
            "a//b",
        ] {
            match parse(input, &serde_json::json!({})) {
                Ok(model) => assert!(model.is_object()),
                Err(error) => {
                    assert!(error["code"].as_str().is_some_and(|code| !code.is_empty()));
                    assert!(error["message"].as_str().is_some_and(|m| !m.is_empty()));
                }
            }
        }
    }
}
