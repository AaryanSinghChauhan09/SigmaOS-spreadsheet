//! SigmaOS-spreadsheet — CSV spreadsheet engine with formulas.
//!
//! RFC4180 CSV parsing, a typed cell model, and a recursive-descent
//! formula evaluator supporting arithmetic, cell references, ranges,
//! and aggregate functions (SUM/AVG/MIN/MAX/COUNT/PRODUCT). Recalculation
//! is dependency-aware with cycle detection.

#![forbid(unsafe_code)]
#![warn(missing_docs)]

use std::collections::BTreeMap;
use std::fmt;

/// Errors raised by the spreadsheet engine.
#[derive(Debug, Clone, PartialEq)]
pub enum SheetError {
    /// Malformed CSV (unclosed quote, ragged handling is lenient).
    Csv(String),
    /// Formula parse failure.
    Formula {
        /// A1-style address of the offending cell.
        cell: String,
        /// Human-readable parse error.
        msg: String,
    },
    /// Runtime evaluation failure — carries the spreadsheet error token.
    Eval {
        /// A1-style address of the offending cell.
        cell: String,
        /// Spreadsheet error token (e.g. `#DIV/0!`).
        token: &'static str,
    },
    /// Circular reference detected during recalc.
    Cycle(Vec<String>),
    /// I/O failure.
    Io(String),
}

impl fmt::Display for SheetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SheetError::Csv(m) => write!(f, "csv: {m}"),
            SheetError::Formula { cell, msg } => write!(f, "formula in {cell}: {msg}"),
            SheetError::Eval { cell, token } => write!(f, "{cell}: {token}"),
            SheetError::Cycle(c) => write!(f, "circular reference: {}", c.join(" -> ")),
            SheetError::Io(m) => write!(f, "io: {m}"),
        }
    }
}

impl std::error::Error for SheetError {}

/// A single cell value.
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    /// No content.
    Empty,
    /// Numeric literal.
    Number(f64),
    /// Text (also holds raw CSV strings that are not formulas/numbers).
    Text(String),
    /// Formula text including the leading '='.
    Formula(String),
}

impl Cell {
    /// Parse a raw CSV field into a cell. `=...` becomes a formula,
    /// plain numerics become numbers, everything else is text.
    pub fn from_field(s: &str) -> Cell {
        let t = s.trim();
        if t.starts_with('=') && t.len() > 1 {
            return Cell::Formula(t.to_string());
        }
        if !t.is_empty() && t.parse::<f64>().is_ok() {
            return Cell::Number(t.parse().unwrap());
        }
        if t.is_empty() {
            Cell::Empty
        } else {
            Cell::Text(t.to_string())
        }
    }

    /// Render a cell for CSV output (formulas/numbers verbatim, text quoted
    /// when it contains CSV-significant characters).
    pub fn to_field(&self) -> String {
        match self {
            Cell::Empty => String::new(),
            Cell::Number(n) => fmt_num(*n),
            Cell::Text(s) => quote_field(s),
            Cell::Formula(f) => f.clone(),
        }
    }
}

fn fmt_num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        let s = format!("{n}");
        s
    }
}

fn quote_field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Parse RFC4180 CSV text into rows of raw fields.
pub fn parse_csv(input: &str) -> Result<Vec<Vec<String>>, SheetError> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            match c {
                '"' => {
                    if chars.peek() == Some(&'"') {
                        chars.next();
                        field.push('"');
                    } else {
                        in_quotes = false;
                    }
                }
                _ => field.push(c),
            }
        } else {
            match c {
                // A quote only opens a quoted field at field start;
                // elsewhere it is a literal character (RFC4180).
                '"' if field.is_empty() => in_quotes = true,
                '"' => field.push('"'),
                ',' => {
                    row.push(std::mem::take(&mut field));
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    if !(row.len() == 1 && row[0].is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    }
                }
                '\r' => {} // tolerate CRLF
                _ => field.push(c),
            }
        }
    }
    if in_quotes {
        return Err(SheetError::Csv("unclosed quote".into()));
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}

/// Serialize rows of cells to CSV.
pub fn render_csv(rows: &[Vec<Cell>]) -> String {
    let mut out = String::new();
    for r in rows {
        let line: Vec<String> = r.iter().map(Cell::to_field).collect();
        out.push_str(&line.join(","));
        out.push('\n');
    }
    out
}

/// Convert an A1-style reference to (row, col) zero-based.
pub fn parse_ref(s: &str) -> Option<(usize, usize)> {
    let b = s.as_bytes();
    if b.is_empty() {
        return None;
    }
    let mut col = 0usize;
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_uppercase() {
        col = col * 26 + (b[i] - b'A' + 1) as usize;
        i += 1;
    }
    if i == 0 || i == b.len() {
        return None;
    }
    let row: usize = s[i..].parse().ok()?;
    if row == 0 {
        return None;
    }
    Some((row - 1, col - 1))
}

/// Convert (row, col) zero-based to A1-style.
pub fn fmt_ref(row: usize, col: usize) -> String {
    let mut c = col + 1;
    let mut s = String::new();
    while c > 0 {
        c -= 1;
        s.insert(0, (b'A' + (c % 26) as u8) as char);
        c /= 26;
    }
    format!("{s}{}", row + 1)
}

/// A spreadsheet: sparse map of (row,col) -> Cell.
#[derive(Debug, Clone, Default)]
pub struct Sheet {
    cells: BTreeMap<(usize, usize), Cell>,
}

impl Sheet {
    /// Empty sheet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Load from CSV text.
    pub fn from_csv(text: &str) -> Result<Sheet, SheetError> {
        let rows = parse_csv(text)?;
        let mut sh = Sheet::new();
        for (r, row) in rows.iter().enumerate() {
            for (c, f) in row.iter().enumerate() {
                let cell = Cell::from_field(f);
                if !matches!(cell, Cell::Empty) {
                    sh.cells.insert((r, c), cell);
                }
            }
        }
        Ok(sh)
    }

    /// Load from a file path.
    pub fn load(path: &str) -> Result<Sheet, SheetError> {
        let text =
            std::fs::read_to_string(path).map_err(|e| SheetError::Io(format!("{path}: {e}")))?;
        Sheet::from_csv(&text)
    }

    /// Write to a file path.
    pub fn save(&self, path: &str) -> Result<(), SheetError> {
        let text = self.to_csv();
        std::fs::write(path, text).map_err(|e| SheetError::Io(format!("{path}: {e}")))
    }

    /// Serialize back to CSV (dense rectangle up to used bounds).
    pub fn to_csv(&self) -> String {
        if self.cells.is_empty() {
            return String::new();
        }
        let max_r = self.cells.keys().map(|k| k.0).max().unwrap();
        let max_c = self.cells.keys().map(|k| k.1).max().unwrap();
        let mut rows = Vec::with_capacity(max_r + 1);
        for r in 0..=max_r {
            let mut row = Vec::with_capacity(max_c + 1);
            for c in 0..=max_c {
                row.push(self.cells.get(&(r, c)).cloned().unwrap_or(Cell::Empty));
            }
            rows.push(row);
        }
        render_csv(&rows)
    }

    /// Get a cell.
    pub fn get(&self, row: usize, col: usize) -> &Cell {
        self.cells.get(&(row, col)).unwrap_or(&Cell::Empty)
    }

    /// Set a cell from a raw field string.
    pub fn set_field(&mut self, row: usize, col: usize, field: &str) {
        let cell = Cell::from_field(field);
        if matches!(cell, Cell::Empty) {
            self.cells.remove(&(row, col));
        } else {
            self.cells.insert((row, col), cell);
        }
    }

    /// Number of non-empty cells.
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    /// Whether the sheet is empty.
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    /// Bounding box (rows, cols) of used cells.
    pub fn dims(&self) -> (usize, usize) {
        match (
            self.cells.keys().map(|k| k.0).max(),
            self.cells.keys().map(|k| k.1).max(),
        ) {
            (Some(r), Some(c)) => (r + 1, c + 1),
            _ => (0, 0),
        }
    }

    /// Evaluate a cell to a display value (formulas resolved).
    /// Detects cycles via a visiting set.
    pub fn eval_cell(&self, row: usize, col: usize) -> Result<Value, SheetError> {
        let mut visiting = Vec::new();
        self.eval_at(row, col, &mut visiting)
    }

    fn eval_at(
        &self,
        row: usize,
        col: usize,
        visiting: &mut Vec<(usize, usize)>,
    ) -> Result<Value, SheetError> {
        let name = fmt_ref(row, col);
        match self.get(row, col) {
            Cell::Empty => Ok(Value::Empty),
            Cell::Number(n) => Ok(Value::Number(*n)),
            Cell::Text(t) => Ok(Value::Text(t.clone())),
            Cell::Formula(f) => {
                if visiting.contains(&(row, col)) {
                    let mut cyc: Vec<String> =
                        visiting.iter().map(|&(r, c)| fmt_ref(r, c)).collect();
                    cyc.push(name.clone());
                    return Err(SheetError::Cycle(cyc));
                }
                visiting.push((row, col));
                let res = eval_formula(f, self, visiting, &name);
                debug_assert_eq!(visiting.last(), Some(&(row, col)));
                visiting.pop();
                res
            }
        }
    }

    /// Evaluate all formulas; returns map of cell-name -> error token for
    /// cells that failed (cycles/errors are per-cell, not fatal).
    pub fn recalc_errors(&self) -> BTreeMap<String, String> {
        let mut errs = BTreeMap::new();
        for (&(r, c), cell) in &self.cells {
            if matches!(cell, Cell::Formula(_)) {
                match self.eval_cell(r, c) {
                    Err(SheetError::Eval { token, .. }) => {
                        errs.insert(fmt_ref(r, c), token.to_string());
                    }
                    Err(SheetError::Cycle(cyc)) => {
                        errs.insert(fmt_ref(r, c), format!("cycle:{}", cyc.join(">")));
                    }
                    Err(e) => {
                        errs.insert(fmt_ref(r, c), e.to_string());
                    }
                    Ok(_) => {}
                }
            }
        }
        errs
    }

    /// Render the used rectangle as a text table with evaluated values.
    pub fn render_table(&self) -> Result<String, SheetError> {
        let (rows, cols) = self.dims();
        let mut grid: Vec<Vec<String>> = Vec::with_capacity(rows);
        for r in 0..rows {
            let mut line = Vec::with_capacity(cols);
            for c in 0..cols {
                let v = match self.eval_cell(r, c) {
                    Ok(v) => v.display(),
                    Err(e) => format!("ERR:{e}"),
                };
                line.push(v);
            }
            grid.push(line);
        }
        // column widths
        let mut widths = vec![0usize; cols];
        for line in &grid {
            for (c, cell) in line.iter().enumerate() {
                widths[c] = widths[c].max(cell.chars().count());
            }
        }
        let mut out = String::new();
        // header row: column letters
        let header: Vec<String> = (0..cols)
            .map(|c| {
                let mut s = String::new();
                let mut n = c + 1;
                while n > 0 {
                    n -= 1;
                    s.insert(0, (b'A' + (n % 26) as u8) as char);
                    n /= 26;
                }
                s
            })
            .collect();
        let hdr: Vec<String> = std::iter::once(String::new())
            .chain(
                header
                    .iter()
                    .enumerate()
                    .map(|(i, h)| format!("{h:>w$}", w = widths[i])),
            )
            .collect();
        out.push_str(&hdr.join("  "));
        out.push('\n');
        for (r, line) in grid.iter().enumerate() {
            let mut cells = vec![format!("{:>2}", r + 1)];
            for (c, v) in line.iter().enumerate() {
                cells.push(format!("{v:>w$}", w = widths[c]));
            }
            out.push_str(&cells.join("  "));
            out.push('\n');
        }
        Ok(out)
    }
}

/// Evaluated value of a cell.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Empty cell.
    Empty,
    /// Number.
    Number(f64),
    /// Text.
    Text(String),
    /// Error token (#DIV/0! etc).
    Error(&'static str),
}

impl Value {
    /// Display form for tables.
    pub fn display(&self) -> String {
        match self {
            Value::Empty => String::new(),
            Value::Number(n) => fmt_num(*n),
            Value::Text(t) => t.clone(),
            Value::Error(e) => e.to_string(),
        }
    }

    fn as_f64(&self) -> Result<f64, &'static str> {
        match self {
            Value::Number(n) => Ok(*n),
            Value::Empty => Ok(0.0),
            Value::Text(t) => t.trim().parse::<f64>().map_err(|_| "#VALUE!"),
            Value::Error(e) => Err(e),
        }
    }
}

// ── formula parser/evaluator ─────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Str(String),
    Ref(String),   // A1
    Range(String), // A1:B2
    Func(String),  // SUM(
    Op(char),      // + - * / % ( ) ,
    Invalid(&'static str),
}

fn tokenize(src: &str) -> Result<Vec<Tok>, SheetError> {
    let b: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        let c = b[i];
        match c {
            ' ' | '\t' => i += 1,
            '+' | '-' | '*' | '/' | '%' | '(' | ')' | ',' => {
                out.push(Tok::Op(c));
                i += 1;
            }
            '0'..='9' | '.' => {
                let start = i;
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == '.') {
                    i += 1;
                }
                let s: String = b[start..i].iter().collect();
                match s.parse::<f64>() {
                    Ok(n) => out.push(Tok::Num(n)),
                    Err(_) => out.push(Tok::Invalid("#VALUE!")),
                }
            }
            '"' => {
                i += 1;
                let mut s = String::new();
                while i < b.len() && b[i] != '"' {
                    s.push(b[i]);
                    i += 1;
                }
                if i >= b.len() {
                    return Err(SheetError::Formula {
                        cell: String::new(),
                        msg: "unterminated string".into(),
                    });
                }
                i += 1;
                out.push(Tok::Str(s));
            }
            'A'..='Z' | 'a'..='z' | '_' => {
                let start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == '_' || b[i] == '.') {
                    i += 1;
                }
                let word: String = b[start..i].iter().collect::<String>().to_uppercase();
                // function call?
                let mut j = i;
                while j < b.len() && (b[j] == ' ' || b[j] == '\t') {
                    j += 1;
                }
                if j < b.len() && b[j] == '(' && is_func(&word) {
                    out.push(Tok::Func(word));
                    i = j; // leave '(' for Op token
                    continue;
                }
                // range? A1:B2 — ':' must immediately follow the word
                if i < b.len() && b[i] == ':' {
                    let right_start = i + 1;
                    let mut k = right_start;
                    while k < b.len() && (b[k].is_ascii_alphanumeric() || b[k] == '.') {
                        k += 1;
                    }
                    let left: String = b[start..i].iter().collect();
                    let right: String = b[right_start..k].iter().collect();
                    if parse_ref(&left).is_some() && parse_ref(&right).is_some() {
                        out.push(Tok::Range(format!("{left}:{right}")));
                        i = k;
                        continue;
                    }
                }
                if parse_ref(&word).is_some() {
                    out.push(Tok::Ref(word));
                } else if is_func_call_word(&word, &b, i) {
                    out.push(Tok::Func(word));
                } else {
                    out.push(Tok::Invalid("#NAME?"));
                }
            }
            _ => {
                return Err(SheetError::Formula {
                    cell: String::new(),
                    msg: format!("unexpected char '{c}'"),
                })
            }
        }
    }
    Ok(out)
}

fn is_func(w: &str) -> bool {
    matches!(
        w,
        "SUM" | "AVG" | "MIN" | "MAX" | "COUNT" | "PRODUCT" | "ABS" | "SQRT" | "ROUND" | "IF"
    )
}

fn is_func_call_word(word: &str, b: &[char], i: usize) -> bool {
    // word followed by '(' but not caught earlier (no space skip case)
    is_func(word) && i < b.len() && b[i] == '('
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    cell: String,
}

enum Node {
    Num(f64),
    Str(String),
    Ref(usize, usize),
    Range(usize, usize, usize, usize),
    Unary(char, Box<Node>),
    Binary(char, Box<Node>, Box<Node>),
    Call(String, Vec<Node>),
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }
    fn peek_op(&self, ops: &[char]) -> Option<char> {
        match self.peek() {
            Some(Tok::Op(o)) if ops.contains(o) => Some(*o),
            _ => None,
        }
    }

    fn parse_expr(&mut self) -> Result<Node, SheetError> {
        let mut left = self.parse_term()?;
        while let Some(op) = self.peek_op(&['+', '-']) {
            self.next();
            let right = self.parse_term()?;
            left = Node::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_term(&mut self) -> Result<Node, SheetError> {
        let mut left = self.parse_factor()?;
        while let Some(op) = self.peek_op(&['*', '/', '%']) {
            self.next();
            let right = self.parse_factor()?;
            left = Node::Binary(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_factor(&mut self) -> Result<Node, SheetError> {
        match self.next() {
            Some(Tok::Num(n)) => Ok(Node::Num(n)),
            Some(Tok::Str(s)) => Ok(Node::Str(s)),
            Some(Tok::Ref(r)) => {
                let (row, col) = parse_ref(&r).ok_or_else(|| self.err("bad ref"))?;
                Ok(Node::Ref(row, col))
            }
            Some(Tok::Range(r)) => {
                let (a, b) = r.split_once(':').unwrap();
                let (r1, c1) = parse_ref(a).ok_or_else(|| self.err("bad range"))?;
                let (r2, c2) = parse_ref(b).ok_or_else(|| self.err("bad range"))?;
                Ok(Node::Range(r1.min(r2), c1.min(c2), r1.max(r2), c1.max(c2)))
            }
            Some(Tok::Func(f)) => {
                // consume '('
                match self.next() {
                    Some(Tok::Op('(')) => {}
                    _ => return Err(self.err("expected ( after function")),
                }
                let mut args = Vec::new();
                if self.peek() != Some(&Tok::Op(')')) {
                    loop {
                        args.push(self.parse_expr()?);
                        match self.next() {
                            Some(Tok::Op(',')) => continue,
                            Some(Tok::Op(')')) => break,
                            _ => return Err(self.err("expected , or ) in call")),
                        }
                    }
                } else {
                    self.next();
                }
                Ok(Node::Call(f, args))
            }
            Some(Tok::Op('-')) => Ok(Node::Unary('-', Box::new(self.parse_factor()?))),
            Some(Tok::Op('+')) => self.parse_factor(),
            Some(Tok::Op('(')) => {
                let n = self.parse_expr()?;
                match self.next() {
                    Some(Tok::Op(')')) => Ok(n),
                    _ => Err(self.err("missing )")),
                }
            }
            Some(Tok::Invalid(t)) => Err(SheetError::Eval {
                cell: self.cell.clone(),
                token: t,
            }),
            _ => Err(self.err("unexpected token")),
        }
    }

    fn err(&self, msg: &str) -> SheetError {
        SheetError::Formula {
            cell: self.cell.clone(),
            msg: msg.into(),
        }
    }
}

fn eval_formula(
    src: &str,
    sheet: &Sheet,
    visiting: &mut Vec<(usize, usize)>,
    cell: &str,
) -> Result<Value, SheetError> {
    let expr = src.strip_prefix('=').unwrap_or(src);
    let toks = tokenize(expr).map_err(|mut e| {
        if let SheetError::Formula { cell: c, .. } = &mut e {
            if c.is_empty() {
                *c = cell.to_string();
            }
        }
        e
    })?;
    let mut p = Parser {
        toks,
        pos: 0,
        cell: cell.to_string(),
    };
    let node = p.parse_expr()?;
    if p.pos != p.toks.len() {
        return Err(SheetError::Formula {
            cell: cell.into(),
            msg: "trailing tokens".into(),
        });
    }
    eval_node(&node, sheet, visiting, cell)
}

fn eval_node(
    n: &Node,
    sheet: &Sheet,
    visiting: &mut Vec<(usize, usize)>,
    cell: &str,
) -> Result<Value, SheetError> {
    match n {
        Node::Num(v) => Ok(Value::Number(*v)),
        Node::Str(s) => Ok(Value::Text(s.clone())),
        Node::Ref(r, c) => sheet.eval_at(*r, *c, visiting),
        Node::Range(..) => Err(SheetError::Formula {
            cell: cell.into(),
            msg: "bare range".into(),
        }),
        Node::Unary('-', e) => {
            let v =
                eval_node(e, sheet, visiting, cell)?
                    .as_f64()
                    .map_err(|t| SheetError::Eval {
                        cell: cell.into(),
                        token: t,
                    })?;
            Ok(Value::Number(-v))
        }
        Node::Unary(_, _) => Err(SheetError::Formula {
            cell: cell.into(),
            msg: "bad unary operator".into(),
        }),
        Node::Binary(op, l, r) => {
            let lv = eval_node(l, sheet, visiting, cell)?;
            let rv = eval_node(r, sheet, visiting, cell)?;
            // string concat for +
            if *op == '+' {
                if let (Value::Text(a), Value::Text(b)) = (&lv, &rv) {
                    return Ok(Value::Text(format!("{a}{b}")));
                }
            }
            let a = lv.as_f64().map_err(|t| SheetError::Eval {
                cell: cell.into(),
                token: t,
            })?;
            let b = rv.as_f64().map_err(|t| SheetError::Eval {
                cell: cell.into(),
                token: t,
            })?;
            let res = match op {
                '+' => a + b,
                '-' => a - b,
                '*' => a * b,
                '/' => {
                    if b == 0.0 {
                        return Err(SheetError::Eval {
                            cell: cell.into(),
                            token: "#DIV/0!",
                        });
                    }
                    a / b
                }
                '%' => {
                    if b == 0.0 {
                        return Err(SheetError::Eval {
                            cell: cell.into(),
                            token: "#DIV/0!",
                        });
                    }
                    a % b
                }
                _ => unreachable!(),
            };
            Ok(Value::Number(res))
        }
        Node::Call(name, args) => eval_call(name, args, sheet, visiting, cell),
    }
}

fn collect_nums(
    args: &[Node],
    sheet: &Sheet,
    visiting: &mut Vec<(usize, usize)>,
    cell: &str,
) -> Result<Vec<f64>, SheetError> {
    let mut out = Vec::new();
    for a in args {
        match a {
            Node::Range(r1, c1, r2, c2) => {
                for r in *r1..=*r2 {
                    for c in *c1..=*c2 {
                        let v = sheet.eval_at(r, c, visiting)?;
                        if let Ok(n) = v.as_f64() {
                            if !matches!(v, Value::Empty) {
                                out.push(n);
                            }
                        }
                    }
                }
            }
            _ => {
                let v = eval_node(a, sheet, visiting, cell)?;
                match v {
                    Value::Empty => {}
                    other => out.push(other.as_f64().map_err(|t| SheetError::Eval {
                        cell: cell.into(),
                        token: t,
                    })?),
                }
            }
        }
    }
    Ok(out)
}

fn eval_call(
    name: &str,
    args: &[Node],
    sheet: &Sheet,
    visiting: &mut Vec<(usize, usize)>,
    cell: &str,
) -> Result<Value, SheetError> {
    match name {
        "SUM" | "AVG" | "MIN" | "MAX" | "COUNT" | "PRODUCT" => {
            let nums = collect_nums(args, sheet, visiting, cell)?;
            if nums.is_empty() {
                return Ok(Value::Number(0.0));
            }
            let res = match name {
                "SUM" => nums.iter().sum(),
                "AVG" => nums.iter().sum::<f64>() / nums.len() as f64,
                "MIN" => nums.iter().cloned().fold(f64::INFINITY, f64::min),
                "MAX" => nums.iter().cloned().fold(f64::NEG_INFINITY, f64::max),
                "COUNT" => return Ok(Value::Number(nums.len() as f64)),
                "PRODUCT" => nums.iter().product(),
                _ => unreachable!(),
            };
            Ok(Value::Number(res))
        }
        "ABS" | "SQRT" | "ROUND" => {
            if args.len() != if name == "ROUND" { 2 } else { 1 } {
                return Err(SheetError::Formula {
                    cell: cell.into(),
                    msg: format!("{name} arity"),
                });
            }
            let v = eval_node(&args[0], sheet, visiting, cell)?
                .as_f64()
                .map_err(|t| SheetError::Eval {
                    cell: cell.into(),
                    token: t,
                })?;
            let res = match name {
                "ABS" => v.abs(),
                "SQRT" => {
                    if v < 0.0 {
                        return Err(SheetError::Eval {
                            cell: cell.into(),
                            token: "#NUM!",
                        });
                    }
                    v.sqrt()
                }
                "ROUND" => {
                    let d = eval_node(&args[1], sheet, visiting, cell)?
                        .as_f64()
                        .map_err(|t| SheetError::Eval {
                            cell: cell.into(),
                            token: t,
                        })?;
                    let p = 10f64.powf(d);
                    (v * p).round() / p
                }
                _ => unreachable!(),
            };
            Ok(Value::Number(res))
        }
        "IF" => {
            if args.len() != 3 {
                return Err(SheetError::Formula {
                    cell: cell.into(),
                    msg: "IF arity".into(),
                });
            }
            let cond = eval_node(&args[0], sheet, visiting, cell)?
                .as_f64()
                .map_err(|t| SheetError::Eval {
                    cell: cell.into(),
                    token: t,
                })?;
            eval_node(
                if cond != 0.0 { &args[1] } else { &args[2] },
                sheet,
                visiting,
                cell,
            )
        }
        _ => Err(SheetError::Formula {
            cell: cell.into(),
            msg: format!("unknown function {name}"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet_with(cells: &[((usize, usize), &str)]) -> Sheet {
        let mut s = Sheet::new();
        for &((r, c), v) in cells {
            s.set_field(r, c, v);
        }
        s
    }

    #[test]
    fn csv_roundtrip_quotes() {
        let rows = parse_csv("a,\"b,c\",\"d\"\"e\"\n1,2,3\n").unwrap();
        assert_eq!(rows[0], vec!["a", "b,c", "d\"e"]);
        assert_eq!(rows[1], vec!["1", "2", "3"]);
    }

    #[test]
    fn csv_unclosed_quote_errors() {
        assert!(matches!(parse_csv("\"abc"), Err(SheetError::Csv(_))));
    }

    #[test]
    fn ref_parse_fmt() {
        assert_eq!(parse_ref("A1"), Some((0, 0)));
        assert_eq!(parse_ref("BC12"), Some((11, 54)));
        assert_eq!(fmt_ref(11, 54), "BC12");
        assert_eq!(parse_ref("A0"), None);
    }

    #[test]
    fn arithmetic() {
        let s = sheet_with(&[]);
        let sh = Sheet::from_csv("=1+2*3\n=(1+2)*3\n=10/4\n=-5+2\n").unwrap();
        assert_eq!(sh.eval_cell(0, 0).unwrap(), Value::Number(7.0));
        assert_eq!(sh.eval_cell(1, 0).unwrap(), Value::Number(9.0));
        assert_eq!(sh.eval_cell(2, 0).unwrap(), Value::Number(2.5));
        assert_eq!(sh.eval_cell(3, 0).unwrap(), Value::Number(-3.0));
        let _ = s;
    }

    #[test]
    fn cell_refs_and_ranges() {
        let sh = Sheet::from_csv("1\n2\n3\n=SUM(A1:A3)\n=AVG(A1:A3)\n=A1+A2\n").unwrap();
        assert_eq!(sh.eval_cell(3, 0).unwrap(), Value::Number(6.0));
        assert_eq!(sh.eval_cell(4, 0).unwrap(), Value::Number(2.0));
        assert_eq!(sh.eval_cell(5, 0).unwrap(), Value::Number(3.0));
    }

    #[test]
    fn functions() {
        let sh = Sheet::from_csv("5\n-2\n=MIN(A1:A2)\n=MAX(A1:A2)\n=PRODUCT(A1:A2)\n=COUNT(A1:A2)\n=ABS(A2)\n=SQRT(16)\n\"=ROUND(2.567,2)\"\n\"=IF(A1-5,\"\"zero\"\",\"\"nonzero\"\")\"\n").unwrap();
        assert_eq!(sh.eval_cell(2, 0).unwrap(), Value::Number(-2.0));
        assert_eq!(sh.eval_cell(3, 0).unwrap(), Value::Number(5.0));
        assert_eq!(sh.eval_cell(4, 0).unwrap(), Value::Number(-10.0));
        assert_eq!(sh.eval_cell(5, 0).unwrap(), Value::Number(2.0));
        assert_eq!(sh.eval_cell(6, 0).unwrap(), Value::Number(2.0));
        assert_eq!(sh.eval_cell(7, 0).unwrap(), Value::Number(4.0));
        assert_eq!(sh.eval_cell(8, 0).unwrap(), Value::Number(2.57));
        assert_eq!(sh.eval_cell(9, 0).unwrap(), Value::Text("nonzero".into()));
    }

    #[test]
    fn div_zero() {
        let sh = Sheet::from_csv("=1/0\n").unwrap();
        assert!(matches!(
            sh.eval_cell(0, 0),
            Err(SheetError::Eval {
                token: "#DIV/0!",
                ..
            })
        ));
    }

    #[test]
    fn cycle_detected() {
        let sh = Sheet::from_csv("=B1,=A1\n").unwrap();
        assert!(matches!(sh.eval_cell(0, 0), Err(SheetError::Cycle(_))));
        let errs = sh.recalc_errors();
        assert!(errs.contains_key("A1"));
    }

    #[test]
    fn text_passthrough() {
        let sh = Sheet::from_csv("hello\n=A1\n=\"quoted\"\n").unwrap();
        assert_eq!(sh.eval_cell(1, 0).unwrap(), Value::Text("hello".into()));
        assert_eq!(sh.eval_cell(2, 0).unwrap(), Value::Text("quoted".into()));
    }

    #[test]
    fn roundtrip() {
        let sh = Sheet::from_csv("name,qty,price\napple,3,1.5\npear,2,2\n").unwrap();
        let csv = sh.to_csv();
        let sh2 = Sheet::from_csv(&csv).unwrap();
        assert_eq!(sh.dims(), sh2.dims());
        assert_eq!(sh.len(), sh2.len());
    }

    #[test]
    fn render_table_runs() {
        let sh = Sheet::from_csv("a,b\n1,=A2*2\n").unwrap();
        let t = sh.render_table().unwrap();
        assert!(t.contains('2'));
    }
}
