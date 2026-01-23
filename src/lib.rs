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

impl std::ops::Add<usize> for Span {
    type Output = Span;

    fn add(self, rhs: usize) -> Self::Output {
        Span::new(self.start + rhs, self.end + rhs)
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
pub struct Identifier {
    value: InternedString,

    span: Span,
}

#[derive(Debug, PartialEq)]
pub struct FunctionCallExpr {
    pub name: Identifier,
    pub args: Vec<Expr>,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub enum Expr {
    IntLit(IntLitExpr),
    FunctionCall(FunctionCallExpr),
}

#[derive(Debug, PartialEq)]
pub struct Block {
    pub last_expr: Expr,

    pub span: Span,
}

// TODO: This is a TERRIBLE name lol. I can't think of anything better right now
#[derive(Debug, PartialEq)]
pub enum ParseType {
    Unit(Span),
    Ident(Identifier),
}

#[derive(Debug, PartialEq)]
pub struct Function {
    pub name: Identifier,
    pub return_type: ParseType,
    pub has_default_return_type: bool,
    pub body: Block,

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
    Type,
}

impl AstType {
    fn str_repr(&self) -> &'static str {
        match self {
            AstType::Identifier => "identifier",
            AstType::Expression => "expression",
            AstType::Type => "type",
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
                    let _ = write!(expected_string, " {token}");

                    if index < last {
                        let _ = write!(expected_string, ", ");

                        if index == last - 1 {
                            let _ = write!(expected_string, "or");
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

type EatResult<T> = Result<T, EatError>;

pub struct Parser {
    tokens: Box<[(Token, Span)]>,
    position: usize,
}

impl Parser {
    fn new(tokens: &[(Token, Span)]) -> Self {
        Self {
            tokens: Box::from(tokens),
            position: 0,
        }
    }

    #[must_use = "use .skip if the tokens aren't needed"]
    fn next(&mut self) -> (Token, Span) {
        match self.peek() {
            (token @ Token::Eof, span) => (token, span),
            (token, span) => {
                self.position += 1;
                (token, span)
            }
        }
    }

    fn skip(&mut self, count: usize) {
        self.position += count;
    }

    #[must_use = "use .skip if the tokens aren't needed"]
    fn peek(&self) -> (Token, Span) {
        self.peek_n::<1>()[0]
    }

    #[must_use = "use .skip if the tokens aren't needed"]
    fn peek_n<const N: usize>(&self) -> [(Token, Span); N] {
        let mut count = 0;
        [(); N].map(|_| {
            let peeked = self
                .tokens
                .get(self.position + count)
                .map(|(token, span)| (*token, *span))
                .unwrap_or((Token::Eof, Span::out_of_bound()));

            count += 1;

            peeked
        })
    }

    fn end_of_output(&self) -> bool {
        self.position == (self.tokens.len() - 1)
    }

    fn eat_token_match_type(&mut self, token_type: Token) -> EatResult<(Token, Span)> {
        match self.next() {
            (token, span)
                if std::mem::discriminant(&token) == std::mem::discriminant(&token_type) =>
            {
                Ok((token, span))
            }
            (token, span) => Err(EatError {
                found: token,
                span,
                expected: token_type,
            }),
        }
    }

    fn eat_identifier(&mut self) -> EatResult<(InternedString, Span)> {
        match self.next() {
            (Token::Ident(ident), span) => Ok((ident, span)),
            (token, span) => Err(EatError {
                found: token,
                span,
                expected: Token::Ident(InternedString::default()),
            }),
        }
    }

    fn resume_from_error(&mut self) -> Result<(), ParseErrorKind> {
        loop {
            match self.peek() {
                (Token::BraceOpen, _) => {
                    self.parse_block()?;
                    return Ok(());
                }
                (Token::Eof, _) => {
                    return Ok(());
                }
                _ => {
                    self.skip(1);
                    continue;
                }
            }
        }
    }

    fn parse_expr(&mut self) -> Result<Expr, ParseErrorKind> {
        match self.next() {
            (Token::Int(int), span) => Ok(Expr::IntLit(IntLitExpr { value: int, span })),
            (Token::Ident(ident), ident_span @ Span { start, .. }) => {
                match self.eat_token_match_type(Token::ParenOpen) {
                    Ok(_) => {}
                    Err(EatError { found, span, .. }) => {
                        return Err(ParseErrorKind::expected_ast(
                            (found, span),
                            AstType::Identifier,
                        ));
                    }
                };

                let mut args = Vec::new();

                let end = loop {
                    if let (Token::ParenClose, Span { end, .. }) = self.peek() {
                        self.skip(1);

                        break end;
                    }

                    let arg = self.parse_expr()?;
                    args.push(arg);

                    match self.next() {
                        (Token::Comma, _) => {
                            continue;
                        }
                        (Token::ParenClose, Span { end, .. }) => {
                            break end;
                        }
                        (other, span) => {
                            return Err(ParseErrorKind::unexpected_token(
                                (other, span),
                                &[Token::Comma, Token::ParenClose],
                            ));
                        }
                    }
                };

                Ok(Expr::FunctionCall(FunctionCallExpr {
                    name: Identifier {
                        value: ident,
                        span: ident_span,
                    },
                    args,
                    span: Span::new(start, end),
                }))
            }
            (other, span) => Err(ParseErrorKind::expected_ast(
                (other, span),
                AstType::Expression,
            )),
        }
    }

    fn parse_block(&mut self) -> Result<Block, ParseErrorKind> {
        let (_, Span { start, .. }) = self.eat_token_match_type(Token::BraceOpen)?;
        let last_expr = self.parse_expr()?;
        let (_, Span { end, .. }) = self.eat_token_match_type(Token::BraceClose)?;

        Ok(Block {
            last_expr,
            span: Span::new(start, end),
        })
    }

    fn parse_function(&mut self) -> Result<Function, ParseErrorKind> {
        let (_, Span { start, .. }) = self.eat_token_match_type(Token::Fn)?;
        let (name, name_span) = self.eat_identifier()?;
        let _ = self.eat_token_match_type(Token::ParenOpen)?;
        let (_, paren_close_span) = self.eat_token_match_type(Token::ParenClose)?;

        let (return_type, has_default_return_type) = match self.peek() {
            (Token::Arrow, _) => {
                let _ = self.eat_token_match_type(Token::Arrow)?;

                match self.peek_n::<2>() {
                    [(Token::Ident(_), _), _] => {
                        self.eat_identifier().map(|(value, span)| {
                            (ParseType::Ident(Identifier { value, span }), false)
                        })
                    }?,
                    [
                        (Token::ParenOpen, Span { start, .. }),
                        (Token::ParenClose, Span { end, .. }),
                    ] => {
                        self.skip(2);

                        (ParseType::Unit(Span::new(start, end)), false)
                    }
                    [(token, span), _] => {
                        return Err(ParseErrorKind::expected_ast((token, span), AstType::Type));
                    }
                }
            }
            (Token::BraceOpen, _) => (ParseType::Unit(paren_close_span + 1), true),
            (token, span) => {
                return Err(ParseErrorKind::unexpected_token(
                    (token, span),
                    &[Token::Arrow, Token::BraceOpen],
                ));
            }
        };

        let body = self.parse_block()?;

        Ok(Function {
            name: Identifier {
                value: name,
                span: name_span,
            },
            return_type,
            has_default_return_type,
            span: Span::new(start, body.span.end),
            body,
        })
    }

    pub fn parse_program(mut self) -> Result<Ast, Vec<ParseErrorKind>> {
        let function = match self.parse_function() {
            Ok(function) => function,
            Err(first_error) => {
                let mut errors = vec![first_error];
                while !self.end_of_output() {
                    let Err(error) = self.resume_from_error() else {
                        break;
                    };

                    errors.push(error);
                }

                return Err(errors);
            }
        };

        Ok(Ast {
            span: function.span,
            functions: vec![function],
        })
    }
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
            name: Cow::Owned(scope.interner.resolve(&function.name.value).to_owned()),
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
                let Some(function_to_call) = scope.get_func(function_call_expr.name.value) else {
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

pub fn compile_to_ecma(source: &str) -> Result<String, Vec<ParseError>> {
    let interner = Arc::new(ThreadedRodeo::new());
    let lexer = Lexer::new(source, Arc::clone(&interner));
    let tokens = lexer.lex();
    let ast = Parser::new(&tokens).parse_program().map_err(|kind| {
        kind.into_iter()
            .map(|kind| ParseError {
                source: source.to_owned(),
                kind,
            })
            .collect::<Vec<_>>()
    })?;

    Ok(generate_ecma(ast, Scope::new(interner)))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use lasso::ThreadedRodeo;

    use super::{
        Ast, Block, Expr, Function, FunctionCallExpr, Identifier, IntLitExpr, Lexer, ParseType,
        Parser, Span, Token,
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

        let ast = Parser::new(&tokens).parse_program().unwrap();

        assert_eq!(
            ast,
            Ast {
                functions: vec![Function {
                    name: Identifier {
                        value: interner.get("test").unwrap(),
                        span: Span::new(3, 7),
                    },
                    return_type: ParseType::Ident(Identifier {
                        value: interner.get("int").unwrap(),
                        span: Span::new(13, 16)
                    }),
                    has_default_return_type: false,
                    body: Block {
                        last_expr: Expr::FunctionCall(FunctionCallExpr {
                            name: Identifier {
                                value: interner.get("add").unwrap(),
                                span: Span::new(23, 26)
                            },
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
