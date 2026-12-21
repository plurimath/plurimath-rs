//! Bounded transport decoding, independent of notation/parser depth budgets.
use serde::Deserialize;
use serde_json::{json, Value};

pub const MAX_JSON_DEPTH: usize = 1024;
pub const MAX_JSON_NODES: usize = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NumberMode {
    Exact,
    Finite,
}

pub fn decode(bytes: &[u8]) -> Result<Value, Value> {
    decode_with_limits(bytes, MAX_JSON_DEPTH, MAX_JSON_NODES, NumberMode::Exact)
}

pub fn decode_with_limits(
    bytes: &[u8],
    max_depth: usize,
    max_nodes: usize,
    numbers: NumberMode,
) -> Result<Value, Value> {
    // Only count structural nesting here. Serde remains the JSON syntax parser.
    // Brackets inside strings and escaped quotes must not consume this budget.
    let (mut quoted, mut escaped, mut depth, mut nodes, mut primitive) =
        (false, false, 0usize, 0usize, false);
    for &byte in bytes {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
        } else {
            let starts_node = match byte {
                b'"' | b'{' | b'[' => {
                    primitive = false;
                    true
                }
                b'}' | b']' | b',' | b':' | b' ' | b'\n' | b'\r' | b'\t' => {
                    primitive = false;
                    false
                }
                _ => {
                    let start = !primitive;
                    primitive = true;
                    start
                }
            };
            if starts_node {
                nodes += 1;
                if nodes > max_nodes {
                    return Err(
                        json!({"abi_version":1,"ok":false,"error":{"code":"resource_limit",
                        "message":"request JSON node limit exceeded","resource":{"kind":"json_nodes","nodes":nodes,"max_nodes":max_nodes}}}),
                    );
                }
            }
            match byte {
                b'"' => quoted = true,
                b'{' | b'[' => {
                    depth += 1;
                    if depth > max_depth {
                        return Err(json!({"abi_version":1,"ok":false,"error":{
                            "code":"resource_limit","message":"request JSON nesting limit exceeded",
                            "resource":{"kind":"json_nesting","depth":depth,"max_depth":max_depth}
                        }}));
                    }
                }
                b'}' | b']' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    // Validated iteratively by Serde's ignored-value reader (ignore_value's
    // scratch stack); Value::deserialize recurses and is not used here.
    // &RawValue is not used: serde_json 1.0.157 re-validates the raw span and
    // rejects a literal object whose first key is the private RawValue token.
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    serde::de::IgnoredAny::deserialize(&mut decoder)
        .and_then(|_| decoder.end())
        .map_err(invalid_json)?;
    let offset = bytes
        .iter()
        .position(|byte| !matches!(byte, b' ' | b'\n' | b'\r' | b'\t'))
        .unwrap_or(0);
    assemble_validated(&bytes[offset..], bytes, offset, numbers)
}

fn invalid_json(error: serde_json::Error) -> Value {
    json!({"abi_version":1,"ok":false,"error":{"code":"invalid_json","message":error.to_string()}})
}

fn invalid_json_at(error: serde_json::Error, original: &[u8], start: usize) -> Value {
    if error.line() == 0 {
        return invalid_json(error);
    }
    let prefix = &original[..start];
    let line = prefix.iter().filter(|&&byte| byte == b'\n').count() + error.line();
    let column = if error.line() == 1 {
        start
            - prefix
                .iter()
                .rposition(|&byte| byte == b'\n')
                .map_or(0, |index| index + 1)
            + error.column()
    } else {
        error.column()
    };
    let text = error.to_string();
    let suffix = format!(" at line {} column {}", error.line(), error.column());
    let message = text.strip_suffix(&suffix).unwrap_or(&text);
    json!({"abi_version":1,"ok":false,"error":{"code":"invalid_json","message":format!("{message} at line {line} column {column}")}})
}

enum Frame {
    Array(Vec<Value>),
    Object(serde_json::Map<String, Value>, Option<String>, usize),
}
fn attach(value: Value, frames: &mut [Frame], root: &mut Option<Value>) {
    match frames.last_mut() {
        Some(Frame::Array(values)) => values.push(value),
        Some(Frame::Object(values, key, _)) => {
            values.insert(key.take().expect("validated object key"), value);
        }
        None => *root = Some(value),
    }
}

// This assembles already-validated JSON, not a second syntax parser. Strings
// and scalar numbers are still decoded by Serde; containers live on the heap.

// Match the numeric profile's ordinary finite JSON number kinds; mathematical
// decimal strings never pass through this conversion.
fn finite_number(token: &[u8]) -> Result<Value, serde_json::Error> {
    if token != b"-0" && !token.iter().any(|b| matches!(b, b'.' | b'e' | b'E')) {
        if let Ok(value) = serde_json::from_slice::<i64>(token) {
            return Ok(Value::Number(value.into()));
        }
        if let Ok(value) = serde_json::from_slice::<u64>(token) {
            return Ok(Value::Number(value.into()));
        }
    }
    let value = serde_json::from_slice::<f64>(token)?;
    finite_value(value)
}

fn finite_value(value: f64) -> Result<Value, serde_json::Error> {
    let number = serde_json::Number::from_f64(value)
        .ok_or_else(|| <serde_json::Error as serde::de::Error>::custom("number out of range"))?;
    let mut canonical = number.to_string();
    // The numeric151 wire explicitly signs positive scientific exponents.
    // Preserve that source convention, including Number::to_string users.
    if let Some(index) = canonical.find('e') {
        if canonical
            .as_bytes()
            .get(index + 1)
            .is_some_and(u8::is_ascii_digit)
        {
            canonical.insert(index + 1, '+');
        }
    }
    canonical.parse::<serde_json::Number>().map(Value::Number)
}

pub fn canonicalize_finite_numbers(value: &mut Value) {
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            Value::Number(number) if number.is_f64() => {
                if let Some(number) = number.as_f64() {
                    *value = finite_value(number).expect("finite numeric response");
                }
            }
            Value::Array(values) => pending.extend(values.iter_mut()),
            Value::Object(values) => pending.extend(values.values_mut()),
            _ => {}
        }
    }
}

fn assemble_validated(
    bytes: &[u8],
    original: &[u8],
    offset: usize,
    numbers: NumberMode,
) -> Result<Value, Value> {
    let mut frames = Vec::new();
    let mut root = None;
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'{' => {
                frames.push(Frame::Object(serde_json::Map::new(), None, index));
                index += 1;
            }
            b'[' => {
                frames.push(Frame::Array(Vec::new()));
                index += 1;
            }
            b'}' | b']' => {
                let value = match frames.pop().expect("validated container") {
                    Frame::Array(values) => Value::Array(values),
                    Frame::Object(values, _, start) => {
                        // Keep the pre-existing arbitrary_precision private-number
                        // mapping; the newly enabled RawValue marker stays literal.
                        if numbers == NumberMode::Exact
                            && values
                                .keys()
                                .next()
                                .is_some_and(|key| key == "$serde_json::private::Number")
                        {
                            serde_json::from_slice(&bytes[start..index + 1])
                                .map_err(|error| invalid_json_at(error, original, offset + start))?
                        } else {
                            Value::Object(values)
                        }
                    }
                };
                attach(value, &mut frames, &mut root);
                index += 1;
            }
            b'"' => {
                let start = index;
                index += 1;
                let mut escaped = false;
                while index < bytes.len() {
                    let byte = bytes[index];
                    index += 1;
                    if escaped {
                        escaped = false;
                    } else if byte == b'\\' {
                        escaped = true;
                    } else if byte == b'"' {
                        break;
                    }
                }
                let value: String = serde_json::from_slice(&bytes[start..index])
                    .map_err(|error| invalid_json_at(error, original, offset + start))?;
                if let Some(Frame::Object(_, key @ None, _)) = frames.last_mut() {
                    *key = Some(value);
                } else {
                    attach(Value::String(value), &mut frames, &mut root);
                }
            }
            b' ' | b'\n' | b'\r' | b'\t' | b':' | b',' => index += 1,
            _ => {
                let start = index;
                while index < bytes.len()
                    && !matches!(
                        bytes[index],
                        b' ' | b'\n' | b'\r' | b'\t' | b',' | b'}' | b']'
                    )
                {
                    index += 1;
                }
                let token = &bytes[start..index];
                let value =
                    if numbers == NumberMode::Finite && matches!(token[0], b'-' | b'0'..=b'9') {
                        finite_number(token)
                    } else {
                        serde_json::from_slice(token)
                    }
                    .map_err(|error| invalid_json_at(error, original, offset + start))?;
                attach(value, &mut frames, &mut root);
            }
        }
    }
    Ok(root.expect("validated root value"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn syntax_remains_serde_and_quoted_brackets_do_not_count() {
        let input = json!({"literal":"[{}]\"\\".repeat(700)}).to_string();
        assert_eq!(
            decode(input.as_bytes()).unwrap()["literal"],
            json!("[{}]\"\\".repeat(700))
        );
        for input in [b"{]".as_slice(), b"{} true".as_slice(), b"[1,]".as_slice()] {
            assert_eq!(decode(input).unwrap_err()["error"]["code"], "invalid_json");
        }
    }
    #[test]
    fn nesting_resource_is_structured_before_deserialization() {
        let input = format!(
            "{}0{}",
            "[".repeat(MAX_JSON_DEPTH + 1),
            "]".repeat(MAX_JSON_DEPTH + 1)
        );
        let error = decode(input.as_bytes()).unwrap_err();
        assert_eq!(error["error"]["code"], "resource_limit");
        assert_eq!(error["error"]["resource"]["kind"], "json_nesting");
        assert_eq!(error["error"]["resource"]["max_depth"], MAX_JSON_DEPTH);
        assert_eq!(decode(b"{\"op\":\"model\"}").unwrap()["op"], "model");
    }
    #[test]
    fn deep_validated_assembly_preserves_values_and_object_order() {
        let mut value:Value=serde_json::from_str(r#"{"z":"a[\\\"b","n":9007199254740993123456789,"d":-0.0,"t":true,"none":null,"z":"last"}"#).unwrap();
        for _ in 0..160 {
            let mut object = serde_json::Map::new();
            object.insert("next".into(), Value::Array(vec![value]));
            value = Value::Object(object);
        }
        let leaf = r#"{"z":"a[\\\"b","n":9007199254740993123456789,"d":-0.0,"t":true,"none":null,"z":"last"}"#;
        let bytes = format!("{}{}{}", "{\"next\":[".repeat(160), leaf, "]}".repeat(160));
        let actual = decode(bytes.as_bytes()).unwrap();
        assert_eq!(actual, value);
        assert_eq!(
            serde_json::to_vec(&actual).unwrap(),
            serde_json::to_vec(&value).unwrap()
        );
    }
}

#[cfg(test)]
mod numeric_compatibility {
    use super::*;
    #[test]
    fn opaque_keys_do_not_become_private_numbers() {
        let value = decode_with_limits(
            br#"{"$serde_json::private::Number":"1","$serde_json::private::RawValue":"not JSON"}"#,
            127,
            usize::MAX,
            NumberMode::Finite,
        )
        .unwrap();
        assert!(value.is_object());
        assert_eq!(value["$serde_json::private::Number"], "1");
        assert_eq!(value["$serde_json::private::RawValue"], "not JSON");
    }
    #[test]
    fn finite_kinds_and_negative_zero_are_explicit() {
        let decode = |s: &str| {
            decode_with_limits(s.as_bytes(), 127, usize::MAX, NumberMode::Finite).unwrap()
        };
        assert!(decode("1").as_number().unwrap().is_i64());
        assert!(decode("18446744073709551615").as_number().unwrap().is_u64());
        for input in ["-0", "-0.0"] {
            assert_eq!(
                decode(input).as_f64().unwrap().to_bits(),
                (-0.0_f64).to_bits()
            );
        }
        assert!(!decode("1.0").as_number().unwrap().is_i64());
        assert!(decode_with_limits(b"1e400", 127, usize::MAX, NumberMode::Finite).is_err());
    }
    #[test]
    fn numeric_container_boundary_is_preserved() {
        let value = format!("{}0{}", "[".repeat(127), "]".repeat(127));
        assert!(decode_with_limits(value.as_bytes(), 127, usize::MAX, NumberMode::Finite).is_ok());
        let value = format!("{}0{}", "[".repeat(128), "]".repeat(128));
        assert!(decode_with_limits(value.as_bytes(), 127, usize::MAX, NumberMode::Finite).is_err());
    }
}
