use std::{
    io::{self, Read},
    sync::Arc,
};

use birdsong::{Scope, generate_ecma, lex, parse};

fn main() {
    let mut buffer = String::new();
    io::stdin()
        .read_to_string(&mut buffer)
        .expect("reading from stdin should terminate");

    let tokens = lex(&buffer);
    let interner = Arc::clone(&tokens.extras);
    let tokens = tokens.collect::<Result<Vec<_>, _>>().unwrap();
    let ast = parse(tokens).unwrap();

    println!("{}", generate_ecma(ast, Scope::new(interner)));
}
