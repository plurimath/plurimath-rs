//! Magnus bindings for the Ruby extension tier: `Plurimath::Native` carries
//! the transport query and the bounded JSON request as module functions, so
//! the extension hands Ruby the reply JSON without a C bridge in between.
//! Facade semantics stay in `request`; this module only moves bytes.

use magnus::{function, Error, Module, RString, Ruby};

fn abi_version() -> u32 {
    crate::plurimath_facade_abi_version()
}

fn engine_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// One bounded UTF-8 JSON request through the facade's transport (the same
/// decode and `request` the C ABI serves), or a magnus error when the input
/// is not a UTF-8 string.
fn request_json(input: RString) -> Result<String, Error> {
    Ok(crate::request_json_as_string(input.to_string()?.as_bytes()))
}

/// Defines `Plurimath::Native` on the running Ruby. `rb_define_module`
/// reuses the gem's `Plurimath` module when it is already defined.
pub fn init(ruby: &Ruby) -> Result<(), Error> {
    let native = ruby.define_module("Plurimath")?.define_module("Native")?;
    native.define_module_function("abi_version", function!(abi_version, 0))?;
    native.define_module_function("engine_version", function!(engine_version, 0))?;
    native.define_module_function("request_json", function!(request_json, 1))?;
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
