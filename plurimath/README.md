# Plurimath for Rust

The single Rust entry point for Plurimath. It re-exports the format facade
(parse formulas into the common model and render them through source-backed
writers) at the crate root, and exposes the numeric evaluator as
`plurimath::numeric`:

```rust
let result = plurimath::request_json(
    br#"{"op":"parse","format":"asciimath","input":"x+y"}"#,
);
assert_eq!(result["ok"], true);

let wire = plurimath::numeric::evaluate_json(
    r#"{"schema":"plurimath.evaluate.numeric/1","ast":{"type":"number","text":"2.10"}}"#,
);
```

## Features

- `facade` (default): re-export `plurimath-facade` at the crate root and as
  `plurimath::facade`.
- `numeric` (default): expose `plurimath-numeric` as `plurimath::numeric`.
- `gpu`: expose the GPU arithmetic representation and numerical guards
  layer as `plurimath::gpu`.
- `quantity`, `xml-stages`, `python`, `ruby`: forward the matching features
  of the facade/numeric crates.

The facade and numeric kernels are also published separately as
`plurimath-facade` and `plurimath-numeric` for consumers that need only one
kernel.
