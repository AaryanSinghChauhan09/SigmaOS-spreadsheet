# STATUS — SigmaOS-spreadsheet

**State:** Implemented (Beta)

## Implemented

- RFC4180 CSV parser/serializer (`parse_csv`, `Sheet::from_csv`, `to_csv`)
  with quoted-field, escaped-quote, and embedded-comma/newline support;
  mid-field quotes treated as literals per RFC4180.
- Sparse `Sheet` cell store keyed by `(row, col)`; `A1`-style `parse_ref` /
  `fmt_ref`.
- Formula engine: tokenizer → recursive-descent parser → AST → evaluator.
  - Operators `+ - * / %`, unary minus, parentheses, `+` concat.
  - Cell refs, `A1:B2` ranges, function calls.
  - Functions: `SUM AVG MIN MAX COUNT PRODUCT ABS SQRT ROUND IF`.
  - Typed errors `#DIV/0! #VALUE! #NAME? #NUM!`.
- Lazy dependency evaluation with cycle detection reporting ordered paths.
- CLI: `load`, `save`, `eval`, `set`, `stats`, `errors`, `demo`.

## Tests

- 11 unit tests (CSV edge cases, refs, arithmetic, functions, div-by-zero,
  cycle detection, text passthrough, roundtrip, table render).
- 6 integration tests (file load/eval/save/set, cycle report, missing file).
- `cargo clippy --all-targets -- -D warnings` clean; `cargo fmt --check` clean.

## Known limits

- No comparison operators (`>`, `<`, `=`) in formulas — `IF` conditions use
  numeric truthiness (`IF(A1-5,...)`).
- Functions beyond the listed set are rejected with `#NAME?`.
- CSV-only; no XLSX/ODS import.
- No GUI; CLI + library only.
