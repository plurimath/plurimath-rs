#![cfg(feature = "facade")]
//! Typst math reader: `format: "typst"` at the facade parse boundary.
//!
//! The reader produces the same source common model the other readers build;
//! these tests pin the Typst syntax coverage and the exact wire shapes.

use plurimath::writer;
use serde_json::{json, Value};

fn sym(class: &str) -> Value {
    json!({"class": format!("Math::Symbols::{class}"), "fields": {"value": null}})
}

fn paren(name: &str) -> Value {
    sym(&format!("Paren::{name}"))
}

fn plain(character: &str) -> Value {
    json!({"class": "Math::Symbols::Symbol", "fields": {"value": character}})
}

fn num(value: &str) -> Value {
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

fn text(value: &str) -> Value {
    json!({
        "class": "Math::Function::Text",
        "fields": {"lang": null, "parameter_one": value},
    })
}

fn formula(values: Vec<Value>) -> Value {
    json!({
        "class": "Math::Formula",
        "fields": {
            "displaystyle": true,
            "left_right_wrapper": true,
            "value": values,
        },
    })
}

fn node(class: &str, fields: Value) -> Value {
    json!({"class": class, "fields": fields})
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

fn power(base: Value, exponent: Value) -> Value {
    node(
        "Math::Function::Power",
        json!({"parameter_one": base, "parameter_two": exponent}),
    )
}

fn subscript(base: Value, script: Value) -> Value {
    node(
        "Math::Function::Base",
        json!({"parameter_one": base, "parameter_two": script}),
    )
}

fn power_base(base: Value, sub: Value, sup: Value) -> Value {
    node(
        "Math::Function::PowerBase",
        json!({
            "parameter_one": base,
            "parameter_two": sub,
            "parameter_three": sup,
        }),
    )
}

fn frac(numerator: Value, denominator: Value) -> Value {
    node(
        "Math::Function::Frac",
        json!({"parameter_one": numerator, "parameter_two": denominator}),
    )
}

fn accent(class: &str, value: Value) -> Value {
    node(
        &format!("Math::Function::{class}"),
        json!({"parameter_one": value, "attributes": {}}),
    )
}

fn td(cell: Vec<Value>) -> Value {
    node(
        "Math::Function::Td",
        json!({"parameter_one": cell, "parameter_two": null}),
    )
}

fn tr(cells: Vec<Value>) -> Value {
    node("Math::Function::Tr", json!({"parameter_one": cells}))
}

/// Parse `input` as Typst and return the formula's value list, pinning the
/// root envelope and the echoed `input_string` first.
fn body(input: &str) -> Value {
    let model = plurimath::parse(input, "typst").unwrap_or_else(|error| panic!("{input}: {error}"));
    assert_eq!(model["class"], "Math::Formula", "{input}");
    assert_eq!(model["fields"]["input_string"], input);
    assert_eq!(model["fields"]["displaystyle"], true);
    model["fields"]["value"].clone()
}

#[test]
fn numbers_identifiers_operators_and_text() {
    assert_eq!(
        body("x + 2 = 3.5"),
        json!([plain("x"), sym("Plus"), num("2"), sym("Equal"), num("3.5"),])
    );
    // An unknown identifier run splits into single-letter symbols, like the
    // LaTeX reader reads `abc`.
    assert_eq!(body("abc"), json!([plain("a"), plain("b"), plain("c")]));
    assert_eq!(body("\"text\""), json!([text("text")]));
    assert_eq!(
        body("a \\ b"),
        json!([
            plain("a"),
            node(
                "Math::Function::Linebreak",
                json!({"attributes": {}, "parameter_one": null})
            ),
            plain("b"),
        ])
    );
}

#[test]
fn greek_letters_and_common_symbols() {
    assert_eq!(
        body("alpha + beta <= gamma -> oo times dot"),
        json!([
            sym("Alpha"),
            sym("Plus"),
            sym("Upbeta"),
            sym("Le"),
            sym("Gamma"),
            sym("Rightarrow"),
            sym("Oo"),
            sym("Times"),
            sym("Cdot"),
        ])
    );
    assert_eq!(
        body("a != b >= c"),
        json!([plain("a"), sym("Ne"), plain("b"), sym("Ge"), plain("c")])
    );
    assert_eq!(
        body("x in NN subset RR"),
        json!([plain("x"), sym("In"), sym("Nn"), sym("Sub"), sym("Rr"),])
    );
    assert_eq!(
        body("x <- y <-> z => w"),
        json!([
            plain("x"),
            sym("Gets"),
            plain("y"),
            sym("Rel"),
            plain("z"),
            sym("UpcaseRightarrow"),
            plain("w"),
        ])
    );
    assert_eq!(
        body("pi dot phi.alt + epsilon.alt"),
        json!([
            sym("Pi"),
            sym("Cdot"),
            sym("Varphi"),
            sym("Plus"),
            plain("ϵ"),
        ])
    );
    // Direct Unicode math characters resolve through the same symbol table.
    assert_eq!(
        body("α ≤ β + ∞"),
        json!([
            sym("Alpha"),
            sym("Le"),
            sym("Upbeta"),
            sym("Plus"),
            sym("Oo"),
        ])
    );
    assert_eq!(
        body("x ... y"),
        json!([plain("x"), sym("Unicodeellipsis"), plain("y")])
    );
}

#[test]
fn scripts_and_attachment_chains() {
    assert_eq!(body("x^2"), json!([power(plain("x"), num("2"))]));
    assert_eq!(body("x_1"), json!([subscript(plain("x"), num("1"))]));
    assert_eq!(
        body("x_1^2"),
        json!([power_base(plain("x"), num("1"), num("2"))])
    );
    assert_eq!(
        body("x^2_1"),
        json!([power_base(plain("x"), num("1"), num("2"))])
    );
    // Typst's math_unparen: one round-paren level is removed from an
    // attachment operand; a nested pair stays visible.
    assert_eq!(
        body("x_(i+1)"),
        json!([subscript(
            plain("x"),
            formula(vec![plain("i"), sym("Plus"), num("1")])
        )])
    );
    assert_eq!(
        body("x^((i+1))"),
        json!([power(
            plain("x"),
            fenced(
                paren("Lround"),
                vec![plain("i"), sym("Plus"), num("1")],
                paren("Rround")
            )
        )])
    );
    // Braces are delimiters in Typst math, not script grouping.
    assert_eq!(
        body("x_{i+1}"),
        json!([subscript(
            plain("x"),
            fenced(
                paren("Lcurly"),
                vec![plain("i"), sym("Plus"), num("1")],
                paren("Rcurly")
            )
        )])
    );
    assert_eq!(
        body("(a+b)_i"),
        json!([subscript(
            fenced(
                paren("Lround"),
                vec![plain("a"), sym("Plus"), plain("b")],
                paren("Rround")
            ),
            plain("i")
        )])
    );
    // Right-associative repeated superscripts: x^(2^3).
    assert_eq!(
        body("x^2^3"),
        json!([power(plain("x"), power(num("2"), num("3")))])
    );
    assert_eq!(
        body("a b^2"),
        json!([plain("a"), power(plain("b"), num("2"))])
    );
    // Script chains nest the same way Typst's parser does.
    assert_eq!(
        body("x_1^2_3"),
        json!([power_base(
            plain("x"),
            num("1"),
            subscript(num("2"), num("3"))
        )])
    );
}

#[test]
fn fractions_and_roots() {
    assert_eq!(body("a/b"), json!([frac(plain("a"), plain("b"))]));
    assert_eq!(body("frac(a, b)"), json!([frac(plain("a"), plain("b"))]));
    // Slash removes one round-paren level from both operands.
    assert_eq!(
        body("(a+b)/c"),
        json!([frac(
            formula(vec![plain("a"), sym("Plus"), plain("b")]),
            plain("c")
        )])
    );
    assert_eq!(
        body("a/(b+c)"),
        json!([frac(
            plain("a"),
            formula(vec![plain("b"), sym("Plus"), plain("c")])
        )])
    );
    assert_eq!(
        body("((x+1))/2"),
        json!([frac(
            fenced(
                paren("Lround"),
                vec![plain("x"), sym("Plus"), num("1")],
                paren("Rround")
            ),
            num("2")
        )])
    );
    assert_eq!(
        body("x^2/y"),
        json!([frac(power(plain("x"), num("2")), plain("y"))])
    );
    assert_eq!(
        body("x/y^2"),
        json!([frac(plain("x"), power(plain("y"), num("2")))])
    );
    assert_eq!(
        body("a/b/c"),
        json!([frac(frac(plain("a"), plain("b")), plain("c"))])
    );
    assert_eq!(
        body("sqrt(x)"),
        json!([node(
            "Math::Function::Sqrt",
            json!({"parameter_one": plain("x")})
        )])
    );
    assert_eq!(
        body("sqrt(x + 1)"),
        json!([node(
            "Math::Function::Sqrt",
            json!({"parameter_one": formula(vec![plain("x"), sym("Plus"), num("1")])})
        )])
    );
    assert_eq!(
        body("root(3, x)"),
        json!([node(
            "Math::Function::Root",
            json!({"parameter_one": num("3"), "parameter_two": plain("x")})
        )])
    );
    assert_eq!(
        body("root(x)"),
        json!([node(
            "Math::Function::Sqrt",
            json!({"parameter_one": plain("x")})
        )])
    );
}

#[test]
fn named_operators_and_limits() {
    assert_eq!(
        body("sin x"),
        json!([node(
            "Math::Function::Sin",
            json!({"parameter_one": plain("x")})
        )])
    );
    assert_eq!(
        body("cos(x)"),
        json!([node(
            "Math::Function::Cos",
            json!({"parameter_one": fenced(
                paren("Lround"),
                vec![plain("x")],
                paren("Rround")
            )})
        )])
    );
    assert_eq!(
        body("sin^2 x"),
        json!([
            power(
                node("Math::Function::Sin", json!({"parameter_one": null})),
                num("2")
            ),
            plain("x"),
        ])
    );
    assert_eq!(
        body("lim_(x -> 0) f(x)"),
        json!([
            node(
                "Math::Function::Lim",
                json!({
                    "parameter_one": formula(vec![
                        plain("x"),
                        sym("Rightarrow"),
                        num("0"),
                    ]),
                    "parameter_two": null,
                })
            ),
            plain("f"),
            fenced(paren("Lround"), vec![plain("x")], paren("Rround")),
        ])
    );
    assert_eq!(
        body("log_2 x"),
        json!([
            node(
                "Math::Function::Log",
                json!({"parameter_one": num("2"), "parameter_two": null})
            ),
            plain("x"),
        ])
    );
    assert_eq!(
        body("max_(1 <= n <= m) n"),
        json!([
            subscript(
                node("Math::Function::Max", json!({"parameter_one": null})),
                formula(vec![num("1"), sym("Le"), plain("n"), sym("Le"), plain("m"),])
            ),
            plain("n"),
        ])
    );
    // Operator words with no common-model function class cross as text.
    assert_eq!(
        body("sup_i x"),
        json!([subscript(text("sup"), plain("i")), plain("x"),])
    );
}

#[test]
fn large_operators() {
    assert_eq!(
        body("sum_(i=1)^n i"),
        json!([
            node(
                "Math::Function::Sum",
                json!({
                    "parameter_one": formula(vec![
                        plain("i"),
                        sym("Equal"),
                        num("1"),
                    ]),
                    "parameter_two": plain("n"),
                    "parameter_three": null,
                })
            ),
            plain("i"),
        ])
    );
    assert_eq!(
        body("integral_0^1 x dif x"),
        json!([
            node(
                "Math::Function::Int",
                json!({
                    "parameter_one": num("0"),
                    "parameter_two": num("1"),
                    "parameter_three": null,
                })
            ),
            plain("x"),
            text("d"),
            plain("x"),
        ])
    );
    assert_eq!(
        body("product_(k=1)^m k"),
        json!([
            node(
                "Math::Function::Prod",
                json!({
                    "parameter_one": formula(vec![
                        plain("k"),
                        sym("Equal"),
                        num("1"),
                    ]),
                    "parameter_two": plain("m"),
                    "parameter_three": null,
                })
            ),
            plain("k"),
        ])
    );
    assert_eq!(
        body("∑_(i=1)^n i"),
        json!([
            node(
                "Math::Function::Sum",
                json!({
                    "parameter_one": formula(vec![
                        plain("i"),
                        sym("Equal"),
                        num("1"),
                    ]),
                    "parameter_two": plain("n"),
                    "parameter_three": null,
                })
            ),
            plain("i"),
        ])
    );
}

#[test]
fn matrices_vectors_and_cases() {
    let pm = |rows: Vec<Value>| {
        node(
            "Math::Function::Table::Pmatrix",
            json!({
                "options": {},
                "open_paren": paren("Lround"),
                "close_paren": paren("Rround"),
                "value": rows,
            }),
        )
    };
    assert_eq!(
        body("mat(1, 2; 3, 4)"),
        json!([pm(vec![
            tr(vec![td(vec![num("1")]), td(vec![num("2")])]),
            tr(vec![td(vec![num("3")]), td(vec![num("4")])]),
        ])])
    );
    assert_eq!(
        body("mat(delim: \"[\", 1, 2; 3, 4)"),
        json!([node(
            "Math::Function::Table::Bmatrix",
            json!({
                "options": {},
                "open_paren": paren("Lsquare"),
                "close_paren": paren("Rsquare"),
                "value": [
                    tr(vec![td(vec![num("1")]), td(vec![num("2")])]),
                    tr(vec![td(vec![num("3")]), td(vec![num("4")])]),
                ],
            })
        )])
    );
    assert_eq!(
        body("mat(delim: none, 1, 2; 3, 4)"),
        json!([node(
            "Math::Function::Table::Matrix",
            json!({
                "options": {},
                "open_paren": null,
                "close_paren": null,
                "value": [
                    tr(vec![td(vec![num("1")]), td(vec![num("2")])]),
                    tr(vec![td(vec![num("3")]), td(vec![num("4")])]),
                ],
            })
        )])
    );
    assert_eq!(
        body("mat(delim: \"|\", 1; 2)"),
        json!([node(
            "Math::Function::Table::Vmatrix",
            json!({
                "options": {},
                "open_paren": paren("Vert"),
                "close_paren": paren("Vert"),
                "value": [
                    tr(vec![td(vec![num("1")])]),
                    tr(vec![td(vec![num("2")])]),
                ],
            })
        )])
    );
    assert_eq!(
        body("vec(1, 2, 3)"),
        json!([pm(vec![
            tr(vec![td(vec![num("1")])]),
            tr(vec![td(vec![num("2")])]),
            tr(vec![td(vec![num("3")])]),
        ])])
    );
    assert_eq!(body("vec(a)"), json!([accent("Vec", plain("a"))]));
    assert_eq!(
        body("binom(n, k)"),
        json!([pm(vec![
            tr(vec![td(vec![plain("n")])]),
            tr(vec![td(vec![plain("k")])]),
        ])])
    );
    assert_eq!(
        body("cases(1 & \"if\" x > 0, 0 & \"otherwise\")"),
        json!([node(
            "Math::Function::Table::Cases",
            json!({
                "options": {},
                "open_paren": paren("Lcurly"),
                "close_paren": paren("Rcurly"),
                "value": [
                    tr(vec![
                        td(vec![num("1")]),
                        td(vec![text("if"), plain("x"), sym("Greater"), num("0")]),
                    ]),
                    tr(vec![
                        td(vec![num("0")]),
                        td(vec![text("otherwise")]),
                    ]),
                ],
            })
        )])
    );
}

#[test]
fn fences_abs_norm_floor_ceil_and_lr() {
    assert_eq!(
        body("(a + b)"),
        json!([fenced(
            paren("Lround"),
            vec![plain("a"), sym("Plus"), plain("b")],
            paren("Rround")
        )])
    );
    assert_eq!(
        body("[a]"),
        json!([fenced(paren("Lsquare"), vec![plain("a")], paren("Rsquare"))])
    );
    assert_eq!(
        body("{a}"),
        json!([fenced(paren("Lcurly"), vec![plain("a")], paren("Rcurly"))])
    );
    assert_eq!(
        body("|x|"),
        json!([paren("Vert"), plain("x"), paren("Vert")])
    );
    assert_eq!(
        body("abs(x/2)"),
        json!([fenced(
            paren("Vert"),
            vec![frac(plain("x"), num("2"))],
            paren("Vert")
        )])
    );
    assert_eq!(
        body("norm(x)"),
        json!([fenced(paren("Norm"), vec![plain("x")], paren("Norm"))])
    );
    assert_eq!(
        body("floor(x)"),
        json!([fenced(paren("Lfloor"), vec![plain("x")], paren("Rfloor"))])
    );
    assert_eq!(
        body("ceil(x)"),
        json!([fenced(paren("Lceil"), vec![plain("x")], paren("Rceil"))])
    );
    // lr keeps the delimiters of a delimited argument ...
    assert_eq!(
        body("lr((a + b))"),
        json!([fenced(
            paren("Lround"),
            vec![plain("a"), sym("Plus"), plain("b")],
            paren("Rround")
        )])
    );
    assert_eq!(
        body("lr([a/b])"),
        json!([fenced(
            paren("Lsquare"),
            vec![frac(plain("a"), plain("b"))],
            paren("Rsquare")
        )])
    );
    // ... and takes the first and last argument tokens as fences otherwise.
    assert_eq!(
        body("lr(|x|)"),
        json!([fenced(paren("Vert"), vec![plain("x")], paren("Vert"))])
    );
    assert_eq!(
        body("lr(]sum_(x=1)^n])"),
        json!([fenced(
            paren("Rsquare"),
            vec![node(
                "Math::Function::Sum",
                json!({
                    "parameter_one": formula(vec![
                        plain("x"),
                        sym("Equal"),
                        num("1"),
                    ]),
                    "parameter_two": plain("n"),
                    "parameter_three": null,
                })
            )],
            paren("Rsquare")
        )])
    );
    assert_eq!(
        body("lr(size: #50%, (x))"),
        json!([fenced(paren("Lround"), vec![plain("x")], paren("Rround"))])
    );
}

#[test]
fn accents_styles_primes_and_calls() {
    assert_eq!(body("hat(x)"), json!([accent("Hat", plain("x"))]));
    assert_eq!(body("bar(x)"), json!([accent("Bar", plain("x"))]));
    assert_eq!(body("tilde(x)"), json!([accent("Tilde", plain("x"))]));
    assert_eq!(body("vec(x)"), json!([accent("Vec", plain("x"))]));
    assert_eq!(body("dot(x)"), json!([accent("Dot", plain("x"))]));
    assert_eq!(body("dot.double(x)"), json!([accent("Ddot", plain("x"))]));
    assert_eq!(body("overline(x)"), json!([accent("Bar", plain("x"))]));
    assert_eq!(body("underline(x)"), json!([accent("Ul", plain("x"))]));
    assert_eq!(
        body("hat(x + 1)"),
        json!([accent(
            "Hat",
            formula(vec![plain("x"), sym("Plus"), num("1")])
        )])
    );
    assert_eq!(
        body("upright(d)"),
        json!([node(
            "Math::Function::FontStyle::Normal",
            json!({"parameter_one": plain("d"), "parameter_two": "normal"})
        )])
    );
    assert_eq!(
        body("bold(A)"),
        json!([node(
            "Math::Function::FontStyle::Bold",
            json!({"parameter_one": plain("A"), "parameter_two": "bold"})
        )])
    );
    assert_eq!(
        body("italic(v)"),
        json!([node(
            "Math::Function::FontStyle::Italic",
            json!({"parameter_one": plain("v"), "parameter_two": "italic"})
        )])
    );
    assert_eq!(
        body("bb(R)"),
        json!([node(
            "Math::Function::FontStyle::DoubleStruck",
            json!({"parameter_one": plain("R"), "parameter_two": "double-struck"})
        )])
    );
    // primes attach to the base as the source Prime symbol.
    assert_eq!(
        body("f'(x)"),
        json!([
            plain("f"),
            sym("Prime"),
            fenced(paren("Lround"), vec![plain("x")], paren("Rround")),
        ])
    );
    assert_eq!(body("x''"), json!([plain("x"), sym("Prime"), sym("Prime")]));
    assert_eq!(
        body("f(x)^2"),
        json!([
            plain("f"),
            power(
                fenced(paren("Lround"), vec![plain("x")], paren("Rround")),
                num("2")
            ),
        ])
    );
    assert_eq!(
        body("attach(a, t: i, b: j)"),
        json!([power_base(plain("a"), plain("j"), plain("i"))])
    );
    assert_eq!(body("op(\"lim\", limits: #true)"), json!([text("lim")]));
    assert_eq!(
        body("cancel(x)"),
        json!([node(
            "Math::Function::Cancel",
            json!({"parameter_one": plain("x")})
        )])
    );
}

#[test]
fn text_and_spacing() {
    assert_eq!(
        body("x space y quad z"),
        json!([
            plain("x"),
            sym("Space"),
            plain("y"),
            sym("Quad"),
            plain("z"),
        ])
    );
    assert_eq!(
        body("x thin y med z wide"),
        json!([
            plain("x"),
            sym("Space"),
            plain("y"),
            sym("Medsp"),
            plain("z"),
            sym("Quad"),
            sym("Quad"),
        ])
    );
    assert_eq!(
        body("cases(0 & \"otherwise\")"),
        json!([node(
            "Math::Function::Table::Cases",
            json!({
                "options": {},
                "open_paren": paren("Lcurly"),
                "close_paren": paren("Rcurly"),
                "value": [tr(vec![
                    td(vec![num("0")]),
                    td(vec![text("otherwise")]),
                ])],
            })
        )])
    );
}

#[test]
fn request_envelopes_and_refusals() {
    let ok = plurimath::request(&json!({
        "op": "parse",
        "format": "typst",
        "input": "x^2",
        "options": {},
    }));
    assert_eq!(ok["ok"], true);
    assert_eq!(ok["abi_version"], 1);
    assert_eq!(ok["model"], plurimath::parse("x^2", "typst").unwrap());
    assert_eq!(
        plurimath::parse("$x^2$", "typst").unwrap()["fields"]["value"],
        body("x^2")
    );

    let bad = plurimath::request(&json!({
        "op": "parse",
        "format": "typst",
        "input": "frac(",
        "options": {},
    }));
    assert_eq!(bad["ok"], false);
    assert_eq!(bad["error"]["code"], "PARSE_ERROR");
    assert_eq!(bad["error"]["source_class"], "Plurimath::Math::ParseError");
    assert_eq!(bad["error"]["byte_offset"], 4);
    assert_eq!(
        plurimath::parse("frac(", "typst").unwrap_err(),
        bad["error"]
    );

    let unported = plurimath::request(&json!({
        "op": "parse",
        "format": "typst",
        "input": "highlight(x)",
        "options": {},
    }));
    assert_eq!(unported["ok"], false);
    assert_eq!(unported["error"]["code"], "unported_capability");
    assert!(unported["error"]["message"]
        .as_str()
        .unwrap()
        .contains("highlight"));

    let hash = plurimath::request(&json!({
        "op": "parse",
        "format": "typst",
        "input": "#let x = 1",
        "options": {},
    }));
    assert_eq!(hash["ok"], false);
    assert_eq!(hash["error"]["code"], "unported_capability");

    let locale = plurimath::request(&json!({
        "op": "parse",
        "format": "typst",
        "input": "x",
        "options": {"locale": "de"},
    }));
    assert_eq!(locale["ok"], false);
    assert_eq!(locale["error"]["code"], "PARSE_OPTION_ERROR");

    let deep = plurimath::request(&json!({
        "op": "parse",
        "format": "typst",
        "input": format!("{}x{}", "(".repeat(200), ")".repeat(200)),
        "options": {},
    }));
    assert_eq!(deep["ok"], false);
    assert_eq!(deep["error"]["code"], "resource_limit");

    assert!(plurimath::parse("x", "typst-not-a-format").is_err());
    let unknown = plurimath::request(&json!({
        "op": "parse",
        "format": "typst-not-a-format",
        "input": "x",
        "options": {},
    }));
    assert_eq!(unknown["ok"], false);
}

#[test]
fn models_write_through_the_source_writers() {
    for input in [
        "x^2",
        "a/b",
        "sqrt(x)",
        "root(3, x)",
        "sin x",
        "lim_(x -> 0) f(x)",
        "sum_(i=1)^n i",
        "integral_0^1 x dif x",
        "mat(1, 2; 3, 4)",
        "cases(1 & \"if\" x > 0, 0 & \"otherwise\")",
        "abs(x)",
        "norm(x)",
        "floor(x)",
        "ceil(x)",
        "hat(x)",
        "upright(d)",
        "bold(A)",
        "alpha + beta <= gamma",
        "x in NN",
        "vec(1, 2, 3)",
        "lr([a/b])",
        "frac(a, b)",
        "text(\"hi\")",
    ] {
        let model = plurimath::parse(input, "typst").unwrap();
        for format in [
            "mathml",
            "latex",
            "asciimath",
            "unicodemath",
            "html",
            "omml",
        ] {
            let written = writer::write(&model, format, &json!({}));
            assert!(
                written.as_ref().is_ok_and(|text| !text.is_empty()),
                "{input} -> {format}: {written:?}"
            );
        }
    }
}
