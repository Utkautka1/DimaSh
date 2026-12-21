//! Тонкая Unix-точка входа для бинарника `dimash`.

use std::process::ExitCode;

use dimash_cli::{parse_args, run};

fn main() -> ExitCode {
    let args = match parse_args(std::env::args_os().skip(1)) {
        Ok(args) => args,
        Err(error) => return error.exit_code(),
    };
    run(args).into()
}
