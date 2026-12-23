//! Source-justified tests on numbers outside the formatter66 corpus. Each
//! expectation is derived by hand from the cited Ruby method, not from this
//! implementation.

use super::*;

fn base_profile(precision: RubyValue) -> FormatterProfile {
    FormatterProfile::Base {
        locale: RubyValue::str("en"),
        localize_number: RubyValue::Nil,
        localizer_symbols: HashArg::empty(),
        authority: RubyValue::Nil,
        format: RubyValue::Nil,
        precision,
    }
}

fn map(pairs: &[(&str, RubyValue)]) -> HashArg {
    HashArg::Hash(SymbolMap::from_pairs(pairs))
}

fn out(
    profile: &FormatterProfile,
    n: &str,
    w: TargetWriter,
    format: &[(&str, RubyValue)],
) -> String {
    match format_number_for_writer(n, None, w, profile, &map(format)) {
        Ok(WriterOutput::Text(t)) => t,
        Ok(WriterOutput::Xml(x)) => x.to_compact(),
        Err(e) => format!("ERR {}", e.ruby_class()),
    }
}

fn s(n: &str, format: &[(&str, RubyValue)]) -> String {
    out(
        &base_profile(RubyValue::Nil),
        n,
        TargetWriter::PlainText,
        format,
    )
}

use RubyValue::{Int, Nil};
fn st(v: &str) -> RubyValue {
    RubyValue::str(v)
}

#[test]
fn plain_decimal_keeps_scale_and_groups_integer() {
    // PrecisionResolver -> Source#decimal_precision (3); Integer#format_groups.
    assert_eq!(s("1234567.891", &[]), "1,234,567.891");
    assert_eq!(s("-0.5e3", &[]), "-500");
    assert_eq!(s("12e-3", &[]), "0.012");
}

#[test]
fn precision_truncates_never_rounds() {
    // Source#apply_precision slices fraction[0...size].
    let p = base_profile(Int(2));
    assert_eq!(out(&p, "2.999", TargetWriter::PlainText, &[]), "2.99");
    assert_eq!(out(&p, "7", TargetWriter::PlainText, &[]), "7.00");
}

#[test]
fn scientific_and_engineering_notation() {
    // notation_parts: "0.000123" -> digits "123", exponent -4; precision 2.
    assert_eq!(
        s("-0.000123", &[("notation", st("scientific"))]),
        "-1.23 \u{d7} 10^-4"
    );
    // engineering: exponent 5 -> 3, integer "123", budget 6-3.
    assert_eq!(
        s("123456", &[("notation", st("engineering"))]),
        "123.456 \u{d7} 10^3"
    );
    // engineering negative exponent: -4 % 3 == 2 -> 10^-6, "12".ljust(3,"0").
    assert_eq!(
        s("0.00012", &[("notation", st("engineering"))]),
        "120 \u{d7} 10^-6"
    );
    assert_eq!(
        s(
            "12345",
            &[
                ("notation", st("e")),
                ("e", st("E")),
                ("exponent_sign", st("plus"))
            ]
        ),
        "1.2345E+4"
    );
}

#[test]
fn exponent_sign_plus_signs_a_zero_exponent() {
    // plurimath#678: the sign covers every exponent that is not negative, the
    // zero one included, as ISO 2533's tables typeset it; bare by default.
    let plus = [("notation", st("e")), ("exponent_sign", st("plus"))];
    assert_eq!(s("5", &plus), "5e+0");
    let carry = [
        ("notation", st("e")),
        ("digit_count", Int(2)),
        ("exponent_sign", st("plus")),
    ];
    assert_eq!(s("9.999", &carry), "10e+0");
    assert_eq!(s("5", &[("notation", st("e"))]), "5e0");
    assert_eq!(
        s("9.999", &[("notation", st("e")), ("digit_count", Int(2))]),
        "10e0"
    );
}

#[test]
fn base_conversion_profiles_keep_exact_digits_under_padding() {
    let binary = [
        ("base", Int(2)),
        ("base_postfix", st("b")),
        ("group_digits", Int(4)),
        ("group", st(" ")),
        ("padding_group_digits", Int(4)),
        ("significant", Int(4)),
    ];
    assert_eq!(s("23", &binary), "0001 0111b");
    assert_eq!(s("234", &binary), "1110 1010b");
    assert_eq!(s("23456", &binary), "0101 1011 1010 0000b");
    assert_eq!(s("123456", &binary), "0001 1110 0010 0100 0000b");

    let hex_bytes = [
        ("base", Int(16)),
        ("base_postfix", st("h")),
        ("group_digits", Int(2)),
        ("group", st("h ")),
        ("padding_digits", Int(2)),
        ("padding_group_digits", Int(2)),
        ("hex_capital", RubyValue::Bool(true)),
        ("significant", Int(2)),
    ];
    assert_eq!(s("23", &hex_bytes), "17h");
    assert_eq!(s("234", &hex_bytes), "EAh");
    assert_eq!(s("23456", &hex_bytes), "5Bh A0h");
    assert_eq!(s("123456", &hex_bytes), "01h E2h 40h");

    let hex_0x = [
        ("base", Int(16)),
        ("base_prefix", st("0x")),
        ("group_digits", Int(2)),
        ("group", st(" 0x")),
        ("padding_group_digits", Int(2)),
        ("hex_capital", RubyValue::Bool(true)),
        ("significant", Int(2)),
    ];
    assert_eq!(s("23456", &hex_0x), "0x5B 0xA0");
    assert_eq!(s("123456", &hex_0x), "0x01 0xE2 0x40");

    let octal = [
        ("base", Int(8)),
        ("base_prefix", st("\\")),
        ("group_digits", Int(3)),
        ("group", st("\\")),
        ("padding_group_digits", Int(3)),
        ("significant", Int(3)),
    ];
    assert_eq!(s("23", &octal), "\\027");
    assert_eq!(s("23456", &octal), "\\055\\640");
    assert_eq!(s("123456", &octal), "\\361\\100");

    let unicode = [
        ("base", Int(16)),
        ("base_prefix", st("U+")),
        ("group_digits", Int(4)),
        ("padding_group_digits", Int(4)),
        ("hex_capital", RubyValue::Bool(true)),
        ("significant", Int(4)),
    ];
    assert_eq!(s("123456", &unicode), "U+0001,E240");

    assert_eq!(
        s(
            "12345",
            &[
                ("padding_digits", Int(2)),
                ("padding_group_digits", Int(2)),
                ("group_digits", Int(2)),
                ("group", st(" ")),
            ]
        ),
        "01 23 45"
    );
}

#[test]
fn significant_carry_drops_decimal_point() {
    // Significant#increment_fractional overflows "" and the point is dropped.
    assert_eq!(s("9.996", &[("significant", Int(3))]), "10");
    assert_eq!(s("123456", &[("significant", Int(2))]), "120,000");
}

#[test]
fn digit_count_rounds_into_new_integer_digit() {
    // Fraction#round_base_string + round_integer pops one fraction digit.
    assert_eq!(s("99.996", &[("digit_count", Int(4))]), "100.0");
    assert_eq!(s("1.5", &[("digit_count", Int(4))]), "1.500");
}

#[test]
fn hex_with_fraction_and_semantic_writers() {
    // change_base("5", 1): 0.5*16 = 8; hex_capital true upcases digits only.
    let p = base_profile(Nil);
    let f = [("base", Int(16)), ("hex_capital", RubyValue::Bool(true))];
    assert_eq!(out(&p, "-255.5", TargetWriter::PlainText, &f), "-0xFF.8");
    assert_eq!(out(&p, "-255.5", TargetWriter::AsciiMath, &f), "-FF.8_(16)");
    assert_eq!(
        out(&p, "-255.5", TargetWriter::Latex, &f),
        "-\\mathrm{FF.8}_{16}"
    );
    assert_eq!(
        out(&p, "-255.5", TargetWriter::Html, &f),
        "-FF.8<sub>16</sub>"
    );
    assert_eq!(
        out(&p, "-255.5", TargetWriter::MathMl, &f),
        "<mrow><mo>-</mo><msub><mn>FF.8</mn><mn>16</mn></msub></mrow>"
    );
}

#[test]
fn literal_prefix_disables_semantic_base() {
    let f = [
        ("base", Int(16)),
        ("hex_capital", st("numbers_only")),
        ("base_prefix", st("#")),
    ];
    let p = base_profile(Nil);
    // Integer#format_groups still groups target-base digits (default 3).
    assert_eq!(out(&p, "48879", TargetWriter::AsciiMath, &f), "#B,EEF");
    let f4 = [
        f[0].clone(),
        f[1].clone(),
        f[2].clone(),
        ("group_digits", Int(4)),
    ];
    assert_eq!(
        out(&p, "48879", TargetWriter::MathMl, &f4),
        "<mn>#BEEF</mn>"
    );
}

#[test]
fn binary_padding_groups_and_exact_fraction() {
    let f = [
        ("base", Int(2)),
        ("padding_group_digits", Int(4)),
        ("group_digits", Int(4)),
        ("group", st(" ")),
    ];
    assert_eq!(s("37", &f), "0b0010 0101");
    // 0.1 in base 2, 8 digits by exact Rational stepping: 00011001.
    let p = base_profile(Int(8));
    assert_eq!(
        out(&p, "0.1", TargetWriter::PlainText, &[("base", Int(2))]),
        "0b0.00011001"
    );
}

#[test]
fn bignum_base_conversion_is_exact() {
    assert_eq!(
        s(
            "18446744073709551616",
            &[("base", Int(16)), ("group_digits", Int(0))]
        ),
        "0x10000000000000000"
    );
    assert_eq!(
        s("1e30", &[("base", Int(8)), ("group_digits", Int(0))]),
        "0o1447626234640431647336510000000000"
    );
}

#[test]
fn number_base_attribute_reads_alphanumeric_digits() {
    // Number#format_value_with_options merges base:; Source uses to_i(16).
    let p = base_profile(Nil);
    let r = format_number_for_writer("ff", Some(16), TargetWriter::AsciiMath, &p, &HashArg::Nil);
    assert_eq!(r, Ok(WriterOutput::Text("ff_(16)".into())));
}

#[test]
fn localize_number_template_and_locales() {
    let p = FormatterProfile::Base {
        locale: RubyValue::str("en"),
        localize_number: RubyValue::str("#,##0.### #"),
        localizer_symbols: HashArg::Nil,
        authority: RubyValue::Nil,
        format: RubyValue::Nil,
        precision: Nil,
    };
    assert_eq!(
        out(&p, "1234.56789", TargetWriter::PlainText, &[]),
        "1,234.567\u{a0}89"
    );
    let de = FormatterProfile::Base {
        locale: RubyValue::sym("de"),
        localize_number: Nil,
        localizer_symbols: HashArg::Nil,
        authority: RubyValue::Nil,
        format: RubyValue::Nil,
        precision: Nil,
    };
    assert_eq!(
        out(&de, "1234567.5", TargetWriter::PlainText, &[]),
        "1.234.567,5"
    );
    // Explicit nil decimal renders without a separator.
    assert_eq!(s("1.5", &[("decimal", Nil)]), "15");
}

#[test]
fn standard_defaults_override_locale() {
    let p = FormatterProfile::Standard {
        locale: RubyValue::str("fr"),
        string_format: Nil,
        options: HashArg::empty(),
        precision: Nil,
    };
    assert_eq!(
        out(&p, "9876.54321", TargetWriter::PlainText, &[]),
        "9,876.543'21"
    );
    assert_eq!(
        out(&p, "0.5", TargetWriter::Omml, &[("notation", st("scientific"))]),
        "<m:sSup><m:sSupPr><m:ctrlPr><w:rPr><w:rFonts w:ascii=\"Cambria Math\" w:hAnsi=\"Cambria Math\"/><w:i/></w:rPr></m:ctrlPr></m:sSupPr><m:e><m:r><m:t>5</m:t></m:r><m:r><m:t> x </m:t></m:r><m:r><m:t>10</m:t></m:r></m:e><m:sup><m:r><m:t>-1</m:t></m:r></m:sup></m:sSup>"
    );
}

#[test]
fn explicit_ruby_error_classes() {
    assert_eq!(s("12a", &[]), "ERR Plurimath::Errors::InvalidNumber");
    assert_eq!(
        s("12", &[("base", Int(3))]),
        "ERR Plurimath::Errors::UnsupportedBase"
    );
    assert_eq!(
        s(
            "1",
            &[("padding_digits", Int(3)), ("padding_group_digits", Int(2))]
        ),
        "ERR Plurimath::ConfigurationError"
    );
    assert_eq!(
        s("1", &[("significant", Int(-1))]),
        "ERR Plurimath::ConfigurationError"
    );
    assert_eq!(
        s("1", &[("precision", st("x"))]),
        "ERR Plurimath::ConfigurationError"
    );
    assert_eq!(
        s("1", &[("group", RubyValue::Bool(false))]),
        "ERR Plurimath::ConfigurationError"
    );
    let bad = FormatterProfile::Standard {
        locale: Nil,
        string_format: Nil,
        options: HashArg::NotHash(Int(1)),
        precision: Nil,
    };
    assert_eq!(
        out(&bad, "1", TargetWriter::PlainText, &[]),
        "ERR Plurimath::ConfigurationError"
    );
    let sym_template = FormatterProfile::Base {
        locale: Nil,
        localize_number: RubyValue::sym("#,##0.### #"),
        localizer_symbols: HashArg::Nil,
        authority: RubyValue::Nil,
        format: RubyValue::Nil,
        precision: Nil,
    };
    assert_eq!(
        out(&sym_template, "1", TargetWriter::PlainText, &[]),
        "ERR Plurimath::ConfigurationError"
    );
}

#[test]
fn numeric_string_options_are_coerced() {
    // coerce_integer: Integer("4", 10); base "16" normalizes to 16.
    assert_eq!(
        s("1234567", &[("group_digits", st("4")), ("group", st("_"))]),
        "123_4567"
    );
    assert_eq!(s("255", &[("base", st("16"))]), "0xff");
}

fn with_base(n: &str, base: i64, w: TargetWriter) -> String {
    match format_number_for_writer(n, Some(base), w, &base_profile(Nil), &HashArg::Nil) {
        Ok(WriterOutput::Text(t)) => t,
        Ok(WriterOutput::Xml(x)) => x.to_compact(),
        Err(e) => format!("ERR {}", e.ruby_class()),
    }
}

#[test]
fn non_decimal_source_uses_string_to_i_prefix_scan() {
    // Source#parse_decimal: "1g".to_i(16) == 1; "0x1f".to_i(16) == 31.
    assert_eq!(with_base("1g", 16, TargetWriter::AsciiMath), "1_(16)");
    assert_eq!(with_base("-0x1f", 16, TargetWriter::AsciiMath), "-1f_(16)");
    // Digits-only text stays a decimal magnitude even under base 2 (and the
    // default group_digits 3 still applies).
    assert_eq!(with_base("10", 2, TargetWriter::PlainText), "0b1,010");
    // Radix outside String#to_i range fails in Source before BaseNotation.
    assert_eq!(
        with_base("zz", 37, TargetWriter::PlainText),
        "ERR ArgumentError"
    );
    // String#to_i(0) auto-detects and never raises, so base 0 reaches
    // BaseNotation.validate! (UnsupportedBase), unlike radix 1 (ArgumentError).
    assert_eq!(
        s("ff", &[("base", Int(0))]),
        "ERR Plurimath::Errors::UnsupportedBase"
    );
    assert_eq!(s("ff", &[("base", Int(1))]), "ERR ArgumentError");
    // A String base is non-decimal for Source; "ff".to_i("16") is a TypeError.
    assert_eq!(s("ff", &[("base", st("16"))]), "ERR TypeError");
    // decimal_input? accepts "1.2.3" but BigDecimal() rejects it.
    assert_eq!(s("1.2.3", &[("base", Int(16))]), "ERR ArgumentError");
}

#[test]
fn explicit_zero_precision_and_notation() {
    let p = base_profile(Int(0));
    // engineering_precision: explicit 0 falls through to inference (6 - 3).
    assert_eq!(
        out(
            &p,
            "123456",
            TargetWriter::PlainText,
            &[("notation", st("engineering"))]
        ),
        "123.456 \u{d7} 10^3"
    );
    // e notation honours the resolved precision 0 for the coefficient.
    assert_eq!(
        out(
            &p,
            "123456",
            TargetWriter::PlainText,
            &[("notation", st("e"))]
        ),
        "1e5"
    );
    // MathML for scientific: mrow(mn coefficient, mo times, msup(10, exp)).
    assert_eq!(
        out(
            &p,
            "-4200",
            TargetWriter::MathMl,
            &[("notation", st("scientific"))]
        ),
        "<mrow><mn>-4</mn><mo>\u{d7}</mo><msup><mn>10</mn><mn>3</mn></msup></mrow>"
    );
}

#[test]
fn omml_semantic_base_structure() {
    assert_eq!(
        with_base("-5", 2, TargetWriter::Omml),
        "<m:sSub><m:sSubPr><m:ctrlPr><w:rPr><w:rFonts w:ascii=\"Cambria Math\" w:hAnsi=\"Cambria Math\"/><w:i/></w:rPr></m:ctrlPr></m:sSubPr><m:e><m:r><m:t>-101</m:t></m:r></m:e><m:sub><m:r><m:t>2</m:t></m:r></m:sub></m:sSub>"
    );
    // The t_tag path is the flat to_s.
    assert_eq!(with_base("-5", 2, TargetWriter::PlainText), "-0b101");
}

// --- the shared cases: the Ruby engine's export (plurimath#664 §3) ---------

/// `plurimath/fixtures/number-formatter/number-formatter.json` — a
/// byte-identical copy of plurimath-testsuite's `exports/number-formatter.json`
/// (`scripts/gen-formatter-tables.py` checks the copy against its sidecar).
const EXPORT: &str = include_str!("../../../fixtures/number-formatter/number-formatter.json");

fn exported_value(value: &serde_json::Value) -> RubyValue {
    match value {
        serde_json::Value::Null => RubyValue::Nil,
        serde_json::Value::Bool(flag) => RubyValue::Bool(*flag),
        serde_json::Value::String(text) => RubyValue::Str(text.clone()),
        serde_json::Value::Number(number) => {
            RubyValue::Int(number.as_i64().expect("integer option value"))
        }
        other => panic!("unexpected export value {other}"),
    }
}

fn exported_hash(value: &serde_json::Value) -> HashArg {
    match value {
        serde_json::Value::Null => HashArg::Nil,
        serde_json::Value::Object(map) => {
            let mut symbols = SymbolMap::new();
            for (key, value) in map {
                symbols.set(key, exported_value(value));
            }
            HashArg::Hash(symbols)
        }
        other => HashArg::NotHash(exported_value(other)),
    }
}

fn exported_option(value: &serde_json::Value) -> RubyValue {
    value.as_str().map(RubyValue::str).unwrap_or(RubyValue::Nil)
}

/// `build_formatter` on the export script, per profile.
fn exported_profile(case: &serde_json::Value) -> FormatterProfile {
    let locale = case["locale"].as_str().expect("locale").to_string();
    let localize_number = exported_option(&case["localize_number"]);
    let symbols = &case["symbols"];
    if case["profile"] == "standard" {
        let mut options = match exported_hash(symbols) {
            HashArg::Hash(hash) => hash,
            _ => SymbolMap::new(),
        };
        options.set("authority", exported_option(&case["authority"]));
        options.set("format", exported_option(&case["format"]));
        FormatterProfile::Standard {
            locale: RubyValue::Str(locale),
            string_format: localize_number,
            options: HashArg::Hash(options),
            precision: RubyValue::Nil,
        }
    } else {
        FormatterProfile::Base {
            locale: RubyValue::Str(locale),
            localize_number,
            localizer_symbols: exported_hash(symbols),
            authority: exported_option(&case["authority"]),
            // The export script's base formatter takes no constructor
            // `format:`; the case's `format` is the per-call argument.
            format: RubyValue::Nil,
            precision: RubyValue::Nil,
        }
    }
}

/// `localized_number(input, format: call)`: a case's inline options, else
/// (base profile) its named format, else nothing.
fn exported_call(case: &serde_json::Value) -> HashArg {
    if !case["inline"].is_null() {
        return exported_hash(&case["inline"]);
    }
    if case["profile"] != "standard" && !case["format"].is_null() {
        return HashArg::NotHash(exported_option(&case["format"]));
    }
    HashArg::Nil
}

#[test]
fn replays_the_number_formatter_export() {
    replay_export_cases();
}

/// `exact_number`'s own contract (plurimath#694), measured on plurimath
/// 0.12.13: the digits as given — the pipeline would fold `007` to `7` —
/// with no digit budget applied, from the call or from an authority's named
/// format, while the symbol layers still apply.
#[test]
fn exact_number_keeps_the_digits_as_given() {
    let formatter = NumberFormatter::new(&base_profile(RubyValue::Nil)).expect("formatter");
    assert_eq!(
        formatter
            .exact_number("1.230", &HashArg::Nil)
            .expect("exact"),
        "1.230"
    );
    assert_eq!(
        formatter
            .exact_number("007.500", &HashArg::Nil)
            .expect("exact"),
        "007.500"
    );
    assert_eq!(
        formatter.exact_number("1.", &HashArg::Nil).expect("exact"),
        "1"
    );

    let mut budget = SymbolMap::new();
    budget.set("significant", RubyValue::Int(1));
    assert_eq!(
        formatter
            .exact_number("1.230", &HashArg::Hash(budget))
            .expect("exact"),
        "1.230"
    );

    // the exponent suffix is kept verbatim
    assert_eq!(
        formatter
            .exact_number("1.23E-5", &HashArg::Nil)
            .expect("exact"),
        "1.23E-5"
    );
}

/// An authority format that carries a digit budget (`iso-2533`'s `iso-5`):
/// `localized_number` renders `1.230` as `1,230 0 +0`, the exact rendering as
/// `1,230` — the authority's comma decimal and space grouping, digits as
/// given. A `decimal` of `nil` is refused with the gem's wording.
#[test]
fn exact_number_ignores_the_authority_budget_but_keeps_its_symbols() {
    let profile = FormatterProfile::Base {
        locale: RubyValue::str("en"),
        localize_number: RubyValue::Nil,
        localizer_symbols: HashArg::empty(),
        authority: RubyValue::str("iso-2533"),
        format: RubyValue::str("iso-5"),
        precision: RubyValue::Nil,
    };
    let formatter = NumberFormatter::new(&profile).expect("formatter");
    assert_eq!(
        formatter
            .exact_number("1.230", &HashArg::Nil)
            .expect("exact"),
        "1,230"
    );

    let mut nil_decimal = SymbolMap::new();
    nil_decimal.set("decimal", RubyValue::Nil);
    let error = formatter
        .exact_number("1.230", &HashArg::Hash(nil_decimal))
        .expect_err("a nil decimal is refused");
    assert_eq!(
        error.configuration_message().expect("configuration"),
        "invalid value nil for formatter option :decimal (expected a String; \
         without its decimal marker the number reads as another number)"
    );
}

/// The export's 66 cases through `NumberFormatter`, on whichever locale-symbol
/// path is attached when it runs. The `exact` profile answers through
/// `exact_number` (plurimath#694).
fn replay_export_cases() {
    let export: serde_json::Value = serde_json::from_str(EXPORT).expect("the export is JSON");
    let cases = export["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 66);
    let refusals = cases.iter().filter(|case| !case["error"].is_null()).count();
    assert_eq!(refusals, 5);
    for case in cases {
        let id = case["id"].as_str().expect("id");
        let input = case["input"].as_str().expect("input");
        let profile = exported_profile(case);
        let call = exported_call(case);
        let result = NumberFormatter::new(&profile).and_then(|formatter| {
            if case["profile"] == "exact" {
                formatter.exact_number(input, &call)
            } else {
                formatter.localized_number(input, &call)
            }
        });
        if let Some(expected) = case.get("expected").and_then(|value| value.as_str()) {
            assert_eq!(result.as_deref(), Ok(expected), "case {id}");
            continue;
        }
        let recorded = case["error"]["message"].as_str().expect("error message");
        match result {
            Err(error) => {
                let message = error
                    .configuration_message()
                    .unwrap_or_else(|| panic!("case {id}: non-configuration error {error:?}"));
                assert_eq!(message, recorded, "case {id}");
            }
            Ok(rendered) => {
                panic!("case {id}: rendered {rendered:?}, expected the refusal {recorded:?}")
            }
        }
    }
}

/// The locale-symbol authority's data directory is process-wide; the tests
/// that attach one take turns.
static CLDR_DATA_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn cldr_data_guard() -> std::sync::MutexGuard<'static, ()> {
    CLDR_DATA_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[test]
fn number_format_record_projects_as_the_gem_reads_it() {
    use super::options::symbols_from_number_format;
    use serde_json::json;

    // `table_keys.filter_map { |key, value| [key, value] if value }`: an empty
    // string is a stated symbol in Ruby and stays; nil and false go.
    // `grouping_config` states the primary size always (nil here), the
    // secondary when the record has one, and the minimum-grouping rule when
    // `to_i` puts it above the CLDR default of 1.
    let record = json!({
        "symbols": {"decimal": "", "group": false, "plusSign": "+", "minusSign": null, "percentSign": "%"},
        "grouping": {"primary": null, "secondary": 2},
        "minimum_grouping_digits": "2"
    });
    assert_eq!(
        symbols_from_number_format(&record),
        Some(SymbolMap::from_pairs(&[
            ("decimal", RubyValue::str("")),
            ("plusSign", RubyValue::str("+")),
            ("percentSign", RubyValue::str("%")),
            ("group_digits", RubyValue::Nil),
            ("secondary_group_digits", RubyValue::Int(2)),
            ("minimum_grouping_digits", RubyValue::Int(2)),
        ]))
    );
    // No symbols, no layer: the gem answers nil before it reads the grouping.
    assert_eq!(
        symbols_from_number_format(&json!({"grouping": {"primary": 3}})),
        None
    );
    let cldr_default = json!({
        "symbols": {"decimal": "."},
        "grouping": {"primary": 3},
        "minimum_grouping_digits": 1
    });
    let symbols = symbols_from_number_format(&cldr_default).unwrap();
    assert!(!symbols.has("minimum_grouping_digits"));
    assert_eq!(symbols.get("group_digits"), RubyValue::Int(3));
}

// The data crate is a dev-dependency outside Windows only (rhoella/rhoella-cldr#10).
#[cfg(not(windows))]
#[test]
fn rhoella_path_agrees_with_the_generated_table() {
    use super::formatter_locales::LOCALE_NUMBER_CONFIGS;
    use super::options::{locale_symbols, set_cldr_data_dir, table_locale_symbols};

    let _guard = cldr_data_guard();
    // A host's rhoella-cldr directory: the sealed bake as the data crate
    // embeds it, materialized so the rhoella engine reads it as it reads any
    // installed package (it re-verifies every seal itself).
    let dir = std::env::temp_dir().join(format!("plurimath-rhoella-cldr-{}", std::process::id()));
    // The manifest is the seal itself, not an artifact: the engine reads it first.
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("manifest.json"), rhoella_cldr::MANIFEST_BYTES).unwrap();
    for name in rhoella_cldr::artifact_names() {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, rhoella_cldr::artifact_bytes(name).unwrap()).unwrap();
    }
    rhoella_cldr::verify().unwrap();
    set_cldr_data_dir(Some(dir.clone()));

    // The table is the Ruby engine's resolution through rhoella: the rhoella
    // engine reading the same bake must agree with it on every locale, or the
    // table is stale against its own authority.
    let locales: Vec<&str> = LOCALE_NUMBER_CONFIGS
        .iter()
        .map(|config| config.locale)
        .collect();
    assert_eq!(locales.len(), 96);
    for locale in &locales {
        let answered = rhoella::number_format(locale);
        assert!(
            matches!(answered, Ok(Some(_))),
            "{locale}: rhoella answered {answered:?}"
        );
        let rhoella_symbols = locale_symbols(locale);
        assert!(
            ruby_hash_eq(&rhoella_symbols, &table_locale_symbols(locale)),
            "{locale}: {rhoella_symbols:?}"
        );
    }
    replay_export_cases();

    set_cldr_data_dir(None);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ruby_hash_eq(
        &locale_symbols("en"),
        &table_locale_symbols("en")
    ));
}

/// Ruby's `Hash#==`: order-insensitive. The gem's own two paths order their
/// keys differently (`rhoella_locale_symbols` projects `table_keys` and merges
/// the grouping after; the hand table keeps its own order), as this port's do.
fn ruby_hash_eq(left: &SymbolMap, right: &SymbolMap) -> bool {
    let sorted = |map: &SymbolMap| {
        let mut pairs = map.0.clone();
        pairs.sort_by(|a, b| a.0.cmp(&b.0));
        pairs
    };
    sorted(left) == sorted(right)
}

#[test]
fn cldr_data_dir_operation_states_the_directory_and_refuses_other_values() {
    let _guard = cldr_data_guard();
    let attached = crate::request_json(br#"{"op":"cldr_data_dir","path":"/nowhere"}"#);
    assert_eq!(attached["ok"], true);
    assert_eq!(attached["cldr_data_dir"], "/nowhere");
    let detached = crate::request_json(br#"{"op":"cldr_data_dir","path":null}"#);
    assert_eq!(detached["ok"], true);
    assert!(detached["cldr_data_dir"].is_null());
    let refused = crate::request_json(br#"{"op":"cldr_data_dir","path":123}"#);
    assert_eq!(refused["ok"], false);
    assert_eq!(
        refused["error"]["message"],
        "cldr_data_dir: path must be a string or null"
    );
}

// --- the option schema (plurimath#747) --------------------------------------

/// `Plurimath::Formatter::OptionSchema` as the export carries it: the one
/// machine-readable definition of the formatter options. This holds the Rust
/// formatter's mirrored metadata and validation to that schema.
#[test]
fn option_schema_mirrors_the_rust_formatter() {
    let export: serde_json::Value = serde_json::from_str(EXPORT).expect("the export is JSON");
    let schema = export["option_schema"].as_object().expect("option_schema");
    assert_eq!(schema.len(), 23);

    // The standard profile's defaults layer: the keys `standard_defaults`
    // applies, and the schema's `default` value for each.
    let defaults = standard_defaults();
    let mut layer: Vec<&str> = schema
        .iter()
        .filter(|(_, spec)| spec["defaults_layer"] == true)
        .map(|(key, _)| key.as_str())
        .collect();
    layer.sort_unstable();
    let mut rust_keys: Vec<&str> = defaults.iter().map(|(key, _)| *key).collect();
    rust_keys.sort_unstable();
    assert_eq!(layer, rust_keys);
    for (key, value) in &defaults {
        assert!(
            schema_default_matches(value, &schema[*key]["default"]),
            "schema default for {key} does not match the Rust default {}",
            value.inspect()
        );
    }

    // The hanging enum: the schema's values are the ones the refusal lists.
    let hanging: Vec<&str> = schema["hanging"]["values"]
        .as_array()
        .expect("hanging values")
        .iter()
        .map(|value| value.as_str().expect("value string"))
        .collect();
    assert_eq!(hanging, vec!["isolate", "fold"]);
    let error = standard_profile_with(&[("hanging", RubyValue::str("drop"))])
        .localized_number("1234.5", &HashArg::Nil)
        .expect_err("hanging drop is refused");
    assert_eq!(
        error.configuration_message().expect("configuration"),
        format!(
            "invalid value :drop for formatter option :hanging (expected one of {})",
            hanging.join(", ")
        )
    );

    // Each schema type's refusals hold for the option the schema names.
    for (key, spec) in schema {
        let refusal = match spec["type"].as_str().expect("type") {
            "integer" => RubyValue::Int(-1),
            "separator" => RubyValue::Bool(true),
            "symbol" => RubyValue::Int(5),
            "hex_capital" => RubyValue::Int(5),
            _ => continue,
        };
        let formatter = standard_profile_with(&[(key.as_str(), refusal)]);
        let error = formatter
            .localized_number("1234.5", &HashArg::Nil)
            .expect_err(key);
        let message = error.configuration_message().unwrap_or_default();
        assert!(message.contains(&format!(":{key}")), "{key}: {message}");
    }
}

fn standard_profile_with(options: &[(&str, RubyValue)]) -> NumberFormatter {
    NumberFormatter::new(&FormatterProfile::Standard {
        locale: RubyValue::str("en"),
        string_format: RubyValue::Nil,
        options: map(options),
        precision: RubyValue::Nil,
    })
    .expect("formatter")
}

fn schema_default_matches(value: &RubyValue, default: &serde_json::Value) -> bool {
    match default {
        serde_json::Value::Null => value.is_nil(),
        serde_json::Value::Number(number) => {
            matches!(value, RubyValue::Int(i) if Some(*i) == number.as_i64())
        }
        serde_json::Value::String(text) => value.string_or_symbol() == Some(text.as_str()),
        serde_json::Value::Bool(flag) => matches!(value, RubyValue::Bool(v) if v == flag),
        _ => false,
    }
}
