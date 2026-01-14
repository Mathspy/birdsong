use std::sync::Arc;

use birdsong::{PROGRAM_1, Scope, Token, generate_ecma_from_test_function, parse};
use lasso::ThreadedRodeo;
use logos::Logos;

fn main() {
    let tokens = Token::lexer_with_extras(PROGRAM_1, Arc::new(ThreadedRodeo::new()));

    let interner = Arc::clone(&tokens.extras);

    let tokens = tokens.collect::<Result<Vec<_>, _>>().unwrap();

    let ast = parse(tokens).unwrap();

    println!(
        "{}",
        generate_ecma_from_test_function(ast, Arc::clone(&interner), Scope::new(interner))
    );
}
