use std::io::{self, Read};

use birdsong::compile_to_ecma;

fn main() {
    let mut buffer = String::new();
    io::stdin()
        .read_to_string(&mut buffer)
        .expect("reading from stdin should terminate");

    println!("{}", compile_to_ecma(&buffer));
}
