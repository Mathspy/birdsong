use logos::Logos;

const PROGRAM_1: &str = "
    fn test() -> int {
        add(4, 5)
    }
";

#[derive(Logos, Debug, PartialEq, Eq, Hash, Clone)]
#[logos(skip r"[ \t\n]+")]
enum Token<'source> {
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

    #[regex(r"[\p{XID_Start}_]\p{XID_Continue}*")]
    Ident(&'source str),
}

fn main() {
    let mut tokens = Token::lexer(PROGRAM_1);

    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::Fn));
    assert_eq!(
        tokens.next().transpose().unwrap(),
        Some(Token::Ident("test"))
    );
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::ParenOpen));
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::ParenClose));
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::Arrow));
    assert_eq!(
        tokens.next().transpose().unwrap(),
        Some(Token::Ident("int"))
    );
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::BraceOpen));
    assert_eq!(
        tokens.next().transpose().unwrap(),
        Some(Token::Ident("add"))
    );
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::ParenOpen));
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::Int(4)));
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::Comma));
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::Int(5)));
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::ParenClose));
    assert_eq!(tokens.next().transpose().unwrap(), Some(Token::BraceClose));
}
