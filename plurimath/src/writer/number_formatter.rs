//! Native port of the Plurimath Ruby number formatter
//! (Ruby 0a1df68a5903d43da13b1e1ef85b6c0523feb1b4: `number_formatter.rb`,
//! `formatter/standard.rb`, `formatter/supported_locales.rb`,
//! `formatter/numbers/*.rb`, and the formatter branches of
//! `math/number.rb`).
//!
//! Exact string/digit arithmetic only (no floats). Default/unformatted Number
//! rendering is NOT handled here: callers only enter this module when a
//! formatter is configured (`Number#number_formatter(options)` truthy).
//!
//! Internal entry point: [`format_number_for_writer`]. The parent owns the
//! public `formatterOptions` request adapter and maps it onto
//! [`FormatterProfile`] / [`HashArg`] / [`RubyValue`].
#![allow(dead_code)]

#[path = "number_formatter/authorities.rs"]
mod authorities;
#[path = "number_formatter/authority.rs"]
mod authority;
#[path = "number_formatter/digits.rs"]
mod digits;
#[path = "number_formatter/formatter_locales.rs"]
mod formatter_locales;
use crate::locale_data as locales;
#[path = "number_formatter/options.rs"]
mod options;
#[path = "number_formatter/render.rs"]
mod render;
#[path = "number_formatter/source.rs"]
mod source;
#[path = "number_formatter/transforms.rs"]
mod transforms;
#[path = "number_formatter/value.rs"]
mod value;
#[path = "number_formatter/writers.rs"]
mod writers;

#[cfg(test)]
#[path = "number_formatter/tests.rs"]
mod tests;

pub(crate) use options::set_cldr_data_dir;
#[allow(unused_imports)]
pub(crate) use render::{Formatted, FormattedNotation, FormattedNumber, NotationStyle};
pub(crate) use value::{HashArg, RubyValue, SymbolMap};
#[allow(unused_imports)]
pub(crate) use writers::{render_for_writer, FmtXml, TargetWriter, WriterOutput};

use authority::authority_options;
use options::{resolve_symbols, supported_locale, FormatOptions};
use source::Source;

/// The options that decide which digits a number renders with
/// (`FormatOptions::DIGIT_AFFECTING_KEYS`): the digit budgets, the padding,
/// the base and the notation. An exact rendering applies none of them,
/// whichever layer they come from.
const DIGIT_AFFECTING_KEYS: [&str; 11] = [
    "base",
    "base_postfix",
    "base_prefix",
    "digit_count",
    "hex_capital",
    "notation",
    "padding",
    "padding_digits",
    "padding_group_digits",
    "precision",
    "significant",
];

/// The raw text's exponent suffix (`[eE][+-]?\d+\z`), kept verbatim by the
/// exact rendering.
fn exponent_suffix(raw: &str) -> &str {
    let bytes = raw.as_bytes();
    let mut at = bytes.len();
    while at > 0 && bytes[at - 1].is_ascii_digit() {
        at -= 1;
    }
    if at > 0 && at < bytes.len() && (bytes[at - 1] == b'+' || bytes[at - 1] == b'-') {
        at -= 1;
    }
    if at > 0 && (bytes[at - 1] == b'e' || bytes[at - 1] == b'E') {
        &raw[at - 1..]
    } else {
        ""
    }
}

/// Rust-side guard on digit expansion (exponent shift, padding, precision).
/// Ruby has no such cap; exceeding it is a documented native refusal
/// (`FormatterError::ResourceLimit`), never a silently different answer.
pub(crate) const MAX_EXPANSION: usize = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConfigErrorKind {
    /// `ConfigurationError.new(:invalid_formatter_option, option:, value:, supported:)`
    InvalidFormatterOption,
    /// `ConfigurationError.new(:conflicting_formatter_options, supported:)`
    ConflictingFormatterOptions,
    /// `ConfigurationError.new(:unknown_number_authority, value:, supported:)`
    UnknownNumberAuthority,
    /// `ConfigurationError.new(:unknown_number_format, value:, option:, supported:)`
    UnknownNumberFormat,
}

/// Ruby error classes raised by the formatter path, kept explicit.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FormatterError {
    /// `Plurimath::ConfigurationError`; `value` is the Ruby `inspect` text.
    Configuration {
        kind: ConfigErrorKind,
        option: Option<String>,
        value: Option<String>,
        supported: Option<String>,
    },
    /// `Plurimath::Errors::InvalidNumber` (value = raw number text).
    InvalidNumber { value: String },
    /// `Plurimath::Errors::UnsupportedBase` (base = Ruby `inspect`).
    UnsupportedBase { base: String },
    /// Ruby core `ArgumentError` reached through source (`BigDecimal()`,
    /// `String#to_i` radix).
    RubyArgumentError { message: String },
    /// Ruby core `TypeError` reached through source (`String#to_i(String)`).
    RubyTypeError { message: String },
    /// Ruby core `NoMethodError` (`Number#format_value_with_options` on a
    /// non-Hash `options[:format]` together with a Number base).
    RubyNoMethodError { message: String },
    /// Native refusal (not a Ruby class): see [`MAX_EXPANSION`].
    ResourceLimit { what: &'static str },
}

impl FormatterError {
    /// The Ruby `ConfigurationError#message` for the formatter-option family,
    /// byte for byte.
    pub(crate) fn configuration_message(&self) -> Option<String> {
        let FormatterError::Configuration {
            kind,
            option,
            value,
            supported,
        } = self
        else {
            return None;
        };
        Some(match kind {
            ConfigErrorKind::InvalidFormatterOption => {
                let mut message = format!(
                    "invalid value {} for formatter option :{}",
                    value.as_deref().unwrap_or("nil"),
                    option.as_deref().unwrap_or("")
                );
                if let Some(supported) = supported {
                    message.push_str(&format!(" (expected {supported})"));
                }
                message
            }
            ConfigErrorKind::ConflictingFormatterOptions => {
                "formatter options cannot be used together: choose either :padding_digits or :padding_group_digits".to_string()
            }
            ConfigErrorKind::UnknownNumberAuthority => format!(
                "unknown number authority {}; known authorities: {}",
                value.as_deref().unwrap_or("nil"),
                supported.as_deref().unwrap_or("[]")
            ),
            ConfigErrorKind::UnknownNumberFormat => format!(
                "unknown number format {} for authority {}; known formats: {}",
                value.as_deref().unwrap_or("nil"),
                option
                    .as_deref()
                    .map(|option| format!("\"{option}\""))
                    .unwrap_or_else(|| "nil".into()),
                supported.as_deref().unwrap_or("[]")
            ),
        })
    }

    /// Ruby class name of the source error.
    pub(crate) fn ruby_class(&self) -> &'static str {
        match self {
            FormatterError::Configuration { .. } => "Plurimath::ConfigurationError",
            FormatterError::InvalidNumber { .. } => "Plurimath::Errors::InvalidNumber",
            FormatterError::UnsupportedBase { .. } => "Plurimath::Errors::UnsupportedBase",
            FormatterError::RubyArgumentError { .. } => "ArgumentError",
            FormatterError::RubyTypeError { .. } => "TypeError",
            FormatterError::RubyNoMethodError { .. } => "NoMethodError",
            FormatterError::ResourceLimit { .. } => "native:ResourceLimit",
        }
    }
}

/// Which Ruby formatter object the caller configured.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FormatterProfile {
    /// `Plurimath::Formatter::Standard.new(locale:, string_format:, options:, precision:)`
    /// (the formatter66 `number_formatter` call profile; defaults
    /// `locale: "en"`, `string_format: nil`, `options: {}`, `precision: nil`).
    Standard {
        locale: RubyValue,
        string_format: RubyValue,
        options: HashArg,
        precision: RubyValue,
    },
    /// `Plurimath::NumberFormatter.new(locale, localize_number:, symbols:,
    /// precision:, authority:, format:)` (defaults `"en"`, `nil`, `{}`, `nil`,
    /// `nil`, `nil`; the wire keeps the facade's `localizerSymbols` name).
    Base {
        locale: RubyValue,
        localize_number: RubyValue,
        localizer_symbols: HashArg,
        precision: RubyValue,
        authority: RubyValue,
        format: RubyValue,
    },
}

/// `Formatter::Standard::DEFAULT_OPTIONS` keys applied by
/// `apply_default_symbols` (precision/digit_count are NOT applied) — the
/// profile's `defaults:` layer, above the locale's config and below any
/// authority.
fn standard_defaults() -> [(&'static str, RubyValue); 15] {
    [
        ("fraction_group_digits", RubyValue::Int(3)),
        ("fraction_group", RubyValue::str("'")),
        ("exponent_sign", RubyValue::Nil),
        ("group_digits", RubyValue::Int(3)),
        ("secondary_group_digits", RubyValue::Int(0)),
        ("minimum_grouping_digits", RubyValue::Int(1)),
        ("hanging", RubyValue::sym("isolate")),
        ("padding", RubyValue::str("0")),
        ("number_sign", RubyValue::Nil),
        ("significant", RubyValue::Int(0)),
        ("notation", RubyValue::sym("basic")),
        ("decimal", RubyValue::str(".")),
        ("group", RubyValue::str(",")),
        ("times", RubyValue::str("x")),
        ("e", RubyValue::str("e")),
    ]
}

/// A constructed Ruby `NumberFormatter` (or `Standard`) instance.
#[derive(Clone, Debug)]
pub(crate) struct NumberFormatter {
    locale: &'static str,
    localize_number: RubyValue,
    /// The caller's symbols (`Standard`'s `options` minus the reserved keys).
    localizer_symbols: HashArg,
    /// The profile's own values (`Standard`'s DEFAULT_OPTIONS); nothing for
    /// the base profile.
    defaults: SymbolMap,
    precision: RubyValue,
    /// `authority:` — the selected number authority, `to_s`-ed, or none.
    authority: Option<String>,
    /// The formatter's own named format (`format:`), resolved by name on
    /// every call; the constructor refuses a name without an authority.
    format: Option<String>,
}

/// `NumberFormatter#named_format`: a String or Symbol naming one of the
/// authority's formats, resolved under every call's inline options. A named
/// format without an authority names nothing.
fn named_format(
    format: &RubyValue,
    authority: Option<&str>,
) -> Result<Option<String>, FormatterError> {
    if format.is_nil() {
        return Ok(None);
    }
    match (format.string_or_symbol(), authority) {
        (Some(name), Some(_)) => Ok(Some(name.to_string())),
        _ => Err(FormatterError::Configuration {
            kind: ConfigErrorKind::InvalidFormatterOption,
            option: Some("format".into()),
            value: Some(format.inspect()),
            supported: Some(
                "a String naming a format of the authority, with authority: set".into(),
            ),
        }),
    }
}

/// `NumberFormatter#validated_format`: the per-call `format:` is nil or a
/// Hash of formatter options.
fn validated_format(format: &HashArg) -> Result<SymbolMap, FormatterError> {
    match format {
        HashArg::Nil => Ok(SymbolMap::new()),
        HashArg::Hash(hash) => Ok(hash.clone()),
        HashArg::NotHash(value) => Err(FormatterError::Configuration {
            kind: ConfigErrorKind::InvalidFormatterOption,
            option: Some("format".into()),
            value: Some(value.inspect()),
            supported: Some("a Hash of formatter options".into()),
        }),
    }
}

/// `authority.to_s` (Ruby's `Authorities.fetch` stringifies any id); nil is
/// no authority.
fn authority_id(value: &RubyValue) -> Option<String> {
    if value.is_nil() {
        None
    } else {
        Some(value.to_s())
    }
}

impl NumberFormatter {
    /// Construct as Ruby would (`Standard` and the base constructor both
    /// validate `format:` and `options:` at construction).
    pub(crate) fn new(profile: &FormatterProfile) -> Result<Self, FormatterError> {
        match profile {
            FormatterProfile::Base {
                locale,
                localize_number,
                localizer_symbols,
                precision,
                authority,
                format,
            } => {
                let authority = authority_id(authority);
                Ok(NumberFormatter {
                    locale: supported_locale(locale),
                    localize_number: localize_number.clone(),
                    localizer_symbols: localizer_symbols.clone(),
                    defaults: SymbolMap::new(),
                    precision: precision.clone(),
                    format: named_format(format, authority.as_deref())?,
                    authority,
                })
            }
            FormatterProfile::Standard {
                locale,
                string_format,
                options,
                precision,
            } => {
                let symbols = match options {
                    HashArg::Nil => SymbolMap::new(),
                    HashArg::Hash(h) => h.clone(),
                    HashArg::NotHash(v) => {
                        return Err(FormatterError::Configuration {
                            kind: ConfigErrorKind::InvalidFormatterOption,
                            option: Some("options".into()),
                            value: Some(v.inspect()),
                            supported: Some("a Hash".into()),
                        })
                    }
                };
                // `options.except(:authority, :format)` — the two reserved keys
                // are the profile's, not symbols.
                let authority = authority_id(&symbols.get("authority"));
                let format = symbols.get("format");
                let mut reserved_free = SymbolMap::new();
                for (key, value) in symbols.0 {
                    if key != "authority" && key != "format" {
                        reserved_free.set(&key, value);
                    }
                }
                Ok(NumberFormatter {
                    locale: supported_locale(locale),
                    localize_number: string_format.clone(),
                    localizer_symbols: HashArg::Hash(reserved_free),
                    defaults: SymbolMap::from_pairs(&standard_defaults()),
                    precision: precision.clone(),
                    format: named_format(&format, authority.as_deref())?,
                    authority,
                })
            }
        }
    }

    /// `NumberFormatter#formatted_number(number_string, format:)` with the
    /// instance locale, precision and authority.
    pub(crate) fn formatted_number(
        &self,
        number: &str,
        format: &HashArg,
    ) -> Result<Formatted, FormatterError> {
        let (inline, named) = self.resolved_format(format)?;
        let source = Source::new(number, &inline.fetch("base", RubyValue::Int(10)))?;
        let symbols = self.symbols_for(named.as_deref(), &inline)?;
        let options = FormatOptions::new(&source, symbols, &self.precision)?;
        if options.notation_supported() {
            return Ok(Formatted::Notation(render::render_notation(
                &options, &source,
            )?));
        }
        Ok(Formatted::Number(
            render::NumberRenderer::new(&options)?.format(&source)?,
        ))
    }

    /// `NumberFormatter#localized_number` (`formatted_number(...).to_s`).
    pub(crate) fn localized_number(
        &self,
        number: &str,
        format: &HashArg,
    ) -> Result<String, FormatterError> {
        Ok(self.formatted_number(number, format)?.to_string())
    }

    /// `NumberFormatter#exact_number` (`number_formatter.rb`, plurimath#694):
    /// a number whose digits are a statement, an uncertainty payload —
    /// rendered as typed, through the symbol layers only. The full merged set
    /// is validated as in every call, then the digit decisions are dropped
    /// (`FormatOptions#symbols_only`): what is left groups, marks and signs
    /// the mantissa's own digit strings, with the exponent suffix kept
    /// verbatim. A `decimal` of `nil` is refused, as in the gem: without its
    /// marker `1.230` reads as `1230`.
    pub(crate) fn exact_number(
        &self,
        number: &str,
        format: &HashArg,
    ) -> Result<String, FormatterError> {
        let (inline, named) = self.resolved_format(format)?;
        let source = Source::new(number, &RubyValue::Int(10))?;
        let symbols = self.symbols_for(named.as_deref(), &inline)?;
        let options = FormatOptions::new(&source, symbols.clone(), &self.precision)?;
        if matches!(options.decimal()?, RubyValue::Nil) {
            return Err(FormatterError::Configuration {
                kind: ConfigErrorKind::InvalidFormatterOption,
                option: Some("decimal".into()),
                value: Some(RubyValue::Nil.inspect()),
                supported: Some(
                    "a String; without its decimal marker the number reads as another number"
                        .into(),
                ),
            });
        }
        let mut symbol_only = symbols;
        for key in DIGIT_AFFECTING_KEYS {
            symbol_only.0.retain(|(name, _)| name != key);
        }
        let exact_options = FormatOptions::new(&source, symbol_only, &RubyValue::Nil)?;
        let base_notation = render::BaseNotation::from_options(&exact_options)?;
        let integer_format = transforms::IntegerFormat::new(&exact_options, base_notation.base)?;
        let fraction_format = transforms::FractionFormat::new(&exact_options, base_notation.base)?;
        let formatted = render::FormattedNumber {
            sign: source.sign,
            integer_part: integer_format.format_groups(&source.integer_digits)?,
            fraction_part: if source.fraction_digits.is_empty() {
                String::new()
            } else {
                fraction_format.format_groups(&source.fraction_digits)
            },
            decimal_separator: exact_options.decimal()?.to_s(),
            base_notation,
            number_sign: exact_options.number_sign()?,
        };
        Ok(format!("{formatted}{}", exponent_suffix(&source.raw)))
    }

    /// `Number#format_value_with_options` + `NumberFormatter#format_number`:
    /// `writer_format` is `options[:format]` (`Nil` when absent/false),
    /// `number_base` is the Number model's `base` attribute.
    pub(crate) fn format_number(
        &self,
        value: &str,
        number_base: Option<i64>,
        writer_format: &HashArg,
    ) -> Result<Formatted, FormatterError> {
        let format = match (writer_format, number_base) {
            (HashArg::NotHash(_), Some(_)) => {
                return Err(FormatterError::RubyNoMethodError {
                    message: "undefined method 'key?'".into(),
                })
            }
            (HashArg::Nil, Some(b)) => {
                HashArg::Hash(SymbolMap::from_pairs(&[("base", RubyValue::Int(b))]))
            }
            (HashArg::Hash(h), Some(b)) if !h.has("base") => {
                let mut h = h.clone();
                h.set("base", RubyValue::Int(b));
                HashArg::Hash(h)
            }
            (HashArg::Nil, None) => HashArg::empty(),
            (other, _) => other.clone(),
        };
        self.formatted_number(value, &format)
    }

    /// `NumberFormatter#resolved_format`: a String `format:` with an
    /// authority names one of its formats (the inline options are then
    /// empty); without one it is `validated_format`'s refusal. Anything else
    /// is the inline options, and the named format is the formatter's own.
    fn resolved_format(
        &self,
        format: &HashArg,
    ) -> Result<(SymbolMap, Option<String>), FormatterError> {
        if let HashArg::NotHash(value) = format {
            if let Some(name) = value.string_or_symbol() {
                if self.authority.is_some() {
                    return Ok((SymbolMap::new(), Some(name.to_string())));
                }
            }
        }
        Ok((validated_format(format)?, self.format.clone()))
    }

    /// `NumberFormatter#symbols_for`: the locale config ⊕ the profile's
    /// defaults ⊕ the authority's options for the locale and its named
    /// format ⊕ the caller's symbols ⊕ the template, then the inline options
    /// over everything.
    fn symbols_for(
        &self,
        named_format: Option<&str>,
        inline: &SymbolMap,
    ) -> Result<SymbolMap, FormatterError> {
        let localizer = match &self.localizer_symbols {
            HashArg::Nil => SymbolMap::new(),
            HashArg::Hash(h) => h.clone(),
            HashArg::NotHash(v) => {
                return Err(FormatterError::Configuration {
                    kind: ConfigErrorKind::InvalidFormatterOption,
                    option: Some("localizer_symbols".into()),
                    value: Some(v.inspect()),
                    supported: Some("a Hash".into()),
                })
            }
        };
        let template = match &self.localize_number {
            RubyValue::Nil => None,
            RubyValue::Str(s) => Some(s.as_str()),
            other => {
                return Err(FormatterError::Configuration {
                    kind: ConfigErrorKind::InvalidFormatterOption,
                    option: Some("localize_number".into()),
                    value: Some(other.inspect()),
                    supported: Some("a String".into()),
                })
            }
        };
        let authority = authority_options(self.authority.as_deref(), self.locale, named_format)?;
        Ok(resolve_symbols(
            self.locale,
            &self.defaults,
            &authority,
            &localizer,
            template,
            inline,
        ))
    }
}

/// INTERNAL helper for the parent writer adapter: one Number, one writer.
///
/// * `source_text` — `number.value.to_s` (textual magnitude as authored).
/// * `number_base` — the Number model's `base` attribute.
/// * `writer` — which Number writer method is being rendered.
/// * `profile` — the configured formatter (`formatterOptions`).
/// * `writer_format` — `options[:format]` of the writer call (`HashArg::Nil` if absent).
///
/// Returns text for text writers/`PlainText`, or one structural XML node
/// for MathML/OMML; errors carry the Ruby error class explicitly.
pub(crate) fn format_number_for_writer(
    source_text: &str,
    number_base: Option<i64>,
    writer: TargetWriter,
    profile: &FormatterProfile,
    writer_format: &HashArg,
) -> Result<WriterOutput, FormatterError> {
    let formatter = NumberFormatter::new(profile)?;
    let result = formatter.format_number(source_text, number_base, writer_format)?;
    Ok(render_for_writer(&result, writer))
}
