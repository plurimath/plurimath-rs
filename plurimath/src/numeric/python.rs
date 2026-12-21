//! PyO3 bindings for the CPython extension tier: the transport queries and
//! the evaluation request, mirroring the magnus tier's module functions.

use pyo3::prelude::*;

#[pyfunction]
fn abi_version() -> u32 {
    crate::numeric::plurimath_numeric_abi_version()
}

#[pyfunction]
fn engine_version() -> String {
    env!("CARGO_PKG_VERSION").to_owned()
}

#[pyfunction]
fn evaluate_json(input: &str) -> String {
    crate::numeric::evaluate_json(input)
}

/// Defines the transport functions on the extension's module.
pub fn init(module: &Bound<'_, PyModule>) -> PyResult<()> {
    module.add_wrapped(wrap_pyfunction!(abi_version))?;
    module.add_wrapped(wrap_pyfunction!(engine_version))?;
    module.add_wrapped(wrap_pyfunction!(evaluate_json))?;
    Ok(())
}
