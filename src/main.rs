use std::{
    io::{self, Read},
    process::ExitCode,
};

use birdsong::compile_to_ecma;

fn main() -> ExitCode {
    let mut buffer = String::new();
    io::stdin()
        .read_to_string(&mut buffer)
        .expect("reading from stdin should terminate");

    match compile_to_ecma(&buffer) {
        Ok(ecma) => {
            println!("{ecma}");
            ExitCode::SUCCESS
        }
        Err(errors) => {
            errors
                .into_iter()
                .for_each(|error| eprintln!("{:?}", miette::Report::new(error)));
            ExitCode::FAILURE
        }
    }
}
