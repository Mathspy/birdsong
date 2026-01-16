use std::{borrow::Cow, collections::HashMap, sync::Arc};

use birdsong_ecma::{
    EcmaArrowFunctionExpression, EcmaAst, EcmaCallExpression, EcmaDeclarationStatement,
    EcmaDeclarationStatementKind, EcmaExpression, EcmaFormalParameters, EcmaIdentifierExpression,
    EcmaNumericLiteral, EcmaReturnStatement, EcmaStatement,
};
use boxcar::Vec as ConcurrentVec;
use lasso::{Spur, ThreadedRodeo};
use logos::{Lexer, Logos};

type InternedString = Spur;

#[derive(Logos, Debug, PartialEq, Eq, Hash, Clone)]
#[logos(skip r"[ \t\n]+")]
#[logos(extras = Arc<ThreadedRodeo>)]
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
}

pub fn lex(program: &str) -> Lexer<'_, Token> {
    Token::lexer(program)
}

#[derive(Debug, PartialEq)]
pub struct FunctionCallExpr {
    pub name: InternedString,
    pub args: Vec<Expr>,
}

#[derive(Debug, PartialEq)]
pub enum Expr {
    IntLit(i64),
    FunctionCall(FunctionCallExpr),
}

#[derive(Debug, PartialEq)]
pub struct FunctionBody {
    pub last_expr: Expr,
}

#[derive(Debug, PartialEq)]
pub struct Function {
    pub name: InternedString,
    pub return_type: InternedString,
    pub body: FunctionBody,
}

#[derive(Debug, PartialEq)]
pub struct Ast {
    pub functions: Vec<Function>,
}

#[derive(Debug)]
pub struct ParseError;
impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ParseError")
    }
}
impl std::error::Error for ParseError {}

pub fn parse(tokens: Vec<Token>) -> Result<Ast, ParseError> {
    struct ParserError<'a> {
        _tokens: &'a [Token],
    }
    type ParserResult<'a, T> = Result<(&'a [Token], T), ParserError<'a>>;

    impl<'a> ParserError<'a> {
        fn err<T>(tokens: &'a [Token]) -> Result<T, Self> {
            Err(ParserError { _tokens: tokens })
        }
    }

    impl<'a> From<ParserError<'a>> for ParseError {
        fn from(_: ParserError) -> Self {
            ParseError
        }
    }

    fn eat_token_match_type(tokens: &[Token], token_type: Token) -> ParserResult<'_, &Token> {
        match tokens.split_first() {
            Some((token, new_tokens))
                if std::mem::discriminant(token) == std::mem::discriminant(&token_type) =>
            {
                Ok((new_tokens, token))
            }
            Some(_) | None => ParserError::err(tokens),
        }
    }

    fn eat_identifier(tokens: &[Token]) -> ParserResult<'_, InternedString> {
        match tokens.split_first() {
            Some((Token::Ident(ident), new_tokens)) => Ok((new_tokens, *ident)),
            Some(_) | None => ParserError::err(tokens),
        }
    }

    fn parse_expr(tokens: &[Token]) -> ParserResult<'_, Expr> {
        match tokens.split_first() {
            Some((Token::Int(int), tokens)) => Ok((tokens, Expr::IntLit(*int))),
            Some((Token::Ident(ident), tokens)) => {
                let (tokens, _) = eat_token_match_type(tokens, Token::ParenOpen)?;

                let mut args = Vec::new();
                let mut tokens = tokens;
                loop {
                    if let Some((&Token::ParenClose, new_tokens)) = tokens.split_first() {
                        tokens = new_tokens;
                        break;
                    }

                    let (new_tokens, arg) = parse_expr(tokens)?;
                    args.push(arg);

                    match new_tokens.split_first() {
                        Some((Token::Comma, new_tokens)) => {
                            tokens = new_tokens;
                            continue;
                        }
                        Some((Token::ParenClose, new_tokens)) => {
                            tokens = new_tokens;
                            break;
                        }
                        _ => return ParserError::err(new_tokens),
                    }
                }

                Ok((
                    tokens,
                    Expr::FunctionCall(FunctionCallExpr { name: *ident, args }),
                ))
            }
            _ => ParserError::err(tokens),
        }
    }

    fn parse_function(tokens: &[Token]) -> ParserResult<'_, Function> {
        let (tokens, _) = eat_token_match_type(tokens, Token::Fn)?;
        let (tokens, name) = eat_identifier(tokens)?;
        let (tokens, _) = eat_token_match_type(tokens, Token::ParenOpen)?;
        let (tokens, _) = eat_token_match_type(tokens, Token::ParenClose)?;

        let (tokens, _) = eat_token_match_type(tokens, Token::Arrow)?;
        let (tokens, return_type) = eat_identifier(tokens)?;

        let (tokens, _) = eat_token_match_type(tokens, Token::BraceOpen)?;
        let (tokens, last_expr) = parse_expr(tokens)?;
        let (tokens, _) = eat_token_match_type(tokens, Token::BraceClose)?;

        Ok((
            tokens,
            Function {
                name,
                return_type,
                body: FunctionBody { last_expr },
            },
        ))
    }

    let (_, function) = parse_function(tokens.as_slice())?;

    Ok(Ast {
        functions: vec![function],
    })
}

/// Currently includes built in functions only
#[derive(Clone, Copy)]
enum Func {
    Add,
}

/// Currently includes built in functions only
enum Ty {
    Int,
}

pub struct Scope {
    functions: HashMap<InternedString, Func>,
    _types: HashMap<InternedString, Ty>,

    visted_builtin_functions: Arc<ConcurrentVec<Func>>,
    interner: Arc<ThreadedRodeo>,
}

impl Scope {
    pub fn new(interner: Arc<ThreadedRodeo>) -> Self {
        Self {
            functions: HashMap::from([(interner.get_or_intern("add"), Func::Add)]),
            _types: HashMap::from([(interner.get_or_intern("int"), Ty::Int)]),

            visted_builtin_functions: Arc::new(ConcurrentVec::new()),
            interner,
        }
    }

    fn get_func(&self, name: InternedString) -> Option<&Func> {
        self.functions.get(&name)
    }

    fn mark_visited_function(&self, func: &Func) {
        self.visted_builtin_functions.push(*func);
    }
}

pub fn generate_ecma(ast: Ast, env: Scope) -> String {
    fn generate_ecma_from_function(function: &Function, scope: &Scope) -> EcmaStatement {
        EcmaStatement::DeclarationStatement(Box::new(EcmaDeclarationStatement {
            kind: EcmaDeclarationStatementKind::Const,
            name: Cow::Owned(scope.interner.resolve(&function.name).to_owned()),
            value: EcmaExpression::ArrowFunctionExpression(Box::new(EcmaArrowFunctionExpression {
                params: EcmaFormalParameters { items: Vec::new() },
                body: vec![EcmaStatement::ReturnStatement(Box::new(
                    EcmaReturnStatement {
                        argument: Some(generate_ecma_from_expr(&function.body.last_expr, scope)),
                    },
                ))],
            })),
        }))
    }

    fn generate_ecma_from_expr(expr: &Expr, scope: &Scope) -> EcmaExpression {
        match expr {
            Expr::IntLit(int) => {
                EcmaExpression::NumericLiteral(Box::new(EcmaNumericLiteral::Int(*int)))
            }
            Expr::FunctionCall(function_call_expr) => {
                let Some(function_to_call) = scope.get_func(function_call_expr.name) else {
                    todo!();
                };

                scope.mark_visited_function(function_to_call);

                match function_to_call {
                    Func::Add => {
                        if function_call_expr.args.len() != 2 {
                            todo!();
                        }

                        EcmaExpression::CallExpression(Box::new(EcmaCallExpression {
                            callee: EcmaExpression::CallExpression(Box::new(EcmaCallExpression {
                                callee: EcmaExpression::IdentifierExpression(Box::new(
                                    EcmaIdentifierExpression {
                                        id: Cow::from("add"),
                                    },
                                )),
                                arguments: vec![generate_ecma_from_expr(
                                    function_call_expr.args.first().unwrap(),
                                    scope,
                                )],
                            })),
                            arguments: vec![generate_ecma_from_expr(
                                function_call_expr.args.get(1).unwrap(),
                                scope,
                            )],
                        }))
                    }
                }
            }
        }
    }

    fn generate_ecma_builtin_function(func: &Func) -> EcmaStatement {
        match func {
            Func::Add => EcmaStatement::RawStatement("const add=(a)=>(b)=>a+b;"),
        }
    }

    let functions = ast
        .functions
        .iter()
        .map(|function| generate_ecma_from_function(function, &env))
        .collect::<Vec<_>>();

    let mut body = Vec::with_capacity(env.visted_builtin_functions.count() + ast.functions.len());
    body.extend(
        env.visted_builtin_functions
            .iter()
            .map(|(_, func)| generate_ecma_builtin_function(func)),
    );
    body.extend(functions);

    let ecma_ast = EcmaAst { body };

    format!("{ecma_ast}")
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use lasso::ThreadedRodeo;

    use super::{Ast, Expr, Function, FunctionBody, FunctionCallExpr, Token, lex, parse};

    pub const PROGRAM_1: &str = "
    fn test() -> int {
        add(4, 5)
    }
";

    #[test]
    fn lexing_genesis() {
        let tokens = lex(PROGRAM_1);
        let interner = Arc::clone(&tokens.extras);

        assert_eq!(
            tokens.collect::<Result<Vec<_>, _>>(),
            Ok(vec![
                Token::Fn,
                Token::Ident(interner.get("test").unwrap()),
                Token::ParenOpen,
                Token::ParenClose,
                Token::Arrow,
                Token::Ident(interner.get("int").unwrap()),
                Token::BraceOpen,
                Token::Ident(interner.get("add").unwrap()),
                Token::ParenOpen,
                Token::Int(4),
                Token::Comma,
                Token::Int(5),
                Token::ParenClose,
                Token::BraceClose,
            ])
        );
    }

    #[test]
    fn parsing_genesis() {
        let interner = Arc::new(ThreadedRodeo::new());

        let tokens = vec![
            Token::Fn,
            Token::Ident(interner.get_or_intern("test")),
            Token::ParenOpen,
            Token::ParenClose,
            Token::Arrow,
            Token::Ident(interner.get_or_intern("int")),
            Token::BraceOpen,
            Token::Ident(interner.get_or_intern("add")),
            Token::ParenOpen,
            Token::Int(4),
            Token::Comma,
            Token::Int(5),
            Token::ParenClose,
            Token::BraceClose,
        ];

        let ast = parse(tokens).unwrap();

        assert_eq!(
            ast,
            Ast {
                functions: vec![Function {
                    name: interner.get("test").unwrap(),
                    return_type: interner.get("int").unwrap(),
                    body: FunctionBody {
                        last_expr: Expr::FunctionCall(FunctionCallExpr {
                            name: interner.get("add").unwrap(),
                            args: vec![Expr::IntLit(4), Expr::IntLit(5)]
                        })
                    }
                }]
            }
        );
    }
}
