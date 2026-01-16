use std::{
    io::{self, Read},
    sync::Arc,
};

use birdsong::{Lexer, Scope, generate_ecma, parse};
use lasso::ThreadedRodeo;

fn main() {
    let mut buffer = String::new();
    io::stdin()
        .read_to_string(&mut buffer)
        .expect("reading from stdin should terminate");

    let interner = Arc::new(ThreadedRodeo::new());
    let lexer = Lexer::new(&buffer, Arc::clone(&interner));
    // TODO: we need to handle spans proper
    let tokens = lexer
        .lex()
        .unwrap()
        .into_iter()
        .map(|(token, _)| token)
        .collect::<Vec<_>>();
    let ast = parse(tokens).unwrap();

    println!("{}", generate_ecma(ast, Scope::new(interner)));
}
