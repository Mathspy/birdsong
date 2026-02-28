use std::{borrow::Cow, fmt};

use crate::{
    lex::{InternedString, Token},
    span::Span,
};

#[derive(Debug, PartialEq)]
pub struct IntLitExpr {
    pub value: i64,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub struct StringLitExpr {
    pub value: InternedString,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub struct UnitLitExpr {
    pub span: Span,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct Identifier {
    pub value: InternedString,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub struct FunctionCallExpr {
    pub callee: Expr,
    pub args: Vec<Expr>,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub enum Expr {
    UnitLit(UnitLitExpr),
    IntLit(IntLitExpr),
    StringLit(StringLitExpr),
    Identifier(Identifier),
    FunctionCall(Box<FunctionCallExpr>),
}

impl Expr {
    pub fn span(&self) -> Span {
        match self {
            Expr::UnitLit(unit_lit_expr) => unit_lit_expr.span,
            Expr::IntLit(int_lit_expr) => int_lit_expr.span,
            Expr::StringLit(expr) => expr.span,
            Expr::Identifier(identifier) => identifier.span,
            Expr::FunctionCall(function_call_expr) => function_call_expr.span,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Stmt {
    ExprStmt(Expr),
}

#[derive(Debug, PartialEq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub last_expr: Expr,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub enum Type {
    Unit(Span),
    Ident(Identifier),
}
impl Type {
    fn span(&self) -> Span {
        match self {
            Type::Unit(span) => *span,
            Type::Ident(identifier) => identifier.span,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Effects {
    Total(Span),
    Ident(Vec<Identifier>),
}

#[derive(Debug, PartialEq)]
pub struct FunctionSignature {
    pub args: FunctionArguments,
    pub return_type: Option<Type>,
    pub effects: Option<Effects>,
    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub struct FunctionArgument {
    pub ident: Identifier,
    pub ty: Type,
    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub struct FunctionArguments {
    pub items: Vec<FunctionArgument>,
    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub struct Function {
    pub name: Identifier,
    pub signature: FunctionSignature,
    pub body: Block,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub struct EffectOperation {
    pub name: Identifier,
    pub signature: FunctionSignature,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub struct EffectDefinition {
    pub name: Identifier,
    pub operation: EffectOperation,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub struct Ast {
    pub functions: Vec<Function>,
    pub effects: Vec<EffectDefinition>,

    pub span: Span,
}

#[derive(Clone, Copy, Debug)]
pub enum AstNode {
    // Identifier,
    Expression,
    Type,
    ParameterName,
}

impl AstNode {
    fn str_repr(&self) -> &'static str {
        match self {
            // AstType::Identifier => "identifier",
            AstNode::Expression => "expression",
            AstNode::Type => "type",
            AstNode::ParameterName => "parameter name",
        }
    }
}

#[derive(Debug)]
pub enum ParseError {
    UnexpectedToken {
        found: Token,
        span: Span,
        expected_string: String,
    },
    ExpectedAstType {
        found: Token,
        span: Span,
        expected_string: String,
    },
}

impl ParseError {
    pub fn unexpected_token<T: Into<Cow<'static, [Token]>>>(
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

        ParseError::UnexpectedToken {
            found,
            span,
            expected_string,
        }
    }

    pub fn expected_ast((found, span): (Token, Span), expected: AstNode) -> Self {
        ParseError::ExpectedAstType {
            found,
            span,
            expected_string: format!("expected {}", expected.str_repr()),
        }
    }

    pub fn labels(&self) -> Option<Box<dyn Iterator<Item = miette::LabeledSpan> + '_>> {
        match &self {
            ParseError::UnexpectedToken {
                span,
                expected_string,
                ..
            } => Some(Box::new(std::iter::once(
                miette::LabeledSpan::new_primary_with_span(Some(expected_string.clone()), *span),
            ))),
            ParseError::ExpectedAstType {
                span,
                expected_string,
                ..
            } => Some(Box::new(std::iter::once(
                miette::LabeledSpan::new_primary_with_span(Some(expected_string.clone()), *span),
            ))),
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ParseError::UnexpectedToken {
                found,
                expected_string,
                ..
            } => {
                write!(f, "{expected_string} but found {found}")
            }
            ParseError::ExpectedAstType {
                found,
                expected_string,
                ..
            } => {
                write!(f, "{expected_string} but found {found}")
            }
        }
    }
}

struct EatError {
    found: Token,
    span: Span,
    expected: Token,
}

impl From<EatError> for ParseError {
    fn from(value: EatError) -> Self {
        ParseError::unexpected_token((value.found, value.span), vec![value.expected])
    }
}

type EatResult<T> = Result<T, EatError>;

pub struct Parser {
    tokens: Box<[(Token, Span)]>,
    position: usize,
}

impl Parser {
    pub fn new(tokens: &[(Token, Span)]) -> Self {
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
        self.position >= (self.tokens.len() - 1)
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

    fn resume_from_error(&mut self) -> Result<(), ParseError> {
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

    fn parse_list<F, T>(&mut self, parser: F) -> Result<(Vec<T>, usize), ParseError>
    where
        F: Fn(&mut Parser) -> Result<T, ParseError>,
    {
        let mut ret = Vec::new();

        let end = loop {
            if let (Token::ParenClose, Span { end, .. }) = self.peek() {
                self.skip(1);

                break end;
            }

            let item = parser(self)?;
            ret.push(item);

            match self.next() {
                (Token::Comma, _) => {
                    continue;
                }
                (Token::ParenClose, Span { end, .. }) => {
                    break end;
                }
                (other, span) => {
                    return Err(ParseError::unexpected_token(
                        (other, span),
                        &[Token::Comma, Token::ParenClose],
                    ));
                }
            }
        };

        Ok((ret, end))
    }

    fn parse_expr(&mut self) -> Result<Expr, ParseError> {
        match self.next() {
            (Token::Int(int), span) => Ok(Expr::IntLit(IntLitExpr { value: int, span })),
            (Token::String(string), span) => Ok(Expr::StringLit(StringLitExpr {
                value: string,
                span,
            })),
            (Token::ParenOpen, span @ Span { start, .. }) => match self.next() {
                (Token::ParenClose, Span { end, .. }) => Ok(Expr::UnitLit(UnitLitExpr {
                    span: Span::new(start, end),
                })),
                (other, _) => Err(ParseError::expected_ast((other, span), AstNode::Expression)),
            },
            (Token::Ident(ident), ident_span @ Span { start, .. }) => {
                let mut expr = Expr::Identifier(Identifier {
                    value: ident,
                    span: ident_span,
                });

                loop {
                    // If the first token isn't `(` then the expression is done and we can return
                    //
                    // In the case that there was no `(` then the "callee" is just an identifier expression
                    let (Token::ParenOpen, _) = self.peek() else {
                        return Ok(expr);
                    };
                    self.skip(1);

                    let (args, end) = self.parse_list(Self::parse_expr)?;

                    expr = Expr::FunctionCall(Box::new(FunctionCallExpr {
                        callee: expr,
                        args,
                        span: Span::new(start, end),
                    }));

                    match self.peek() {
                        (Token::BraceClose, _)
                        | (Token::Semi, _)
                        | (Token::Comma, _)
                        | (Token::ParenClose, _) => break,
                        (Token::ParenOpen, _) => continue,
                        _ => todo!("i don't know lol"),
                    }
                }

                Ok(expr)
            }
            (other, span) => Err(ParseError::expected_ast((other, span), AstNode::Expression)),
        }
    }

    fn parse_type(&mut self) -> Result<Type, ParseError> {
        match self.peek_n::<2>() {
            [(Token::Ident(_), _), _] => self
                .eat_identifier()
                .map(|(value, span)| Type::Ident(Identifier { value, span }))
                .map_err(ParseError::from),
            [
                (Token::ParenOpen, Span { start, .. }),
                (Token::ParenClose, Span { end, .. }),
            ] => {
                self.skip(2);

                Ok(Type::Unit(Span::new(start, end)))
            }
            [(token, span), _] => Err(ParseError::expected_ast((token, span), AstNode::Type)),
        }
    }

    fn parse_effects(&mut self) -> Result<Option<Effects>, ParseError> {
        match self.peek() {
            (Token::Eff, _) => {
                self.skip(1);
                let (ident, span) = self.eat_identifier()?;

                let mut effects = vec![Identifier { value: ident, span }];

                while let (Token::Bar, _) = self.peek() {
                    self.skip(1);

                    let (ident, span) = self.eat_identifier()?;

                    effects.push(Identifier { value: ident, span });
                }

                Ok(Some(Effects::Ident(effects)))
            }
            _ => Ok(None),
        }
    }

    fn parse_block(&mut self) -> Result<Block, ParseError> {
        let (_, Span { start, .. }) = self.eat_token_match_type(Token::BraceOpen)?;

        let mut stmts = Vec::new();
        let last_expr = loop {
            let expr = self.parse_expr()?;

            if let (Token::Semi, _) = self.peek() {
                self.skip(1);
                stmts.push(Stmt::ExprStmt(expr));
                continue;
            }

            break expr;
        };

        let (_, Span { end, .. }) = self.eat_token_match_type(Token::BraceClose)?;

        Ok(Block {
            stmts,
            last_expr,
            span: Span::new(start, end),
        })
    }

    /// Parses: (a: int, b: int) -> int
    fn parse_function_signature(&mut self) -> Result<FunctionSignature, ParseError> {
        let (
            _,
            Span {
                start: args_start, ..
            },
        ) = self.eat_token_match_type(Token::ParenOpen)?;

        let (args, args_end) = self.parse_list(|parser| {
            let (ident, ident_span) = match parser.next() {
                (Token::Ident(ident), span) => (ident, span),
                (found, span) => {
                    return Err(ParseError::expected_ast(
                        (found, span),
                        AstNode::ParameterName,
                    ));
                }
            };

            let _ = parser.eat_token_match_type(Token::Colon)?;
            let ty = parser.parse_type()?;

            Ok(FunctionArgument {
                span: Span::new(ident_span.start, ty.span().end),
                ident: Identifier {
                    value: ident,
                    span: ident_span,
                },
                ty,
            })
        })?;

        let (return_type, effects) = match self.peek() {
            (Token::Arrow, _) => {
                self.skip(1);

                let return_type = self.parse_type()?;

                (Some(return_type), self.parse_effects()?)
            }
            (Token::BraceOpen, _) => (None, None),
            (token, span) => {
                return Err(ParseError::unexpected_token(
                    (token, span),
                    &[Token::Arrow, Token::BraceOpen],
                ));
            }
        };

        Ok(FunctionSignature {
            span: Span::new(
                args_start,
                match &return_type {
                    Some(return_type) => return_type.span().end,
                    None => args_end,
                },
            ),

            args: FunctionArguments {
                items: args,
                span: Span::new(args_start, args_end),
            },
            return_type,
            effects,
        })
    }

    fn parse_function(&mut self) -> Result<Function, ParseError> {
        let (_, Span { start, .. }) = self.eat_token_match_type(Token::Fn)?;
        let (name, name_span) = self.eat_identifier()?;
        let signature = self.parse_function_signature()?;
        let body = self.parse_block()?;

        Ok(Function {
            name: Identifier {
                value: name,
                span: name_span,
            },
            signature,
            span: Span::new(start, body.span.end),
            body,
        })
    }

    pub fn parse_effect_definition(&mut self) -> Result<EffectDefinition, ParseError> {
        let (_, Span { start, .. }) = self.eat_token_match_type(Token::Effect)?;
        let (name, name_span) = self.eat_identifier()?;
        let _ = self.eat_token_match_type(Token::BraceOpen)?;
        let (
            _,
            Span {
                start: operation_start,
                ..
            },
        ) = self.eat_token_match_type(Token::Fn)?;
        let (operation, operation_name_span) = self.eat_identifier()?;
        let signature = self.parse_function_signature()?;
        let (
            _,
            Span {
                end: operation_end, ..
            },
        ) = self.eat_token_match_type(Token::Semi)?;
        let (_, Span { end, .. }) = self.eat_token_match_type(Token::BraceClose)?;

        Ok(EffectDefinition {
            name: Identifier {
                value: name,
                span: name_span,
            },
            operation: EffectOperation {
                name: Identifier {
                    value: operation,
                    span: operation_name_span,
                },
                signature,
                span: Span::new(operation_start, operation_end),
            },

            span: Span::new(start, end),
        })
    }

    pub fn parse_program(mut self) -> Result<Ast, Vec<ParseError>> {
        struct Partial {
            functions: Vec<Function>,
            effects: Vec<EffectDefinition>,
        }

        let mut parse_state = Ok(Partial {
            functions: Vec::new(),
            effects: Vec::new(),
        });

        while !self.end_of_output() {
            match &mut parse_state {
                Ok(state) => match self.peek() {
                    (Token::Fn, _) => match self.parse_function() {
                        Ok(function) => state.functions.push(function),
                        Err(error) => {
                            parse_state = Err(vec![error]);
                        }
                    },
                    (Token::Effect, _) => match self.parse_effect_definition() {
                        Ok(effect) => state.effects.push(effect),
                        Err(error) => {
                            parse_state = Err(vec![error]);
                        }
                    },
                    (token, span) => {
                        parse_state = Err(vec![ParseError::unexpected_token(
                            (token, span),
                            &[Token::Fn, Token::Effect],
                        )]);
                    }
                },
                Err(errors) => {
                    let Err(error) = self.resume_from_error() else {
                        break;
                    };

                    errors.push(error);
                }
            };
        }

        parse_state.map(|state| Ast {
            span: Span::new(0, self.tokens.last().expect("program isn't empty").1.end),
            functions: state.functions,
            effects: state.effects,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use lasso::ThreadedRodeo;

    use crate::{
        lex::Token,
        parse::{
            Ast, Block, Expr, Function, FunctionArguments, FunctionCallExpr, FunctionSignature,
            Identifier, IntLitExpr, Parser, Type,
        },
        span::Span,
    };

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
                    signature: FunctionSignature {
                        args: FunctionArguments {
                            items: Vec::new(),
                            span: Span::new(7, 9)
                        },
                        return_type: Some(Type::Ident(Identifier {
                            value: interner.get("int").unwrap(),
                            span: Span::new(13, 16)
                        })),
                        effects: None,
                        span: Span::new(7, 16),
                    },
                    body: Block {
                        stmts: Vec::new(),
                        last_expr: Expr::FunctionCall(Box::new(FunctionCallExpr {
                            callee: Expr::Identifier(Identifier {
                                value: interner.get("add").unwrap(),
                                span: Span::new(23, 26)
                            }),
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
                        })),

                        span: Span::new(17, 34),
                    },

                    span: Span::new(0, 34),
                }],
                effects: Vec::new(),

                span: Span::new(0, 34)
            }
        );
    }
}
