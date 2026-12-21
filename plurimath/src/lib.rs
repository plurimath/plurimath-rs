//! Plurimath for Rust.
//!
//! One entry point for the Plurimath workspace: parse formulas into the
//! common model and render them through source-backed writers
//! ([`facade`], enabled by default), and evaluate canonical numeric,
//! quantity and GUM JSON requests ([`numeric`], enabled by default).
//! Enable the `gpu` feature for the GPU arithmetic representation and
//! numerical guards layer ([`gpu`]).
//!
//! The facade and numeric kernels are also published as separate crates
//! (`plurimath-facade`, `plurimath-numeric`) for consumers that need one
//! kernel without the other.

#[cfg(feature = "facade")]
pub use plurimath_facade as facade;
#[cfg(feature = "facade")]
pub use plurimath_facade::*;

#[cfg(feature = "numeric")]
pub use plurimath_numeric as numeric;

#[cfg(feature = "gpu")]
pub use plurimath_gpu as gpu;
