//! `sazn-mcp`: the SAZN MCP server over stdio.
//!
//! Reads JSON-RPC 2.0 requests (one object per line) from stdin and writes the
//! responses to stdout. Every tool is backed by the public crates; secret
//! knowledge never lives in this process (see the library docs).

use std::io::{self, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let stdin = io::stdin();
    let stdout = io::stdout();
    match sazn_mcp::serve(stdin.lock(), stdout.lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            report(&error);
            ExitCode::FAILURE
        }
    }
}

/// Reports a fatal transport error on stderr: there is nowhere else to report
/// it, and a broken stderr must not turn into a panic.
fn report(error: &io::Error) {
    let mut stderr = io::stderr().lock();
    let _ = writeln!(stderr, "sazn-mcp: {error}");
}
