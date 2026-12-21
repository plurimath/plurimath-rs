//! Magnus bindings for the Ruby extension tier: `Plurimath::Numeric::Native`
//! carries the transport query and the evaluation request as module
//! functions. Numeric semantics stay in `evaluate_json`; this module only
//! moves bytes.

use magnus::{function, Error, Module, RString, Ruby};

fn abi_version() -> u32 {
    crate::numeric::plurimath_numeric_abi_version()
}

fn engine_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

fn evaluate_json(input: RString) -> Result<String, Error> {
    Ok(crate::numeric::evaluate_json(&input.to_string()?))
}

/// Defines `Plurimath::Numeric::Native` on the running Ruby.
pub fn init(ruby: &Ruby) -> Result<(), Error> {
    let native = ruby
        .define_module("Plurimath")?
        .define_module("Numeric")?
        .define_module("Native")?;
    native.define_module_function("abi_version", function!(abi_version, 0))?;
    native.define_module_function("engine_version", function!(engine_version, 0))?;
    native.define_module_function("evaluate_json", function!(evaluate_json, 1))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn queries_match_the_transport() {
        assert_eq!(super::abi_version(), 1);
        assert!(!super::engine_version().is_empty());
    }
}
