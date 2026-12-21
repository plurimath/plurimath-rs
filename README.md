# Plurimath for Rust

This repository contains one crate, `plurimath`, in [`plurimath/`](plurimath/):

| Module | Feature | Purpose |
| --- | --- | --- |
| crate root | `facade` (default) | Parse formulas into the Plurimath common model and render them through source-backed writers. |
| `plurimath::numeric` | `numeric` (default) | Evaluate canonical numeric and GUM JSON requests; enable `quantity` for unit-aware profiles. |
| `plurimath::gpu` | `gpu` | GPU arithmetic representation choice and numerical guards (CPU-testable layer). |
| `plurimath::json` | always | Bounded JSON transport shared by both kernels. |

```rust
let result = plurimath::request_json(
    br#"{"op":"parse","format":"asciimath","input":"x+y"}"#,
);
assert_eq!(result["ok"], true);
```

The format facade is being migrated against the Ruby source contract. Its
common model uses `{class, fields}` and preserves mixed values; storing a model
does not validate every class invariant. Explicit capability errors identify
remaining work. Universal format or generated-class parity is not claimed.

Both kernels expose Rust JSON entry points and separate version-1 C ABIs with
owned result/free functions. See [plurimath/README.md](plurimath/README.md),
[docs/facade.md](plurimath/docs/facade.md), [docs/numeric.md](plurimath/docs/numeric.md),
and `plurimath/include/` for request examples, limits and ownership rules.

Build and test from this directory with Rust 1.95:

```sh
cargo test --locked --all-features
cargo test --locked --no-default-features --features numeric
cargo clippy --locked --all-targets --all-features -- -D warnings
```

All external source dependencies are pinned in the manifest and root
`Cargo.lock`. The `plurimath::json` module supplies bounded JSON decoding for
both kernels.

The GitHub Actions workflow tests Linux and Windows. Releases are published
from `main` to crates.io through the `Release (crates.io)` workflow with
crates.io trusted publishing.
