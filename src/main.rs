use std::sync::Arc;

use lasso::{Spur, ThreadedRodeo};
use logos::Logos;

const PROGRAM_1: &str = "
    fn test() -> int {
        add(4, 5)
    }
";

type InternedString = Spur;

#[derive(Logos, Debug, PartialEq, Eq, Hash, Clone)]
#[logos(skip r"[ \t\n]+")]
#[logos(extras = Arc<ThreadedRodeo>)]
enum Token {
    #[token("fn")]
    Fn,

    #[token("->")]
    Arrow,

    #[token("{")]
    BraceOpen,

    #[token("}")]
    BraceClose,

    #[token("(")]
    ParenOpen,

    #[token(")")]
    ParenClose,

    #[token(",")]
    Comma,

    #[regex(r"[1-9][_1-9]*", |lex| lex.slice().parse::<i64>().unwrap())]
    Int(i64),

    #[regex(r"[\p{XID_Start}_]\p{XID_Continue}*", |lex| lex.extras.get_or_intern(lex.slice()))]
    Ident(InternedString),
}

fn main() {
    let mut tokens = Token::lexer_with_extras(PROGRAM_1, Arc::new(ThreadedRodeo::new()));

    let interner = Arc::clone(&tokens.extras);

    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::Fn));
    assert_eq!(
        tokens.next().transpose().unwrap(),
        Some(Token::Ident(interner.get("test").unwrap()))
    );
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::ParenOpen));
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::ParenClose));
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::Arrow));
    assert_eq!(
        tokens.next().transpose().unwrap(),
        Some(Token::Ident(interner.get("int").unwrap()))
    );
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::BraceOpen));
    assert_eq!(
        tokens.next().transpose().unwrap(),
        Some(Token::Ident(interner.get("add").unwrap()))
    );
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::ParenOpen));
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::Int(4)));
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::Comma));
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::Int(5)));
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::ParenClose));
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::BraceClose));
}
