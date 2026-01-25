mod lex;
mod parse;
mod span;

use crate::{
    lex::{InternedString, Lexer},
    parse::{Ast, Expr, Function, Identifier, ParseError, ParseType, Parser},
    span::Span,
};
use std::{borrow::Cow, collections::HashMap, fmt, sync::Arc};

use birdsong_ecma::{
    EcmaArrowFunctionExpression, EcmaAst, EcmaCallExpression, EcmaDeclarationStatement,
    EcmaDeclarationStatementKind, EcmaExpression, EcmaFormalParameters, EcmaIdentifierExpression,
    EcmaNumericLiteral, EcmaReturnStatement, EcmaStatement,
};
use boxcar::Vec as ConcurrentVec;
use lasso::ThreadedRodeo;
use miette::Diagnostic;

#[derive(Debug)]
enum CompileErrorKind {
    Parse(ParseError),
    Type(TypeError),
}

#[derive(Debug)]
pub struct CompileError {
    source: String,
    kind: CompileErrorKind,
}
impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            CompileErrorKind::Parse(parse_error_kind) => parse_error_kind.fmt(f),
            CompileErrorKind::Type(type_error) => type_error.fmt(f),
        }
    }
}
impl std::error::Error for CompileError {}
impl Diagnostic for CompileError {
    fn source_code(&self) -> Option<&dyn miette::SourceCode> {
        Some(&self.source)
    }

    fn labels(&self) -> Option<Box<dyn Iterator<Item = miette::LabeledSpan> + '_>> {
        match &self.kind {
            CompileErrorKind::Parse(parse_error_kind) => parse_error_kind.labels(),
            CompileErrorKind::Type(type_error) => type_error.labels(),
        }
    }
}

/// Currently includes built in functions only
#[derive(Clone, Copy)]
enum Func {
    Add,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FuncSignature {
    arg: Box<Ty>,
    return_type: Box<Ty>,
}

impl Func {
    fn signature(&self) -> FuncSignature {
        match self {
            Func::Add => FuncSignature {
                arg: Box::new(Ty::Int),
                return_type: Box::new(Ty::Fn(FuncSignature {
                    arg: Box::new(Ty::Int),
                    return_type: Box::new(Ty::Int),
                })),
            },
        }
    }
}

/// Currently includes built in types only
#[derive(Clone, Debug, PartialEq, Eq)]
enum Ty {
    Unit,
    Int,
    Fn(FuncSignature),
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Ty::Unit => {
                if f.alternate() {
                    f.write_str("()")
                } else {
                    f.write_str("`()` [unit type]")
                }
            }
            Ty::Int => {
                if f.alternate() {
                    f.write_str("int")
                } else {
                    f.write_str("`int`")
                }
            }
            Ty::Fn(FuncSignature { arg, return_type }) => {
                f.write_str("`fn(")?;
                write!(f, "{:#}", arg)?;
                f.write_str(") -> ")?;
                write!(f, "{:#}`", return_type)?;

                Ok(())
            }
        }
    }
}

#[derive(Clone)]
pub struct Scope {
    functions: Arc<HashMap<InternedString, Func>>,
    types: Arc<HashMap<InternedString, Ty>>,

    visted_builtin_functions: Arc<ConcurrentVec<Func>>,
    interner: Arc<ThreadedRodeo>,
}

#[derive(Debug)]
enum TypeError {
    FunctionReturnTypeMismatch {
        expected: (Ty, Span),
        is_default: bool,
        found: (Ty, Span),
    },
    UnknownFunction {
        unknown: String,
        span: Span,
    },
    ArgumentTypeMismatch {
        call: Span,
        arg: Span,
        expected: Ty,
        found: Ty,
        // TODO: Get the span of the function definition here too maybe
    },
}

impl TypeError {
    fn labels(&self) -> Option<Box<dyn Iterator<Item = miette::LabeledSpan> + '_>> {
        match &self {
            TypeError::FunctionReturnTypeMismatch {
                expected: (expected, expected_span),
                is_default,
                found: (found, found_span),
            } => {
                use fmt::Write;

                let mut return_type_label = format!("expected {}", expected);
                if *is_default {
                    let _ = write!(&mut return_type_label, " because of default return type");
                }

                Some(Box::new(
                    [
                        miette::LabeledSpan::new_primary_with_span(
                            Some(format!("expected {expected}, found {found}")),
                            *found_span,
                        ),
                        miette::LabeledSpan::new_with_span(Some(return_type_label), *expected_span),
                    ]
                    .into_iter(),
                ))
            }
            TypeError::UnknownFunction { span, .. } => Some(Box::new(std::iter::once(
                miette::LabeledSpan::new_primary_with_span(
                    Some("not found in this scope".to_owned()),
                    *span,
                ),
            ))),
            TypeError::ArgumentTypeMismatch {
                call,
                arg,
                expected,
                found,
            } => Some(Box::new(
                [
                    miette::LabeledSpan::new_primary_with_span(
                        Some(format!("expected {expected} but found {found}")),
                        *arg,
                    ),
                    miette::LabeledSpan::new_with_span(
                        Some("arguments to this function are incorrect".to_owned()),
                        *call,
                    ),
                ]
                .into_iter(),
            )),
        }
    }
}

impl fmt::Display for TypeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TypeError::FunctionReturnTypeMismatch { .. }
            | TypeError::ArgumentTypeMismatch { .. } => f.write_str("mismatched types"),
            TypeError::UnknownFunction { unknown, .. } => {
                write!(f, "cannot find function `{unknown}` in this scope")
            }
        }
    }
}

/// To type check an expression we:
/// 1. Typecheck all its subexpression
/// 2. Typecheck it itself
/// 3. Return the final type that we inferred it to be
fn type_check_expr(expr: &Expr, env: &Scope, errors: &ConcurrentVec<TypeError>) -> Option<Ty> {
    match expr {
        Expr::UnitLit(_) => Some(Ty::Unit),
        Expr::IntLit(_) => Some(Ty::Int),
        Expr::Identifier(_) => todo!(),
        Expr::FunctionCall(function_call_expr) => {
            let function_type = match &function_call_expr.callee {
                Expr::UnitLit(_) | Expr::IntLit(_) => todo!(),
                Expr::Identifier(identifier) => {
                    let function_type = env.get_func(identifier.value);

                    let Some(function_type) = function_type else {
                        errors.push(TypeError::UnknownFunction {
                            unknown: env.interner.resolve(&identifier.value).to_owned(),
                            span: function_call_expr.callee.span(),
                        });
                        return None;
                    };

                    Ty::Fn(function_type.signature())
                }
                expr @ Expr::FunctionCall(_) => match type_check_expr(expr, env, errors)? {
                    Ty::Unit => todo!(),
                    Ty::Int => todo!(),
                    ty @ Ty::Fn(_) => ty,
                },
            };

            let mut args_types = function_call_expr
                .args
                .iter()
                .map(|expr| Some((type_check_expr(expr, env, errors)?, expr.span())));

            let mut function_type = function_type;
            let remainder = loop {
                match (function_type, args_types.next()) {
                    (Ty::Fn(func_signature), Some(arg_inferred_type)) => {
                        match arg_inferred_type {
                            Some((actual_type, arg_span)) if *func_signature.arg != actual_type => {
                                errors.push(TypeError::ArgumentTypeMismatch {
                                    call: function_call_expr.callee.span(),
                                    arg: arg_span,
                                    expected: Ty::Int,
                                    found: actual_type,
                                });
                            }
                            Some(_) | None => {
                                // The argument type matches the signature or we couldn't infer the
                                // argument type due to an error, we can keep going without doing
                                // anything
                            }
                        };

                        function_type = *func_signature.return_type;
                    }
                    (ty, None) => break ty,
                    (_, Some(_)) => todo!("too many arguments"),
                }
            };

            Some(remainder)
        }
    }
}

/// To type check a function we:
/// 1. Make sure the type returned from last expression matches the return type in signature
/// 2. Type check all subexpressions inside the function
fn type_check_function(
    function: &Function,
    env: &Scope,
) -> Result<(), Box<ConcurrentVec<TypeError>>> {
    let errors = Box::new(ConcurrentVec::new());

    let ty = type_check_expr(&function.body.last_expr, env, &errors);

    let Some(return_type) = env.get_type(&function.return_type) else {
        todo!();
    };

    let Some(ty) = ty else {
        return Err(errors);
    };

    if ty != return_type {
        errors.push(TypeError::FunctionReturnTypeMismatch {
            expected: (return_type, function.return_type.span()),
            is_default: function.has_default_return_type,
            found: (ty, function.body.last_expr.span()),
        });
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(())
}

impl Scope {
    pub fn new(interner: Arc<ThreadedRodeo>) -> Self {
        Self {
            functions: Arc::new(HashMap::from([(interner.get_or_intern("add"), Func::Add)])),
            types: Arc::new(HashMap::from([(interner.get_or_intern("int"), Ty::Int)])),

            visted_builtin_functions: Arc::new(ConcurrentVec::new()),
            interner,
        }
    }

    fn get_func(&self, name: InternedString) -> Option<Func> {
        self.functions.get(&name).copied()
    }

    fn mark_visited_function(&self, func: &Func) {
        self.visted_builtin_functions.push(*func);
    }

    fn get_type(&self, return_type: &ParseType) -> Option<Ty> {
        match return_type {
            ParseType::Unit(_) => Some(Ty::Unit),
            ParseType::Ident(Identifier { value, .. }) => self.types.get(value).cloned(),
        }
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
            // TODO: Is this the best we can convert the unit type to?
            // Technically null occupies a similar role to the unit type, a type which is inhabited
            // by only one value.
            Expr::UnitLit(_) => EcmaExpression::NullExpression,
            Expr::IntLit(int) => {
                EcmaExpression::NumericLiteral(Box::new(EcmaNumericLiteral::Int(int.value)))
            }
            Expr::Identifier(identifier) => {
                EcmaExpression::IdentifierExpression(Box::new(EcmaIdentifierExpression {
                    id: scope.interner.resolve(&identifier.value).to_owned().into(),
                }))
            }
            Expr::FunctionCall(function_call_expr) => {
                if let Expr::Identifier(identifier) = &function_call_expr.callee {
                    let Some(function_to_call) = scope.get_func(identifier.value) else {
                        unreachable!("TODO why it's unreachable");
                    };

                    scope.mark_visited_function(&function_to_call);
                }

                let expression = generate_ecma_from_expr(&function_call_expr.callee, scope);

                function_call_expr
                    .args
                    .iter()
                    .map(|argument| vec![generate_ecma_from_expr(argument, scope)])
                    .fold(expression, |callee, argument| {
                        EcmaExpression::CallExpression(Box::new(EcmaCallExpression {
                            callee,
                            arguments: argument,
                        }))
                    })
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

pub fn compile_to_ecma(source: &str) -> Result<String, Vec<CompileError>> {
    let interner = Arc::new(ThreadedRodeo::new());
    let lexer = Lexer::new(source, Arc::clone(&interner));
    let tokens = lexer.lex();
    let ast = Parser::new(&tokens).parse_program().map_err(|kind| {
        kind.into_iter()
            .map(|kind| CompileError {
                source: source.to_owned(),
                kind: CompileErrorKind::Parse(kind),
            })
            .collect::<Vec<_>>()
    })?;
    let env = Scope::new(interner);
    ast.functions
        .iter()
        .try_for_each(|function| type_check_function(function, &env))
        .map_err(|errors| {
            errors
                .into_iter()
                .map(|error| CompileError {
                    source: source.to_owned(),
                    kind: CompileErrorKind::Type(error),
                })
                .collect::<Vec<_>>()
        })?;

    Ok(generate_ecma(ast, env))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use lasso::ThreadedRodeo;

    use super::{Lexer, Span};
    use crate::{
        lex::Token,
        parse::{
            Ast, Block, Expr, Function, FunctionCallExpr, Identifier, IntLitExpr, ParseType, Parser,
        },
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

                span: Span::new(0, 34)
            }
        );
    }
}
