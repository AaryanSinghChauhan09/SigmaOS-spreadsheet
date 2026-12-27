# SigmaOS-spreadsheet

A CSV spreadsheet engine with formulas — part of the SigmaOS component fleet.

## What it does

- **RFC4180 CSV parsing** — quoted fields, escaped quotes (`""`), embedded
  commas/newlines; ragged rows tolerated, unclosed quotes rejected.
- **Typed cell model** — `Empty` / `Number` / `Text` / `Formula`.
- **Formula evaluator** — recursive-descent parser producing an AST, then a
  tree-walking evaluator.
  - Arithmetic: `+ - * / %`, unary `-`, parentheses, `+` string concat.
  - References: `A1`-style cells; ranges `A1:B2`.
  - Functions: `SUM`, `AVG`, `MIN`, `MAX`, `COUNT`, `PRODUCT`, `ABS`, `SQRT`,
    `ROUND`, `IF`.
  - Errors: `#DIV/0!`, `#VALUE!`, `#NAME?`, `#NUM!`.
- **Dependency-aware recalculation** — formulas resolve lazily through
  referenced cells; circular references are detected and reported as an
  ordered cycle path (`A1>B1>A1`).

## CLI

```sh
sigmaos-spreadsheet load FILE          # evaluated table (aligned grid)
sigmaos-spreadsheet save FILE IN OUT   # evaluate IN, write OUT as CSV
sigmaos-spreadsheet eval FILE CELL     # print one cell's value
sigmaos-spreadsheet set FILE CELL VAL  # set a cell, save back
sigmaos-spreadsheet stats FILE         # dims, cell/formula/error counts
sigmaos-spreadsheet errors FILE        # list formula errors
sigmaos-spreadsheet demo               # built-in demo sheet
```

## Formula syntax notes

- Formulas start with `=` and are stored as CSV fields. Because CSV uses
  commas as delimiters, formulas containing commas (function calls, `IF`
  branches) must be quoted per RFC4180:

  ```csv
  item,qty
  apple,3
  total,"=SUM(B2:B3)"
  flag,"=IF(B4-0,""yes"",""no"")"
  ```

## Library

```rust
use sigmaos_spreadsheet_lib::Sheet;

let sheet = Sheet::from_csv("a,b\n1,2\n=SUM(A2:B2)\n")?;
assert_eq!(sheet.eval_cell(2, 0)?, Value::Number(3.0));
```

## Development

```sh
cargo build
cargo test
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --all -- --check
```

## See Also

- `COMPONENT.toml` — component manifest
- `STATUS.md` — implementation status
- SigmaOS fleet registry: `SigmaOS/COMPONENTS.toml`
