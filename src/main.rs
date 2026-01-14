use std::{
    io::{self, Read},
    sync::Arc,
};

use birdsong::{Scope, Token, generate_ecma_from_test_function, parse};
use lasso::ThreadedRodeo;
use logos::Logos;

fn main() {
    let mut buffer = String::new();
    io::stdin()
        .read_to_string(&mut buffer)
        .expect("reading from stdin should terminate");

    let tokens = Token::lexer_with_extras(&buffer, Arc::new(ThreadedRodeo::new()));
    let interner = Arc::clone(&tokens.extras);
    let tokens = tokens.collect::<Result<Vec<_>, _>>().unwrap();
    let ast = parse(tokens).unwrap();

    println!(
        "{}",
        generate_ecma_from_test_function(ast, Arc::clone(&interner), Scope::new(interner))
    );
}
