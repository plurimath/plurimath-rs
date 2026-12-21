//! `FormatOptions`, `SymbolResolver`, `PrecisionResolver` and locale lookup.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Once;

use super::formatter_locales::LOCALE_NUMBER_CONFIGS;
use super::locales::LOCALES;
use super::source::Source;
use super::value::{kernel_integer_base10, RubyValue, SymbolMap};
use super::{ConfigErrorKind, FormatterError};

/// `NumberFormatter#supported_locale`: String/Symbol present in
/// `SupportedLocales::LOCALES`, else `:en`; never raises.
pub(crate) fn supported_locale(locale: &RubyValue) -> &'static str {
    if let Some(name) = locale.string_or_symbol() {
        if let Some((key, _, _)) = LOCALES.iter().find(|(k, _, _)| *k == name) {
            return key;
        }
    }
    "en"
}

/// `SymbolResolver#locale_symbols` (`symbol_resolver.rb:45`): rhoella first, the
/// table as the fallback — `rhoella_locale_symbols || LOCALES[locale]`. CLDR 49
/// through rhoella is the locale-symbol authority (plurimath#641): when a data
/// directory is attached (`set_cldr_data_dir`, or `RHOELLA_CLDR_DATA`), the
/// locale's symbols come from `rhoella::number_format`; without one — every
/// native build until a host attaches it — the generated table answers, as the
/// gem's `SymbolResolver` falls back.
pub(super) fn locale_symbols(locale: &str) -> SymbolMap {
    rhoella_locale_symbols(locale).unwrap_or_else(|| table_locale_symbols(locale))
}

/// Whether a rhoella data directory is attached for this process: the facade's
/// `cldr_data_dir` operation, or the `RHOELLA_CLDR_DATA` directory the rhoella
/// engine itself reads (looked at once). False, the rhoella engine is never
/// asked, so a runtime without data pays nothing per number.
static RHOELLA_DATA: AtomicBool = AtomicBool::new(false);
static RHOELLA_DATA_ENV: Once = Once::new();

/// Points the rhoella engine at a rhoella-cldr data directory (`None` detaches
/// it), resetting the engine's caches: the host's half of the config path.
pub(crate) fn set_cldr_data_dir(dir: Option<PathBuf>) {
    rhoella::cldr_data::set_data_dir(dir.clone());
    RHOELLA_DATA.store(dir.is_some(), Ordering::Relaxed);
}

fn rhoella_data_attached() -> bool {
    RHOELLA_DATA_ENV.call_once(|| {
        if std::env::var_os("RHOELLA_CLDR_DATA").is_some_and(|value| !value.is_empty()) {
            RHOELLA_DATA.store(true, Ordering::Relaxed);
        }
    });
    RHOELLA_DATA.load(Ordering::Relaxed)
}

/// `SymbolResolver#rhoella_locale_symbols` (`symbol_resolver.rb:50`): the rhoella
/// engine's `number_format` for the locale, projected onto the symbol keys
/// (`symbols_from_number_format`). `None` without an attached data directory,
/// when the engine answers `None` for the locale or raises its `CldrError` (no
/// data, a seal mismatch — the gem rescues it, and `LoadError`, the same way),
/// and when the record carries no symbols; the table answers then.
fn rhoella_locale_symbols(locale: &str) -> Option<SymbolMap> {
    if !rhoella_data_attached() {
        return None;
    }
    let config = rhoella::number_format(locale).ok()??;
    symbols_from_number_format(&config)
}

/// `table_keys.filter_map { |key, value| [key, value] if value }.to_h.merge(
/// grouping_config(config))` over a rhoella `number_format` record: the five
/// symbol keys under Ruby's truthiness (`nil` and `false` are skipped, an empty
/// string is a stated symbol and stays), the primary grouping size always (a
/// stated nil when the pattern groups nothing), the secondary size when the
/// record states one, and the minimum-grouping rule when `to_i` puts it above
/// the CLDR default of 1. `None` when the record carries no symbols.
pub(super) fn symbols_from_number_format(config: &serde_json::Value) -> Option<SymbolMap> {
    let symbols = config.get("symbols")?.as_object()?;
    let mut pairs: Vec<(&str, RubyValue)> = Vec::new();
    for key in ["decimal", "group", "plusSign", "minusSign", "percentSign"] {
        match symbols.get(key) {
            Some(serde_json::Value::String(text)) => pairs.push((key, RubyValue::str(text))),
            Some(serde_json::Value::Number(number)) => {
                if let Some(integer) = number.as_i64() {
                    pairs.push((key, RubyValue::Int(integer)));
                }
            }
            // Ruby's nil and false; an object or array is no symbol this
            // formatter can state.
            _ => {}
        }
    }
    let grouping = config.get("grouping").and_then(|value| value.as_object());
    let primary = grouping
        .and_then(|grouping| grouping.get("primary"))
        .and_then(serde_json::Value::as_i64);
    pairs.push((
        "group_digits",
        primary.map(RubyValue::Int).unwrap_or(RubyValue::Nil),
    ));
    if let Some(secondary) = grouping
        .and_then(|grouping| grouping.get("secondary"))
        .and_then(serde_json::Value::as_i64)
    {
        pairs.push(("secondary_group_digits", RubyValue::Int(secondary)));
    }
    let minimum = match config.get("minimum_grouping_digits") {
        Some(serde_json::Value::String(text)) => ruby_to_i(text),
        Some(serde_json::Value::Number(number)) => number.as_i64().unwrap_or(0),
        _ => 0,
    };
    if minimum > 1 {
        pairs.push(("minimum_grouping_digits", RubyValue::Int(minimum)));
    }
    Some(SymbolMap::from_pairs(&pairs))
}

/// `String#to_i` as `grouping_config` reads the minimum: leading whitespace
/// skipped, an optional sign, then the leading run of digits; 0 when there is
/// none.
fn ruby_to_i(text: &str) -> i64 {
    let text = text.trim_start();
    let mut end = 0;
    for (index, c) in text.char_indices() {
        if index == 0 && (c == '-' || c == '+') {
            continue;
        }
        if c.is_ascii_digit() {
            end = index + c.len_utf8();
            continue;
        }
        break;
    }
    text[..end].parse().unwrap_or(0)
}

/// The generated table's answer (`formatter_locales.rs`, from the Ruby engine's
/// export — rhoella's `number_format` as the gem resolved it, or the hand table
/// where rhoella has none), projected onto the symbol keys. An unknown locale
/// falls back to the hand table's markers; `NumberFormatter#supported_locale`
/// has already mapped it to `en`.
pub(super) fn table_locale_symbols(locale: &str) -> SymbolMap {
    let Some(config) = LOCALE_NUMBER_CONFIGS
        .iter()
        .find(|config| config.locale == locale)
    else {
        return hand_table_symbols(locale);
    };
    let mut pairs: Vec<(&str, RubyValue)> = vec![
        ("decimal", RubyValue::str(config.decimal)),
        ("group", RubyValue::str(config.group)),
        ("group_digits", RubyValue::Int(config.group_digits)),
    ];
    if let Some(secondary) = config.secondary_group_digits {
        pairs.push(("secondary_group_digits", RubyValue::Int(secondary)));
    }
    if let Some(minimum) = config.minimum_grouping_digits {
        pairs.push(("minimum_grouping_digits", RubyValue::Int(minimum)));
    }
    for (key, value) in [
        ("plusSign", config.plus_sign),
        ("minusSign", config.minus_sign),
        ("percentSign", config.percent_sign),
    ] {
        if let Some(value) = value {
            pairs.push((key, RubyValue::str(value)));
        }
    }
    SymbolMap::from_pairs(&pairs)
}

/// The hand table's decimal/group markers (the no-rhoella fallback law).
fn hand_table_symbols(locale: &str) -> SymbolMap {
    let (_, decimal, group) = LOCALES
        .iter()
        .find(|(k, _, _)| *k == locale)
        .copied()
        .unwrap_or(("en", ".", ","));
    SymbolMap::from_pairs(&[
        ("decimal", RubyValue::str(decimal)),
        ("group", RubyValue::str(group)),
    ])
}

/// `SymbolResolver::LOCALIZE_NUMBER_REGEX` (unanchored, leftmost match):
/// `(?<group>[^#])?(?<groupdigits>#+0)(?<decimal>.)(?<fractdigits>#+)(?<fractgroup>[^#])?`
fn localize_number_symbols(template: &str) -> SymbolMap {
    let c: Vec<char> = template.chars().collect();
    // Match the mandatory tail starting at `at`; returns (groupdigits, decimal, fractdigits, fractgroup).
    let tail = |at: usize| -> Option<(usize, char, usize, Option<char>)> {
        let mut i = at;
        while i < c.len() && c[i] == '#' {
            i += 1;
        }
        if i == at || i >= c.len() || c[i] != '0' {
            return None;
        }
        let groupdigits = i - at + 1;
        i += 1;
        let decimal = *c.get(i).filter(|ch| **ch != '\n')?;
        i += 1;
        let f = i;
        while i < c.len() && c[i] == '#' {
            i += 1;
        }
        if i == f {
            return None;
        }
        Some((groupdigits, decimal, i - f, c.get(i).copied()))
    };
    for (start, ch) in c.iter().copied().enumerate() {
        let attempt = if ch != '#' {
            tail(start + 1)
                .map(|t| (Some(ch), t))
                .or_else(|| tail(start).map(|t| (None, t)))
        } else {
            tail(start).map(|t| (None, t))
        };
        if let Some((group, (gd, decimal, fd, fg))) = attempt {
            let nbsp = |ch: Option<char>| -> String {
                match ch {
                    Some(' ') => "\u{00A0}".into(),
                    Some(x) => x.to_string(),
                    None => String::new(),
                }
            };
            // The template states the grouping completely: one size, from
            // four digits on — it overrides the locale's secondary size and
            // minimumGroupingDigits.
            return SymbolMap::from_pairs(&[
                ("decimal", RubyValue::Str(decimal.to_string())),
                ("group_digits", RubyValue::Int(gd as i64)),
                ("secondary_group_digits", RubyValue::Int(0)),
                ("minimum_grouping_digits", RubyValue::Int(1)),
                ("fraction_group_digits", RubyValue::Int(fd as i64)),
                ("group", RubyValue::Str(nbsp(group))),
                ("fraction_group", RubyValue::Str(nbsp(fg))),
            ]);
        }
    }
    SymbolMap::new()
}

/// `SymbolResolver#resolve` merged with the per-call `format`
/// (`NumberFormatter#symbols_for`): the locale's config ⊕ the profile's
/// defaults (above the locale, below any authority) ⊕ the authority's
/// options for the locale and its named format ⊕ the caller's symbols ⊕ the
/// `localize_number` template, then the inline `format` over everything.
pub(crate) fn resolve_symbols(
    locale: &str,
    defaults: &SymbolMap,
    authority: &SymbolMap,
    localizer_symbols: &SymbolMap,
    localize_number: Option<&str>,
    format: &SymbolMap,
) -> SymbolMap {
    let template = localize_number
        .map(localize_number_symbols)
        .unwrap_or_default();
    locale_symbols(locale)
        .merged(defaults)
        .merged(authority)
        .merged(localizer_symbols)
        .merged(&template)
        .merged(format)
}

/// `FormatOptions#hanging` (`Integer::HANGING_MODES`): `isolate` keeps a lone
/// leading digit on its own (`1 234`); `fold` merges it into the next group
/// (`1234`, BIPM SI Brochure §5.4.4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hanging {
    Isolate,
    Fold,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum HexCapital {
    None,
    True,
    NumbersOnly,
}

/// `FormatOptions`.
#[derive(Clone, Debug)]
pub(crate) struct FormatOptions {
    pub(crate) symbols: SymbolMap,
    pub(crate) notation: Option<String>,
    pub(crate) exponent_separator: String,
    pub(crate) times: String,
    pub(crate) precision: i64,
    pub(crate) explicit_precision: bool,
    pub(crate) exponent_sign: Option<String>,
}

fn invalid(key: &str, value: &RubyValue, expected: Option<&str>) -> FormatterError {
    FormatterError::Configuration {
        kind: ConfigErrorKind::InvalidFormatterOption,
        option: Some(key.to_string()),
        value: Some(value.inspect()),
        supported: expected.map(str::to_string),
    }
}

/// `coerce_integer`: `Err(())` is the Ruby `yield` branch.
fn coerce_integer(value: &RubyValue) -> Result<i64, Option<FormatterError>> {
    match value {
        RubyValue::Int(i) => Ok(*i),
        RubyValue::Bool(_) | RubyValue::Float(_) => Err(None),
        other => match kernel_integer_base10(&other.to_s()) {
            Ok(Some(i)) => Ok(i),
            Ok(None) => Err(Some(FormatterError::ResourceLimit {
                what: "integer option",
            })),
            Err(()) => Err(None),
        },
    }
}

const NON_NEGATIVE: &str = "a non-negative integer";

impl FormatOptions {
    /// `FormatOptions.new(source, symbols:, precision:, precision_resolver:)`
    /// with the source `PrecisionResolver` always supplied.
    pub(crate) fn new(
        source: &Source,
        symbols: SymbolMap,
        precision: &RubyValue,
    ) -> Result<Self, FormatterError> {
        let mut o = FormatOptions {
            symbols,
            notation: None,
            exponent_separator: "e".into(),
            times: "\u{d7}".into(),
            precision: 0,
            explicit_precision: false,
            exponent_sign: None,
        };
        o.validate_padding_options()?;
        o.notation = o.symbol_option("notation")?;
        o.exponent_separator = o.symbol_option("e")?.unwrap_or_else(|| "e".into());
        o.times = o.symbol_option("times")?.unwrap_or_else(|| "\u{d7}".into());
        o.precision = o.resolve_precision(source, precision)?;
        o.exponent_sign = o.symbol_option("exponent_sign")?;
        Ok(o)
    }

    /// Both width options may be supplied when they state the same positive
    /// width; differing widths remain a configuration conflict.
    fn validate_padding_options(&self) -> Result<(), FormatterError> {
        if !(self.symbols.has("padding_digits") && self.symbols.has("padding_group_digits")) {
            return Ok(());
        }
        if self.matching_padding_widths() {
            return Ok(());
        }
        Err(FormatterError::Configuration {
            kind: ConfigErrorKind::ConflictingFormatterOptions,
            option: None,
            value: None,
            supported: Some("[:padding_digits, :padding_group_digits]".into()),
        })
    }

    fn matching_padding_widths(&self) -> bool {
        let Ok(digits) = coerce_integer(&self.symbols.get("padding_digits")) else {
            return false;
        };
        let Ok(group) = coerce_integer(&self.symbols.get("padding_group_digits")) else {
            return false;
        };
        digits > 0 && digits == group
    }

    fn resolve_precision(
        &mut self,
        source: &Source,
        precision: &RubyValue,
    ) -> Result<i64, FormatterError> {
        let effective = if precision.is_nil() {
            self.symbols.get("precision")
        } else {
            precision.clone()
        };
        let explicit = if effective.is_nil() {
            None
        } else {
            let v = match coerce_integer(&effective) {
                Ok(v) => v,
                Err(Some(e)) => return Err(e),
                Err(None) => return Err(invalid("precision", &effective, None)),
            };
            if v < 0 {
                return Err(invalid("precision", &effective, Some(NON_NEGATIVE)));
            }
            Some(v)
        };
        self.explicit_precision = explicit.is_some();
        // Ruby evaluates every resolver keyword before `resolve` runs.
        let base = self.base();
        let significant = self.effective_significant()?;
        let digit_count = self.digit_count()?;
        let notation_supported = self.notation_supported();
        Ok(resolve_precision(
            source,
            explicit,
            &base,
            significant,
            notation_supported,
            digit_count,
        ))
    }

    /// `base`: numeric forms coerced, anything else left raw.
    pub(crate) fn base(&self) -> RubyValue {
        let value = self.symbols.get("base");
        if value.is_nil() {
            return RubyValue::Int(10);
        }
        match coerce_integer(&value) {
            Ok(i) => RubyValue::Int(i),
            Err(_) => value,
        }
    }
    pub(crate) fn base_prefix(&self) -> Result<String, FormatterError> {
        Ok(self.separator_option("base_prefix", RubyValue::Nil)?.to_s())
    }
    pub(crate) fn has_base_prefix(&self) -> bool {
        self.symbols.has("base_prefix")
    }
    pub(crate) fn base_postfix(&self) -> Result<RubyValue, FormatterError> {
        self.separator_option("base_postfix", RubyValue::Nil)
    }
    pub(crate) fn has_base_postfix(&self) -> bool {
        self.symbols.has("base_postfix")
    }
    pub(crate) fn decimal(&self) -> Result<RubyValue, FormatterError> {
        self.separator_option("decimal", RubyValue::str("."))
    }
    pub(crate) fn digit_count(&self) -> Result<i64, FormatterError> {
        Ok(self.integer_option("digit_count")?.unwrap_or(0))
    }
    pub(crate) fn fraction_group(&self) -> Result<String, FormatterError> {
        Ok(self
            .separator_option("fraction_group", RubyValue::Nil)?
            .to_s())
    }
    pub(crate) fn fraction_group_digits(&self) -> Result<Option<i64>, FormatterError> {
        self.integer_option("fraction_group_digits")
    }
    pub(crate) fn group(&self) -> Result<String, FormatterError> {
        let v = self.separator_option("group", RubyValue::str(","))?;
        Ok(if v.truthy() { v.to_s() } else { ",".into() })
    }
    pub(crate) fn group_digits(&self) -> Result<i64, FormatterError> {
        Ok(self.integer_option("group_digits")?.unwrap_or(3))
    }
    /// `FormatOptions#hanging`: `isolate` when unstated; a value outside
    /// `Integer::HANGING_MODES` is the gem's refusal, which reports the value
    /// as the symbol `symbol_option` read it as.
    pub(crate) fn hanging(&self) -> Result<Hanging, FormatterError> {
        let value = self.symbols.get("hanging");
        if value.is_nil() {
            return Ok(Hanging::Isolate);
        }
        match value.string_or_symbol() {
            Some("isolate") => Ok(Hanging::Isolate),
            Some("fold") => Ok(Hanging::Fold),
            Some(name) => Err(invalid(
                "hanging",
                &RubyValue::sym(name),
                Some("one of isolate, fold"),
            )),
            None => Err(invalid("hanging", &value, None)),
        }
    }
    /// CLDR `secondaryGroupingSize`: the size of every group above the
    /// primary one (the Indian 3-2-2 pattern); 0 = none.
    pub(crate) fn secondary_group_digits(&self) -> Result<i64, FormatterError> {
        Ok(self.integer_option("secondary_group_digits")?.unwrap_or(0))
    }
    /// CLDR `minimumGroupingDigits`: a number with fewer than this many
    /// digits plus the primary size is not grouped at all (UTS #35).
    pub(crate) fn minimum_grouping_digits(&self) -> Result<i64, FormatterError> {
        Ok(self.integer_option("minimum_grouping_digits")?.unwrap_or(1))
    }
    pub(crate) fn hex_capital(&self) -> Result<HexCapital, FormatterError> {
        let value = self.symbols.get("hex_capital");
        match &value {
            RubyValue::Nil => Ok(HexCapital::None),
            RubyValue::Bool(_) | RubyValue::Str(_) | RubyValue::Sym(_) => {
                Ok(match value.to_s().as_str() {
                    "true" => HexCapital::True,
                    "numbers_only" => HexCapital::NumbersOnly,
                    _ => HexCapital::None,
                })
            }
            _ => Err(invalid("hex_capital", &value, None)),
        }
    }
    pub(crate) fn number_sign(&self) -> Result<Option<String>, FormatterError> {
        self.symbol_option("number_sign")
    }
    pub(crate) fn padding(&self) -> Result<String, FormatterError> {
        let v = self
            .separator_option("padding", RubyValue::str("0"))?
            .to_s();
        Ok(v.chars()
            .next()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "0".into()))
    }
    pub(crate) fn padding_digits(&self) -> Result<i64, FormatterError> {
        Ok(self.integer_option("padding_digits")?.unwrap_or(0))
    }
    pub(crate) fn padding_group_digits(&self) -> Result<i64, FormatterError> {
        Ok(self.integer_option("padding_group_digits")?.unwrap_or(0))
    }
    pub(crate) fn notation_supported(&self) -> bool {
        matches!(
            self.notation.as_deref(),
            Some("e" | "scientific" | "engineering")
        )
    }
    pub(crate) fn significant(&self) -> Result<i64, FormatterError> {
        Ok(self.integer_option("significant")?.unwrap_or(0))
    }
    /// `FormatOptions#effective_significant`: a positive integer padding width
    /// fixes the digit width and disables significant rounding.
    pub(crate) fn effective_significant(&self) -> Result<i64, FormatterError> {
        let value = self.significant()?;
        if self.padding_digits()? > 0 || self.padding_group_digits()? > 0 {
            Ok(0)
        } else {
            Ok(value)
        }
    }

    fn integer_option(&self, key: &str) -> Result<Option<i64>, FormatterError> {
        let value = self.symbols.get(key);
        if value.is_nil() {
            return Ok(None);
        }
        let i = match coerce_integer(&value) {
            Ok(i) => i,
            Err(Some(e)) => return Err(e),
            Err(None) => return Err(invalid(key, &value, None)),
        };
        if i < 0 {
            return Err(invalid(key, &value, Some(NON_NEGATIVE)));
        }
        Ok(Some(i))
    }
    fn separator_option(&self, key: &str, default: RubyValue) -> Result<RubyValue, FormatterError> {
        let value = self.symbols.fetch(key, default);
        if value.is_bool() {
            return Err(invalid(key, &value, None));
        }
        Ok(value)
    }
    fn symbol_option(&self, key: &str) -> Result<Option<String>, FormatterError> {
        let value = self.symbols.get(key);
        if value.is_nil() {
            return Ok(None);
        }
        match value.string_or_symbol() {
            Some(s) => Ok(Some(s.to_string())),
            None => Err(invalid(key, &value, None)),
        }
    }
}

/// `PrecisionResolver#resolve`.
pub(crate) fn resolve_precision(
    source: &Source,
    precision: Option<i64>,
    base: &RubyValue,
    significant: i64,
    notation_supported: bool,
    digit_count: i64,
) -> i64 {
    if let Some(p) = precision {
        return p;
    }
    if let Some(p) = significant_base_precision(source, base, significant) {
        return p;
    }
    if notation_supported {
        let budget = significant.max(digit_count);
        if budget > 0 {
            return (budget - 1).max(source.notation_precision());
        }
        return source.notation_precision();
    }
    source.decimal_precision()
}

fn significant_base_precision(source: &Source, base: &RubyValue, significant: i64) -> Option<i64> {
    let target = match base {
        RubyValue::Int(b @ (2 | 8 | 16)) => *b as u32,
        _ => return None,
    };
    if significant == 0 {
        return None;
    }
    if !source.is_fractional() {
        return Some(0);
    }
    let source_significant = source.significant_digit_count() as i64;
    let effective = significant.min(source_significant);
    let mut target_precision =
        (effective - source.target_base_integer_length(target) as i64).max(0);
    if source_significant > effective {
        target_precision += 1;
    }
    Some(target_precision)
}
