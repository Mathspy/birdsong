use std::{fmt, sync::Arc};

use lasso::{Spur, ThreadedRodeo};
use logos::{Logos, SpannedIter};

use crate::span::Span;

pub type InternedString = Spur;

#[derive(Logos, Debug, PartialEq, Eq, Hash, Clone, Copy)]
#[logos(skip r"[ \t\n]+")]
#[logos(extras = Arc<ThreadedRodeo>)]
#[logos(error(char, |lexer| lexer.slice().chars().next().unwrap()))]
pub enum Token {
    #[token("fn")]
    Fn,

    #[token("effect")]
    Effect,

    #[token("eff")]
    Eff,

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

    #[token(":")]
    Colon,

    #[token(";")]
    Semi,

    #[token("|")]
    Bar,

    #[regex(r"[1-9][_1-9]*", |lex| lex.slice().parse::<i64>().unwrap())]
    Int(i64),

    #[regex(r#"".*?""#, |lex| {
        let slice = lex.slice();
        lex.extras.get_or_intern(&slice[1..slice.len() - 1])
    })]
    String(InternedString),

    /// Same as Rust identifiers
    /// https://doc.rust-lang.org/beta/reference/identifiers.html
    #[regex(r"[\p{XID_Start}_]\p{XID_Continue}*", |lex| lex.extras.get_or_intern(lex.slice()))]
    Ident(InternedString),

    /// Represents the end of the input
    Eof,

    /// Any unrecognized character will be lexed individually here and then we keep going
    ///
    /// This allows us to treat lex errors as a type of parse error in the next stage of compilation
    Unexpected(char),
}

impl fmt::Display for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Token::Fn => f.write_str("`fn`"),
            Token::Effect => f.write_str("`effect`"),
            Token::Eff => f.write_str("`eff`"),
            Token::Arrow => f.write_str("`->`"),
            Token::BraceOpen => f.write_str("`{`"),
            Token::BraceClose => f.write_str("`}`"),
            Token::ParenOpen => f.write_str("`(`"),
            Token::ParenClose => f.write_str("`)`"),
            Token::Comma => f.write_str("`,`"),
            Token::Colon => f.write_str("`:`"),
            Token::Semi => f.write_str("`;`"),
            Token::Bar => f.write_str("`|`"),
            Token::Unexpected(char) => write!(f, "`{char}`"),
            Token::Int(_) => f.write_str("integer literal"),
            Token::String(_) => f.write_str("string literal"),
            Token::Ident(_) => f.write_str("identity"),
            Token::Eof => f.write_str("end of input"),
        }
    }
}

pub struct Lexer<'a> {
    inner: SpannedIter<'a, Token>,
}

impl<'a> Lexer<'a> {
    pub fn new(source: &'a str, interner: Arc<ThreadedRodeo>) -> Lexer<'a> {
        Self {
            inner: Token::lexer_with_extras(source, interner).spanned(),
        }
    }

    pub fn lex(self) -> Vec<(Token, Span)> {
        self.inner
            .map(|(result, range)| match result {
                Ok(token) => (token, Span::from(range)),
                Err(unexpected) => (Token::Unexpected(unexpected), Span::from(range)),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use lasso::ThreadedRodeo;

    use super::Lexer;
    use crate::{lex::Token, span::Span};

    pub const PROGRAM_1: &str = "
fn test() -> int {
    add(4, 5)
}
    ";

    pub const BAD_PROGRAM_1: &str = "
fn test() --> int {
    add(4, 5)
}
    ";

    #[test]
    fn lexing_genesis() {
        let interner = Arc::new(ThreadedRodeo::new());
        let lexer = Lexer::new(PROGRAM_1.trim(), Arc::clone(&interner));

        assert_eq!(
            lexer.lex(),
            vec![
                (Token::Fn, Span::new(0, 2)),
                (Token::Ident(interner.get("test").unwrap()), Span::new(3, 7)),
                (Token::ParenOpen, Span::new(7, 8)),
                (Token::ParenClose, Span::new(8, 9)),
                (Token::Arrow, Span::new(10, 12)),
                (
                    Token::Ident(interner.get("int").unwrap()),
                    Span::new(13, 16)
                ),
                (Token::BraceOpen, Span::new(17, 18)),
                (
                    Token::Ident(interner.get("add").unwrap()),
                    Span::new(23, 26)
                ),
                (Token::ParenOpen, Span::new(26, 27)),
                (Token::Int(4), Span::new(27, 28)),
                (Token::Comma, Span::new(28, 29)),
                (Token::Int(5), Span::new(30, 31)),
                (Token::ParenClose, Span::new(31, 32)),
                (Token::BraceClose, Span::new(33, 34)),
            ]
        );
    }

    #[test]
    fn lexing_false_genesis_1() {
        let interner = Arc::new(ThreadedRodeo::new());
        let lexer = Lexer::new(BAD_PROGRAM_1.trim(), Arc::clone(&interner));

        assert_eq!(
            lexer.lex(),
            vec![
                (Token::Fn, Span::new(0, 2)),
                (Token::Ident(interner.get("test").unwrap()), Span::new(3, 7)),
                (Token::ParenOpen, Span::new(7, 8)),
                (Token::ParenClose, Span::new(8, 9)),
                (Token::Unexpected('-'), Span::new(10, 11)),
                (Token::Arrow, Span::new(11, 13)),
                (
                    Token::Ident(interner.get("int").unwrap()),
                    Span::new(14, 17)
                ),
                (Token::BraceOpen, Span::new(18, 19)),
                (
                    Token::Ident(interner.get("add").unwrap()),
                    Span::new(24, 27)
                ),
                (Token::ParenOpen, Span::new(27, 28)),
                (Token::Int(4), Span::new(28, 29)),
                (Token::Comma, Span::new(29, 30)),
                (Token::Int(5), Span::new(31, 32)),
                (Token::ParenClose, Span::new(32, 33)),
                (Token::BraceClose, Span::new(34, 35)),
            ]
        );
    }
}
