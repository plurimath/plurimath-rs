//! PyO3 bindings for the CPython extension tier: the transport queries and
//! the bounded JSON request, mirroring the magnus tier's module functions.
//! Facade semantics stay in `request`; this module only moves bytes.

use pyo3::prelude::*;
use pyo3::types::PyBytes;

#[pyfunction]
fn abi_version() -> u32 {
    crate::plurimath_facade_abi_version()
}

#[pyfunction]
fn engine_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

/// One bounded UTF-8 JSON request through the facade's transport (the same
/// decode and `request` the C ABI serves).
#[pyfunction]
fn request_json<'py>(input: &'py Bound<'py, PyBytes>) -> PyResult<String> {
    Ok(crate::request_json_as_string(input.as_bytes()))
}

/// Defines the transport functions on the extension's module.
pub fn init(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_wrapped(wrap_pyfunction!(abi_version))?;
    module.add_wrapped(wrap_pyfunction!(engine_version))?;
    module.add_wrapped(wrap_pyfunction!(request_json))?;
    Ok(())
}
