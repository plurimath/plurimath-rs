//! `Formatter::Numbers::Authorities` — behaviour over the generated data
//! (`authorities.rs`): the option chain (`inherits` ⊕ `languages[locale]` ⊕
//! own) and the named formats (`extends` chains, names normalized `_` → `-`),
//! with the gem's two refusals.

use super::authorities::{
    AuthorityFormat, AuthorityRecord, SymbolValue, AUTHORITIES, AUTHORITY_IDS,
};
use super::value::{RubyValue, SymbolMap};
use super::{ConfigErrorKind, FormatterError};

/// Ruby's `Array#inspect` over strings: `["metanorma", "iso-80000-1"]`.
fn ruby_string_array<'a>(items: impl Iterator<Item = &'a str>) -> String {
    let quoted: Vec<String> = items
        .map(|item| RubyValue::Str(item.to_string()).inspect())
        .collect();
    format!("[{}]", quoted.join(", "))
}

/// `Authorities.fetch`: the record for an id (already `to_s`-ed by the
/// caller), or the unknown-authority refusal listing the declaration order.
pub(crate) fn fetch(id: &str) -> Result<&'static AuthorityRecord, FormatterError> {
    AUTHORITIES
        .iter()
        .find(|record| record.id == id)
        .ok_or_else(|| FormatterError::Configuration {
            kind: ConfigErrorKind::UnknownNumberAuthority,
            option: None,
            value: Some(RubyValue::Str(id.to_string()).inspect()),
            supported: Some(ruby_string_array(AUTHORITY_IDS.iter().copied())),
        })
}

fn symbol_value(value: SymbolValue) -> RubyValue {
    match value {
        SymbolValue::Str(text) => RubyValue::str(text),
        SymbolValue::Int(number) => RubyValue::Int(number),
        SymbolValue::Bool(flag) => RubyValue::Bool(flag),
        SymbolValue::Nil => RubyValue::Nil,
    }
}

fn symbol_map(pairs: &'static [(&'static str, SymbolValue)]) -> SymbolMap {
    let mut map = SymbolMap::new();
    for (key, value) in pairs {
        map.set(key, symbol_value(*value));
    }
    map
}

/// `Authority#language_options`: the language key, then its primary subtag.
fn language_options(record: &AuthorityRecord, locale: &str) -> SymbolMap {
    let primary = locale.split('-').next().unwrap_or(locale);
    record
        .languages
        .iter()
        .find(|(language, _)| *language == locale)
        .or_else(|| {
            record
                .languages
                .iter()
                .find(|(language, _)| *language == primary)
        })
        .map(|(_, options)| symbol_map(options))
        .unwrap_or_default()
}

/// `Authority#options_for`: the inherited authority's options for the locale
/// first, then the language's, then the authority's own — later layers win.
/// The parents' named formats are NOT inherited.
pub(crate) fn options_for(
    record: &'static AuthorityRecord,
    locale: &str,
) -> Result<SymbolMap, FormatterError> {
    let parent = match record.inherits {
        Some(inherited) => options_for(fetch(inherited)?, locale)?,
        None => SymbolMap::new(),
    };
    Ok(parent
        .merged(&language_options(record, locale))
        .merged(&symbol_map(record.options)))
}

/// `Authority#format`: a named format with its `extends` chain resolved on the
/// same authority, the chain first.
pub(crate) fn format(
    record: &'static AuthorityRecord,
    name: &str,
) -> Result<SymbolMap, FormatterError> {
    let name = name.replace('_', "-");
    let Some(entry): Option<&'static AuthorityFormat> =
        record.formats.iter().find(|entry| entry.name == name)
    else {
        return Err(FormatterError::Configuration {
            kind: ConfigErrorKind::UnknownNumberFormat,
            option: Some(record.id.to_string()),
            value: Some(RubyValue::Str(name).inspect()),
            supported: Some(ruby_string_array(
                record.formats.iter().map(|entry| entry.name),
            )),
        });
    };
    let parent = match entry.extends {
        Some(inherited) => format(record, inherited)?,
        None => SymbolMap::new(),
    };
    Ok(parent.merged(&symbol_map(entry.options)))
}

/// `NumberFormatter#authority_options`: the authority's options for the
/// locale, its named format layered over them; nothing without an authority.
pub(crate) fn authority_options(
    authority: Option<&str>,
    locale: &str,
    named_format: Option<&str>,
) -> Result<SymbolMap, FormatterError> {
    let Some(authority) = authority else {
        return Ok(SymbolMap::new());
    };
    let record = fetch(authority)?;
    let options = options_for(record, locale)?;
    Ok(match named_format {
        Some(name) => options.merged(&format(record, name)?),
        None => options,
    })
}
