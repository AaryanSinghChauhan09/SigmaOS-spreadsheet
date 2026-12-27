//! SigmaOS-spreadsheet — thin CLI entry point.
//!
//! The library lives in `src/lib.rs`; this binary only wires argv/stdout.

use sigmaos_spreadsheet_lib::{Component, ComponentLifecycle};

fn main() {
    let mut component = Component::new();
    if let Err(e) = component.init().and_then(|_| component.run()) {
        eprintln!("SigmaOS-spreadsheet: {e}");
        std::process::exit(1);
    }
    println!("SigmaOS-spreadsheet: ok");
}
