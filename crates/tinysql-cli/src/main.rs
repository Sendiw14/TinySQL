//! TINYSQL cli adapter. Not implemented yet.

use std::process::ExitCode;

fn main() -> ExitCode {
    eprintln!("tinysql-cli {}: not implemented yet", env!("CARGO_PKG_VERSION"));
    ExitCode::FAILURE
}
