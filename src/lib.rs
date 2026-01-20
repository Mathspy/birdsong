use std::{borrow::Cow, collections::HashMap, fmt, sync::Arc};

use birdsong_ecma::{
    EcmaArrowFunctionExpression, EcmaAst, EcmaCallExpression, EcmaDeclarationStatement,
    EcmaDeclarationStatementKind, EcmaExpression, EcmaFormalParameters, EcmaIdentifierExpression,
    EcmaNumericLiteral, EcmaReturnStatement, EcmaStatement,
};
use boxcar::Vec as ConcurrentVec;
use lasso::{Spur, ThreadedRodeo};
use logos::{Logos, SpannedIter};
use miette::Diagnostic;

type InternedString = Spur;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    start: usize,
    end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Span { start, end }
    }

    pub fn out_of_bound() -> Self {
        Span::new(0, 0)
    }
}

impl From<std::ops::Range<usize>> for Span {
    fn from(value: std::ops::Range<usize>) -> Self {
        Self {
            start: value.start,
            end: value.end,
        }
    }
}

impl From<Span> for miette::SourceSpan {
    fn from(value: Span) -> Self {
        Self::new(value.start.into(), value.end - value.start)
    }
}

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

#[derive(Debug, PartialEq)]
pub struct IntLitExpr {
    pub value: i64,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub struct FunctionCallExpr {
    pub name: InternedString,
    pub args: Vec<Expr>,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub enum Expr {
    IntLit(IntLitExpr),
    FunctionCall(FunctionCallExpr),
}

#[derive(Debug, PartialEq)]
pub struct FunctionBody {
    pub last_expr: Expr,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub struct Function {
    pub name: InternedString,
    pub return_type: InternedString,
    pub body: FunctionBody,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub struct Ast {
    pub functions: Vec<Function>,

    pub span: Span,
}

#[derive(Clone, Copy, Debug)]
pub enum AstType {
    Identifier,
    Expression,
}

impl AstType {
    fn str_repr(&self) -> &'static str {
        match self {
            AstType::Identifier => "identifier",
            AstType::Expression => "expression",
        }
    }
}

#[derive(Debug)]
pub enum ParseErrorKind {
    UnexpectedToken {
        found: Token,
        span: Span,
        expected: Cow<'static, [Token]>,
        expected_string: String,
    },
    ExpectedAstType {
        found: Token,
        span: Span,
        expected: AstType,
        expected_string: String,
    },
}

impl ParseErrorKind {
    fn unexpected_token<T: Into<Cow<'static, [Token]>>>(
        (found, span): (Token, Span),
        expected: T,
    ) -> Self {
        use fmt::Write;

        let expected = expected.into();
        let mut expected_string = String::new();

        match expected.len() {
            0 => unreachable!("there should never be no expected tokens in an expected error"),
            1 => {
                let _ = write!(expected_string, "expected {}", expected[0]);
            }
            len => {
                let last = len - 1;
                let _ = write!(expected_string, "expected one of",);
                for (index, token) in expected.iter().enumerate() {
                    let _ = write!(expected_string, "{token}");

                    if index > 0 {
                        let _ = write!(expected_string, ", ");

                        if index == last {
                            let _ = write!(expected_string, "or ");
                        }
                    }
                }
            }
        }

        ParseErrorKind::UnexpectedToken {
            found,
            span,
            expected,
            expected_string,
        }
    }

    fn expected_ast((found, span): (Token, Span), expected: AstType) -> Self {
        ParseErrorKind::ExpectedAstType {
            found,
            span,
            expected,
            expected_string: format!("expected {}", expected.str_repr()),
        }
    }
}

impl fmt::Display for ParseErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseErrorKind::UnexpectedToken {
                found,
                expected_string,
                ..
            } => {
                write!(f, "{expected_string} but found {found}")
            }
            ParseErrorKind::ExpectedAstType {
                found,
                expected_string,
                ..
            } => {
                write!(f, "{expected_string} but found {found}")
            }
        }
    }
}

#[derive(Debug)]
pub struct ParseError {
    source: String,
    kind: ParseErrorKind,
}
impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.kind.fmt(f)
    }
}
impl std::error::Error for ParseError {}
impl Diagnostic for ParseError {
    fn source_code(&self) -> Option<&dyn miette::SourceCode> {
        Some(&self.source)
    }

    fn labels(&self) -> Option<Box<dyn Iterator<Item = miette::LabeledSpan> + '_>> {
        match &self.kind {
            ParseErrorKind::UnexpectedToken {
                span,
                expected_string,
                ..
            } => Some(Box::new(std::iter::once(
                miette::LabeledSpan::new_primary_with_span(Some(expected_string.clone()), *span),
            ))),
            ParseErrorKind::ExpectedAstType {
                span,
                expected_string,
                ..
            } => Some(Box::new(std::iter::once(
                miette::LabeledSpan::new_primary_with_span(Some(expected_string.clone()), *span),
            ))),
        }
    }
}

pub fn parse(tokens: Vec<(Token, Span)>) -> Result<Ast, ParseErrorKind> {
    type ParserResult<'a, T> = Result<(&'a [(Token, Span)], T), ParseErrorKind>;

    struct EatError {
        found: Token,
        span: Span,
        expected: Token,
    }

    impl From<EatError> for ParseErrorKind {
        fn from(value: EatError) -> Self {
            ParseErrorKind::unexpected_token((value.found, value.span), vec![value.expected])
        }
    }

    type EatResult<'a, T> = Result<(&'a [(Token, Span)], T), EatError>;

    fn eat_token_match_type(
        tokens: &'_ [(Token, Span)],
        token_type: Token,
    ) -> EatResult<'_, (&'_ Token, &'_ Span)> {
        match tokens.split_first() {
            Some(((token, span), new_tokens))
                if std::mem::discriminant(token) == std::mem::discriminant(&token_type) =>
            {
                Ok((new_tokens, (token, span)))
            }
            Some(((token, span), _)) => Err(EatError {
                found: *token,
                span: *span,
                expected: token_type,
            }),
            None => Err(EatError {
                found: Token::Eof,
                span: Span::out_of_bound(),
                expected: token_type,
            }),
        }
    }

    fn eat_identifier(tokens: &'_ [(Token, Span)]) -> EatResult<'_, InternedString> {
        match tokens.split_first() {
            Some(((Token::Ident(ident), _), new_tokens)) => Ok((new_tokens, *ident)),
            Some(((token, span), _)) => Err(EatError {
                found: *token,
                span: *span,
                expected: Token::Ident(InternedString::default()),
            }),
            None => Err(EatError {
                found: Token::Eof,
                span: Span::out_of_bound(),
                expected: Token::Ident(InternedString::default()),
            }),
        }
    }

    fn parse_expr(tokens: &[(Token, Span)]) -> ParserResult<'_, Expr> {
        match tokens.split_first() {
            Some(((Token::Int(int), span), tokens)) => Ok((
                tokens,
                Expr::IntLit(IntLitExpr {
                    value: *int,
                    span: *span,
                }),
            )),
            Some(((Token::Ident(ident), Span { start, .. }), tokens)) => {
                let (tokens, _) = match eat_token_match_type(tokens, Token::ParenOpen) {
                    Ok(output) => output,
                    Err(EatError { found, span, .. }) => {
                        return Err(ParseErrorKind::expected_ast(
                            (found, span),
                            AstType::Identifier,
                        ));
                    }
                };

                let mut args = Vec::new();
                let mut tokens = tokens;

                let end = loop {
                    if let Some((&(Token::ParenClose, Span { end, .. }), new_tokens)) =
                        tokens.split_first()
                    {
                        tokens = new_tokens;
                        break end;
                    }

                    let (new_tokens, arg) = parse_expr(tokens)?;
                    args.push(arg);

                    match new_tokens.split_first() {
                        Some(((Token::Comma, _), new_tokens)) => {
                            tokens = new_tokens;
                            continue;
                        }
                        Some(((Token::ParenClose, Span { end, .. }), new_tokens)) => {
                            tokens = new_tokens;
                            break *end;
                        }
                        Some(((other, span), _)) => {
                            return Err(ParseErrorKind::unexpected_token(
                                (*other, *span),
                                &[Token::Comma, Token::ParenClose],
                            ));
                        }
                        None => {
                            return Err(ParseErrorKind::unexpected_token(
                                (Token::Eof, Span::out_of_bound()),
                                &[Token::Comma, Token::ParenClose],
                            ));
                        }
                    }
                };

                Ok((
                    tokens,
                    Expr::FunctionCall(FunctionCallExpr {
                        name: *ident,
                        args,
                        span: Span::new(*start, end),
                    }),
                ))
            }
            Some(((other, span), _)) => Err(ParseErrorKind::expected_ast(
                (*other, *span),
                AstType::Expression,
            )),
            None => Err(ParseErrorKind::expected_ast(
                (Token::Eof, Span::out_of_bound()),
                AstType::Expression,
            )),
        }
    }

    fn parse_function(tokens: &[(Token, Span)]) -> ParserResult<'_, Function> {
        let (
            tokens,
            (
                _,
                Span {
                    start: function_start,
                    ..
                },
            ),
        ) = eat_token_match_type(tokens, Token::Fn)?;
        let (tokens, name) = eat_identifier(tokens)?;
        let (tokens, _) = eat_token_match_type(tokens, Token::ParenOpen)?;
        let (tokens, _) = eat_token_match_type(tokens, Token::ParenClose)?;

        let (tokens, _) = eat_token_match_type(tokens, Token::Arrow)?;
        let (tokens, return_type) = eat_identifier(tokens)?;

        let (
            tokens,
            (
                _,
                Span {
                    start: body_start, ..
                },
            ),
        ) = eat_token_match_type(tokens, Token::BraceOpen)?;
        let (tokens, last_expr) = parse_expr(tokens)?;
        let (tokens, (_, Span { end, .. })) = eat_token_match_type(tokens, Token::BraceClose)?;

        Ok((
            tokens,
            Function {
                name,
                return_type,
                body: FunctionBody {
                    last_expr,
                    span: Span::new(*body_start, *end),
                },
                span: Span::new(*function_start, *end),
            },
        ))
    }

    let (_, function) = parse_function(tokens.as_slice())?;

    Ok(Ast {
        span: function.span,
        functions: vec![function],
    })
}

/// Currently includes built in functions only
#[derive(Clone, Copy)]
enum Func {
    Add,
}

/// Currently includes built in types only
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
                EcmaExpression::NumericLiteral(Box::new(EcmaNumericLiteral::Int(int.value)))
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

pub fn compile_to_ecma(source: &str) -> miette::Result<String> {
    let interner = Arc::new(ThreadedRodeo::new());
    let lexer = Lexer::new(source, Arc::clone(&interner));
    let tokens = lexer.lex();
    let ast = parse(tokens).map_err(|kind| ParseError {
        source: source.to_owned(),
        kind,
    })?;

    Ok(generate_ecma(ast, Scope::new(interner)))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use lasso::ThreadedRodeo;

    use super::{
        Ast, Expr, Function, FunctionBody, FunctionCallExpr, IntLitExpr, Lexer, Span, Token, parse,
    };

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

    #[test]
    fn parsing_genesis() {
        let interner = Arc::new(ThreadedRodeo::new());

        let tokens = vec![
            (Token::Fn, Span::new(0, 2)),
            (
                Token::Ident(interner.get_or_intern("test")),
                Span::new(3, 7),
            ),
            (Token::ParenOpen, Span::new(7, 8)),
            (Token::ParenClose, Span::new(8, 9)),
            (Token::Arrow, Span::new(10, 12)),
            (
                Token::Ident(interner.get_or_intern("int")),
                Span::new(13, 16),
            ),
            (Token::BraceOpen, Span::new(17, 18)),
            (
                Token::Ident(interner.get_or_intern("add")),
                Span::new(23, 26),
            ),
            (Token::ParenOpen, Span::new(26, 27)),
            (Token::Int(4), Span::new(27, 28)),
            (Token::Comma, Span::new(28, 29)),
            (Token::Int(5), Span::new(30, 31)),
            (Token::ParenClose, Span::new(31, 32)),
            (Token::BraceClose, Span::new(33, 34)),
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
                            args: vec![
                                Expr::IntLit(IntLitExpr {
                                    value: 4,
                                    span: Span::new(27, 28)
                                }),
                                Expr::IntLit(IntLitExpr {
                                    value: 5,
                                    span: Span::new(30, 31)
                                })
                            ],

                            span: Span::new(23, 32),
                        }),

                        span: Span::new(17, 34),
                    },

                    span: Span::new(0, 34),
                }],

                span: Span::new(0, 34)
            }
        );
    }
}
