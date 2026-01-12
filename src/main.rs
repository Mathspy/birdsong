use std::{collections::HashMap, sync::Arc};

use birdsong_ecma::{
    EcmaArrowFunctionExpression, EcmaAst, EcmaBinaryExpression, EcmaBinaryOperator,
    EcmaCallExpression, EcmaExpression, EcmaExpressionStatement, EcmaFormalParameters,
    EcmaNumericLiteral, EcmaReturnStatement, EcmaStatement,
};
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

    /// Same as Rust identifiers
    /// https://doc.rust-lang.org/beta/reference/identifiers.html
    #[regex(r"[\p{XID_Start}_]\p{XID_Continue}*", |lex| lex.extras.get_or_intern(lex.slice()))]
    Ident(InternedString),
}

#[derive(Debug, PartialEq)]
struct FunctionCallExpr {
    name: InternedString,
    args: Vec<Expr>,
}

#[derive(Debug, PartialEq)]
enum Expr {
    IntLit(i64),
    FunctionCall(FunctionCallExpr),
}

#[derive(Debug, PartialEq)]
struct FunctionBody {
    last_expr: Expr,
}

#[derive(Debug, PartialEq)]
struct Function {
    name: InternedString,
    return_type: InternedString,
    body: FunctionBody,
}

#[derive(Debug, PartialEq)]
struct Ast {
    functions: Vec<Function>,
}

fn parse(tokens: Vec<Token>) -> Result<Ast, ()> {
    struct ParserError<'a> {
        _tokens: &'a [Token],
    }
    type ParserResult<'a, T> = Result<(&'a [Token], T), ParserError<'a>>;

    impl<'a> ParserError<'a> {
        fn err<T>(tokens: &'a [Token]) -> Result<T, Self> {
            Err(ParserError { _tokens: tokens })
        }
    }

    impl<'a> From<ParserError<'a>> for () {
        fn from(_: ParserError) -> Self {}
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
enum Func {
    Add,
}

/// Currently includes built in functions only
enum Ty {
    Int,
}

struct Scope {
    functions: HashMap<InternedString, Func>,
    _types: HashMap<InternedString, Ty>,
}

impl Scope {
    fn new(interner: Arc<ThreadedRodeo>) -> Self {
        Self {
            functions: HashMap::from([(interner.get_or_intern("add"), Func::Add)]),
            _types: HashMap::from([(interner.get_or_intern("int"), Ty::Int)]),
        }
    }

    fn get_func(&self, name: InternedString) -> Option<&Func> {
        self.functions.get(&name)
    }
}

fn generate_ecma_from_test_function(ast: Ast, interner: Arc<ThreadedRodeo>, env: Scope) -> String {
    let function = ast
        .functions
        .into_iter()
        .find(|func| {
            func.name
                == interner
                    .get("test")
                    .expect("couldn't find test interned string in test")
        })
        .expect("couldn't find test function in test");

    fn ecma_program_boilerplate(body: Vec<EcmaStatement>) -> EcmaAst {
        EcmaAst {
            body: vec![EcmaStatement::ExpressionStatement(Box::new(
                EcmaExpressionStatement {
                    expression: EcmaExpression::CallExpression(Box::new(EcmaCallExpression {
                        callee: EcmaExpression::ArrowFunctionExpression(Box::new(
                            EcmaArrowFunctionExpression {
                                params: EcmaFormalParameters {},
                                body,
                            },
                        )),
                    })),
                },
            ))],
        }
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

                match function_to_call {
                    Func::Add => {
                        if function_call_expr.args.len() != 2 {
                            todo!();
                        }

                        EcmaExpression::BinaryExpression(Box::new(EcmaBinaryExpression {
                            left: generate_ecma_from_expr(
                                function_call_expr.args.first().unwrap(),
                                scope,
                            ),
                            operator: EcmaBinaryOperator::Addition,
                            right: generate_ecma_from_expr(
                                function_call_expr.args.get(1).unwrap(),
                                scope,
                            ),
                        }))
                    }
                }
            }
        }
    }

    let ecma_ast = ecma_program_boilerplate(vec![EcmaStatement::ReturnStatement(Box::new(
        EcmaReturnStatement {
            argument: Some(generate_ecma_from_expr(&function.body.last_expr, &env)),
        },
    ))]);

    format!("{ecma_ast}")
}

fn main() {
    let tokens = Token::lexer_with_extras(PROGRAM_1, Arc::new(ThreadedRodeo::new()));

    let interner = Arc::clone(&tokens.extras);

    let tokens = tokens.collect::<Result<Vec<_>, _>>().unwrap();

    assert_eq!(
        tokens,
        vec![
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
        ]
    );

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

    println!(
        "{}",
        generate_ecma_from_test_function(ast, Arc::clone(&interner), Scope::new(interner))
    );
}
