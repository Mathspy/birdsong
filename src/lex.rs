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
            Token::Arrow => f.write_str("`->`"),
            Token::BraceOpen => f.write_str("`{`"),
            Token::BraceClose => f.write_str("`}`"),
            Token::ParenOpen => f.write_str("`(`"),
            Token::ParenClose => f.write_str("`)`"),
            Token::Comma => f.write_str("`,`"),
            Token::Unexpected(char) => write!(f, "`{char}`"),
            Token::Int(_) => f.write_str("integer literal"),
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
