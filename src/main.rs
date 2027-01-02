#![forbid(unsafe_code)]

//! SigmaOS-spreadsheet — CLI entry point.
//!
//! Commands:
//!   sigmaos-spreadsheet load FILE            print evaluated table
//!   sigmaos-spreadsheet save FILE IN OUT      evaluate IN, write OUT
//!   sigmaos-spreadsheet eval FILE CELL        print one cell's value
//!   sigmaos-spreadsheet set FILE CELL VALUE   set a cell, save back
//!   sigmaos-spreadsheet stats FILE            dims + formula/error counts
//!   sigmaos-spreadsheet errors FILE           list formula errors
//!   sigmaos-spreadsheet demo                  run a built-in demo sheet
//!   sigmaos-spreadsheet --help

use sigmaos_spreadsheet_lib::{parse_ref, Sheet, SheetError};
use std::process::ExitCode;

fn usage() -> &'static str {
    "usage:\n\
     \x20 sigmaos-spreadsheet load FILE\n\
     \x20 sigmaos-spreadsheet save FILE IN OUT\n\
     \x20 sigmaos-spreadsheet eval FILE CELL\n\
     \x20 sigmaos-spreadsheet set FILE CELL VALUE\n\
     \x20 sigmaos-spreadsheet stats FILE\n\
     \x20 sigmaos-spreadsheet errors FILE\n\
     \x20 sigmaos-spreadsheet demo\n\
     \x20 sigmaos-spreadsheet --help"
}

fn fail(msg: impl std::fmt::Display) -> ExitCode {
    eprintln!("sigmaos-spreadsheet: {msg}");
    ExitCode::FAILURE
}

fn cell_pos(s: &str) -> Result<(usize, usize), SheetError> {
    parse_ref(s).ok_or_else(|| SheetError::Formula {
        cell: s.to_string(),
        msg: "expected A1-style reference".into(),
    })
}

fn cmd_load(path: &str) -> ExitCode {
    match Sheet::load(path).and_then(|s| s.render_table()) {
        Ok(t) => {
            print!("{t}");
            ExitCode::SUCCESS
        }
        Err(e) => fail(e),
    }
}

fn cmd_save(_path: &str, input: &str, output: &str) -> ExitCode {
    match Sheet::load(input).and_then(|s| s.save(output)) {
        Ok(()) => {
            println!("wrote {output}");
            ExitCode::SUCCESS
        }
        Err(e) => fail(e),
    }
}

fn cmd_eval(path: &str, cellref: &str) -> ExitCode {
    let (r, c) = match cell_pos(cellref) {
        Ok(p) => p,
        Err(e) => return fail(e),
    };
    match Sheet::load(path).and_then(|s| s.eval_cell(r, c)) {
        Ok(v) => {
            println!("{}", v.display());
            ExitCode::SUCCESS
        }
        Err(e) => fail(e),
    }
}

fn cmd_set(path: &str, cellref: &str, value: &str) -> ExitCode {
    let (r, c) = match cell_pos(cellref) {
        Ok(p) => p,
        Err(e) => return fail(e),
    };
    match Sheet::load(path) {
        Ok(mut s) => {
            s.set_field(r, c, value);
            match s.save(path) {
                Ok(()) => {
                    println!("{cellref} = {value}");
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        Err(e) => fail(e),
    }
}

fn cmd_stats(path: &str) -> ExitCode {
    match Sheet::load(path) {
        Ok(s) => {
            let (rows, cols) = s.dims();
            let formulas = s
                .to_csv()
                .lines()
                .flat_map(|l| l.split(','))
                .filter(|f| f.trim_start().starts_with('='))
                .count();
            let errs = s.recalc_errors();
            println!("file:    {path}");
            println!("dims:    {rows}x{cols}");
            println!("cells:   {}", s.len());
            println!("formulas:{formulas}");
            println!("errors:  {}", errs.len());
            ExitCode::SUCCESS
        }
        Err(e) => fail(e),
    }
}

fn cmd_errors(path: &str) -> ExitCode {
    match Sheet::load(path) {
        Ok(s) => {
            let errs = s.recalc_errors();
            if errs.is_empty() {
                println!("no formula errors");
            } else {
                for (cell, err) in &errs {
                    println!("{cell}: {err}");
                }
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(e),
    }
}

fn cmd_demo() -> ExitCode {
    // build a demo sheet programmatically
    let mut s = Sheet::new();
    s.set_field(0, 0, "item");
    s.set_field(0, 1, "qty");
    s.set_field(0, 2, "price");
    s.set_field(1, 0, "apple");
    s.set_field(1, 1, "3");
    s.set_field(1, 2, "1.5");
    s.set_field(2, 0, "pear");
    s.set_field(2, 1, "2");
    s.set_field(2, 2, "2");
    s.set_field(3, 0, "total qty");
    s.set_field(3, 1, "=SUM(B2:B3)");
    s.set_field(3, 2, "=SUM(C2:C3)");
    s.set_field(4, 0, "avg price");
    s.set_field(4, 2, "=AVG(C2:C3)");
    s.set_field(5, 0, "check");
    s.set_field(5, 2, "=IF(B4,\"big\",\"small\")");
    match s.render_table() {
        Ok(t) => {
            print!("{t}");
            println!("\n-- csv --\n{}", s.to_csv());
            ExitCode::SUCCESS
        }
        Err(e) => fail(e),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        eprintln!("{}", usage());
        return ExitCode::FAILURE;
    };
    match cmd.as_str() {
        "load" => {
            let Some(f) = args.get(1) else {
                eprintln!("{}", usage());
                return ExitCode::FAILURE;
            };
            cmd_load(f)
        }
        "save" => {
            if args.len() < 4 {
                eprintln!("{}", usage());
                return ExitCode::FAILURE;
            }
            cmd_save(cmd, &args[2], &args[3])
        }
        "eval" => {
            if args.len() < 3 {
                eprintln!("{}", usage());
                return ExitCode::FAILURE;
            }
            cmd_eval(&args[1], &args[2])
        }
        "set" => {
            if args.len() < 4 {
                eprintln!("{}", usage());
                return ExitCode::FAILURE;
            }
            cmd_set(&args[1], &args[2], &args[3])
        }
        "stats" => {
            let Some(f) = args.get(1) else {
                eprintln!("{}", usage());
                return ExitCode::FAILURE;
            };
            cmd_stats(f)
        }
        "errors" => {
            let Some(f) = args.get(1) else {
                eprintln!("{}", usage());
                return ExitCode::FAILURE;
            };
            cmd_errors(f)
        }
        "demo" => cmd_demo(),
        "-h" | "--help" | "help" => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        other => {
            eprintln!("sigmaos-spreadsheet: unknown command: {other}\n{}", usage());
            ExitCode::FAILURE
        }
    }
}
