use std::{cell::Cell, collections::HashMap, sync::Arc};

use lasso::{Spur, ThreadedRodeo};
use logos::Logos;
use oxc_allocator::{Allocator as JsAllocator, Box as JsBox, Vec as JsVec};
use oxc_ast::ast::{
    ArrowFunctionExpression as JsArrowFunctionExpression, BinaryExpression as JsBinaryExpression,
    BinaryOperator as JsBinaryOperator, CallExpression as JsCallExpression,
    Expression as JsExpression, ExpressionStatement as JsExpressionStatement,
    FormalParameterKind as JsFormalParameterKind, FormalParameters as JsFormalParameters,
    FunctionBody as JsFunctionBody, NumberBase as JsNumberBase, NumericLiteral as JsNumericLiteral,
    Program, ReturnStatement as JsReturnStatement, SourceType, Span as JsSpan,
    Statement as JsStatement,
};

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

fn generate_js_from_test_function(ast: Ast, interner: Arc<ThreadedRodeo>, env: Scope) -> String {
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

    let allocator = JsAllocator::new();

    fn js_program_boilerplate<'a>(
        body: JsFunctionBody<'a>,
        allocator: &'a JsAllocator,
    ) -> Program<'a> {
        Program {
            // TODO: Proper span information needed for generation?
            span: JsSpan::empty(0),
            source_text: "",
            comments: JsVec::new_in(allocator),
            hashbang: None,
            directives: JsVec::new_in(allocator),
            body: JsVec::from_array_in(
                [JsStatement::ExpressionStatement(JsBox::new_in(
                    JsExpressionStatement {
                        span: JsSpan::empty(0),
                        expression: JsExpression::CallExpression(JsBox::new_in(
                            JsCallExpression {
                                span: JsSpan::empty(0),
                                callee: JsExpression::ArrowFunctionExpression(JsBox::new_in(
                                    JsArrowFunctionExpression {
                                        span: JsSpan::empty(0),
                                        type_parameters: None,
                                        params: JsBox::new_in(
                                            JsFormalParameters {
                                                span: JsSpan::empty(0),
                                                items: JsVec::new_in(allocator),
                                                rest: None,
                                                kind: JsFormalParameterKind::ArrowFormalParameters,
                                            },
                                            allocator,
                                        ),
                                        return_type: None,
                                        body: JsBox::new_in(body, allocator),
                                        scope_id: Cell::new(None),
                                        expression: false,
                                        r#async: false,
                                        // TODO: Should we set this to true? All our applications will always be pure
                                        pure: false,
                                        pife: true,
                                    },
                                    allocator,
                                )),
                                type_arguments: None,
                                arguments: JsVec::new_in(allocator),
                                optional: false,
                                // TODO: Should we set this to true? All our applications will always be pure
                                pure: false,
                            },
                            allocator,
                        )),
                    },
                    allocator,
                ))],
                allocator,
            ),
            scope_id: Cell::new(None),
            source_type: SourceType::mjs(),
        }
    }

    fn generate_js_from_expr<'js>(
        expr: &Expr,
        scope: &Scope,
        allocator: &'js JsAllocator,
    ) -> JsExpression<'js> {
        match expr {
            Expr::IntLit(int) => JsExpression::NumericLiteral(JsBox::new_in(
                JsNumericLiteral {
                    span: JsSpan::empty(0),
                    // TODO: This is potentially dangerous
                    value: *int as f64,
                    raw: None,
                    base: JsNumberBase::Decimal,
                },
                allocator,
            )),
            Expr::FunctionCall(function_call_expr) => {
                let Some(function_to_call) = scope.get_func(function_call_expr.name) else {
                    todo!();
                };

                match function_to_call {
                    Func::Add => {
                        if function_call_expr.args.len() != 2 {
                            todo!();
                        }

                        JsExpression::BinaryExpression(JsBox::new_in(
                            JsBinaryExpression {
                                span: JsSpan::empty(0),
                                left: generate_js_from_expr(
                                    function_call_expr.args.first().unwrap(),
                                    scope,
                                    allocator,
                                ),
                                right: generate_js_from_expr(
                                    function_call_expr.args.get(1).unwrap(),
                                    scope,
                                    allocator,
                                ),
                                operator: JsBinaryOperator::Addition,
                            },
                            allocator,
                        ))
                    }
                }
            }
        }
    }

    let program = js_program_boilerplate(
        JsFunctionBody {
            span: JsSpan::empty(0),
            directives: JsVec::new_in(&allocator),
            statements: JsVec::from_array_in(
                [JsStatement::ReturnStatement(JsBox::new_in(
                    JsReturnStatement {
                        span: JsSpan::empty(0),
                        argument: Some(generate_js_from_expr(
                            &function.body.last_expr,
                            &env,
                            &allocator,
                        )),
                    },
                    &allocator,
                ))],
                &allocator,
            ),
        },
        &allocator,
    );

    let generator = oxc_codegen::Codegen::new();
    let output = generator.build(&program);
    output.code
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
        generate_js_from_test_function(ast, Arc::clone(&interner), Scope::new(interner))
    );
}
