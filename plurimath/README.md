# Plurimath for Rust

The single Rust crate for Plurimath. One package carries the whole runtime:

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

let wire = plurimath::numeric::evaluate_json(
    r#"{"schema":"plurimath.evaluate.numeric/1","ast":{"type":"number","text":"2.10"}}"#,
);
```

The format facade is being migrated against the Ruby source contract. Its
common model uses `{class, fields}` and preserves mixed values; storing a model
does not validate every class invariant. Explicit capability errors identify
remaining work. Universal format or generated-class parity is not claimed.

Both kernels expose Rust JSON entry points and separate version-1 C ABIs with
owned result/free functions. The format API uses `op: "parse"` and
`op: "write"`; the evaluator uses its versioned numeric, quantity and GUM
request schemas. Their models and request protocols are distinct. C
declarations are in `include/`.

See [docs/facade.md](docs/facade.md), [docs/numeric.md](docs/numeric.md), and
the two documents beside them for request examples, limits and ownership rules.
Each request carries its options explicitly.

## Features

- `facade` (default): the format facade at the crate root (also reachable as
  `plurimath::facade`).
- `numeric` (default): the canonical numeric and GUM evaluator as
  `plurimath::numeric`.
- `gpu`: the GPU arithmetic representation and numerical guards layer as
  `plurimath::gpu` (implies `numeric`).
- `quantity`: unit-aware quantity requests in the numeric evaluator (implies
  `numeric`).
- `xml-stages`: generated MathML/OMML stage models under
  `xml_parse::stage` (implies `facade`).
- `python`, `python-extension`, `ruby`: PyO3 and magnus binding modules.

## Build and test

Use Rust 1.95 from this directory:

```sh
cargo test --locked --all-features
cargo test --locked --no-default-features --features numeric
cargo clippy --locked --all-targets --all-features -- -D warnings
```

All external source dependencies are pinned in `Cargo.toml` and the repository
root `Cargo.lock`. Releases are published from `main` to crates.io through the
`Release (crates.io)` workflow with crates.io trusted publishing.
