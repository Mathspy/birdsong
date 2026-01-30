use std::{fmt, sync::Arc};

use boxcar::Vec as ConcurrentVec;
use lasso::ThreadedRodeo;

use crate::{
    hir::{
        Block, EffectKind, Expr, FuncSignature, Function, FunctionArgument, FunctionArguments,
        FunctionCallExpr, FunctionSignature, HirType, Lowered, Reference, Stmt, Ty, TyKind, Typed,
    },
    span::Span,
};

impl fmt::Display for TyKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TyKind::Unit => {
                if f.alternate() {
                    f.write_str("()")
                } else {
                    f.write_str("`()` [unit type]")
                }
            }
            TyKind::Int => {
                if f.alternate() {
                    f.write_str("int")
                } else {
                    f.write_str("`int`")
                }
            }
            TyKind::Fn(FuncSignature {
                arg,
                return_type,
                effect,
            }) => {
                f.write_str("`fn(")?;
                write!(f, "{:#}", arg.kind)?;
                f.write_str(") -> ")?;
                write!(f, "{:#}`", return_type.kind)?;

                if !effect.is_total() {
                    todo!()
                }

                Ok(())
            }
            _ => todo!(),
        }
    }
}

#[derive(Debug)]
pub enum TypeError {
    FunctionReturnTypeMismatch {
        expected: (Ty, Span),
        is_default: bool,
        found: (Ty, Span),
    },
    UnknownFunction {
        unknown: Reference<Lowered>,
    },
    UnknownType {
        unknown: HirType<Lowered>,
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
    pub fn display(&self, interner: Arc<ThreadedRodeo>) -> TypeErrorDisplay<'_> {
        TypeErrorDisplay {
            error: self,
            interner,
        }
    }

    pub fn labels(&self) -> Option<Box<dyn Iterator<Item = miette::LabeledSpan> + '_>> {
        match &self {
            TypeError::FunctionReturnTypeMismatch {
                expected: (expected, expected_span),
                is_default,
                found: (found, found_span),
            } => {
                use fmt::Write;

                let mut return_type_label = format!("expected {}", expected.kind);
                if *is_default {
                    let _ = write!(&mut return_type_label, " because of default return type");
                }

                Some(Box::new(
                    [
                        miette::LabeledSpan::new_primary_with_span(
                            Some(format!(
                                "expected {expected}, found {found}",
                                expected = expected.kind,
                                found = found.kind
                            )),
                            *found_span,
                        ),
                        miette::LabeledSpan::new_with_span(Some(return_type_label), *expected_span),
                    ]
                    .into_iter(),
                ))
            }
            TypeError::UnknownFunction { unknown } => Some(Box::new(std::iter::once(
                miette::LabeledSpan::new_primary_with_span(
                    Some("not found in this scope".to_owned()),
                    unknown.identifier.span,
                ),
            ))),
            TypeError::UnknownType { unknown } => Some(Box::new(std::iter::once(
                miette::LabeledSpan::new_primary_with_span(
                    Some("not found in this scope".to_owned()),
                    unknown.span,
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
                        Some(format!(
                            "expected {expected} but found {found}",
                            expected = expected.kind,
                            found = found.kind
                        )),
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

pub struct TypeErrorDisplay<'a> {
    error: &'a TypeError,
    interner: Arc<ThreadedRodeo>,
}

impl<'a> fmt::Display for TypeErrorDisplay<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.error {
            TypeError::FunctionReturnTypeMismatch { .. }
            | TypeError::ArgumentTypeMismatch { .. } => f.write_str("mismatched types"),
            TypeError::UnknownFunction { unknown, .. } => {
                write!(
                    f,
                    "cannot find function `{unknown}` in this scope",
                    unknown = self.interner.resolve(&unknown.identifier.value)
                )
            }
            TypeError::UnknownType { unknown, .. } => {
                let unknown = match unknown.identifier_or_builtin {
                    Ok(interned_string) => self.interner.resolve(&interned_string),
                    Err(builtin) => builtin,
                };
                write!(f, "cannot find type `{unknown}` in this scope")
            }
        }
    }
}

/// To type check an expression we:
/// 1. Typecheck all its subexpression
/// 2. Typecheck it itself
/// 3. Return the final type that we inferred it to be
fn type_check_expr(
    expr: Expr<Lowered>,
    types: &[Ty],
    errors: &ConcurrentVec<TypeError>,
) -> Result<Expr<Typed>, ()> {
    match expr {
        Expr::UnitLit(unit_lit_expr) => Ok(Expr::UnitLit(unit_lit_expr)),
        Expr::IntLit(int_lit_expr) => Ok(Expr::IntLit(int_lit_expr)),
        Expr::Reference(reference) => match reference.info {
            Some(info) => {
                let type_info = info.as_type_info()?;

                Ok(Expr::Reference(Reference {
                    ty: types[type_info.0].clone(),
                    info,
                    identifier: reference.identifier,
                }))
            }
            None => Err(()),
        },
        Expr::FunctionCall(function_call_expr) => {
            let callee = match function_call_expr.callee {
                Expr::UnitLit(_) | Expr::IntLit(_) => todo!(),
                Expr::Reference(reference) => {
                    let Some(info) = reference.info else {
                        errors.push(TypeError::UnknownFunction {
                            unknown: reference.clone(),
                        });
                        return Err(());
                    };

                    let ty = types[info.as_type_info()?.0].clone();

                    Expr::Reference(Reference {
                        info,
                        ty,
                        identifier: reference.identifier,
                    })
                }
                expr @ Expr::FunctionCall(_) => type_check_expr(expr, types, errors)?,
            };

            let mut args_types = function_call_expr
                .args
                .into_iter()
                .map(|expr| type_check_expr(expr, types, errors));

            let mut has_errors = false;
            let mut args = Vec::new();
            let mut function_type = callee.ty();
            let remainder = loop {
                let span = function_type.span;
                match (function_type.kind, args_types.next()) {
                    (TyKind::Fn(func_signature), Some(arg_inferred_type))
                    | (TyKind::EffOp(func_signature), Some(arg_inferred_type)) => {
                        match arg_inferred_type {
                            Ok(arg) => {
                                let actual_type = arg.ty();
                                let arg_span = arg.span();

                                args.push(arg);

                                // The argument's type didn't match the function signature's type we
                                // will mark this expression as containing an error but keep going
                                if *func_signature.arg != actual_type {
                                    has_errors = true;

                                    errors.push(TypeError::ArgumentTypeMismatch {
                                        call: callee.span(),
                                        arg: arg_span,
                                        expected: Ty {
                                            kind: TyKind::Int,
                                            span: Span::builtin(),
                                        },
                                        found: actual_type,
                                    });
                                }
                            }
                            Err(()) => {
                                // We couldn't infer the argument type due to an error, we keep
                                // going but mark the expression as containing and let the rest of
                                // the errors accumlate
                                has_errors = true;
                            }
                        };

                        function_type = *func_signature.return_type;
                    }
                    (kind, None) => break Ty { kind, span },
                    (_, Some(_)) => todo!("too many arguments"),
                }
            };

            if has_errors {
                return Err(());
            }

            Ok(Expr::FunctionCall(Box::new(FunctionCallExpr {
                callee,
                args,
                ty: remainder,
                span: function_call_expr.span,
            })))
        }
    }
}

/// To type check a function we:
/// 1. Every part of the signature refers to a type we can find
fn type_check_function_signature(
    signature: FunctionSignature<Lowered>,
    errors: &ConcurrentVec<TypeError>,
) -> Result<FunctionSignature<Typed>, ()> {
    let mut has_errors = false;

    let args = signature
        .args
        .items
        .into_iter()
        .filter_map(|arg| match arg.ty.info {
            Some(info) => Some(FunctionArgument::<Typed> {
                identifier: arg.identifier,
                ty: HirType {
                    info,
                    span: arg.ty.span,
                    identifier_or_builtin: arg.ty.identifier_or_builtin,
                },
                span: arg.span,
            }),
            None => {
                has_errors = true;

                errors.push(TypeError::UnknownType { unknown: arg.ty });
                None
            }
        })
        .collect::<Vec<_>>();

    let return_type = match signature.return_type.info {
        Some(return_type) => return_type,
        None => {
            errors.push(TypeError::UnknownType {
                unknown: signature.return_type,
            });
            return Err(());
        }
    };

    let effect = match signature.effect {
        EffectKind::Total(span) => EffectKind::Total(span),
        EffectKind::NonTotal(effect) => match effect {
            Ok(effect) => EffectKind::NonTotal(effect),
            Err(_) => todo!(),
        },
    };

    if has_errors {
        return Err(());
    }

    Ok(FunctionSignature {
        args: FunctionArguments {
            items: args,
            span: signature.args.span,
        },
        return_type: HirType {
            info: return_type,
            span: signature.return_type.span,
            identifier_or_builtin: signature.return_type.identifier_or_builtin,
        },
        effect,
        span: signature.span,
        has_default_return_type: signature.has_default_return_type,
    })
}

/// To type check a function we:
/// 1. Every part of the signature refers to a type we can find
/// 2. Make sure the type returned from last expression matches the return type in signature
/// 3. Type check all subexpressions inside the function
pub fn type_check_function(
    function: Function<Lowered>,
    types: &[Ty],
) -> Result<Function<Typed>, Box<ConcurrentVec<TypeError>>> {
    let errors = Box::new(ConcurrentVec::new());

    // TODO: Do we have to abort early here?
    let Ok(signature) = type_check_function_signature(function.signature, &errors) else {
        return Err(errors);
    };

    let stmts_result = function
        .body
        .stmts
        .into_iter()
        .map(|stmt| match stmt {
            Stmt::ExprStmt(expr) => {
                Ok::<_, ()>(Stmt::ExprStmt(type_check_expr(expr, types, &errors)?))
            }
        })
        .collect::<Result<Vec<Stmt<Typed>>, _>>();

    let last_expr = type_check_expr(function.body.last_expr, types, &errors);

    let return_type = &types[signature.return_type.info.0];

    let Ok(last_expr) = last_expr else {
        return Err(errors);
    };

    let last_expr_type = last_expr.ty();

    if last_expr_type != *return_type {
        errors.push(TypeError::FunctionReturnTypeMismatch {
            expected: (return_type.clone(), signature.return_type.span),
            is_default: signature.has_default_return_type,
            found: (last_expr_type, last_expr.span()),
        });
    }

    if !errors.is_empty() {
        return Err(errors);
    }
    let stmts = match stmts_result {
        Ok(stmts) => stmts,
        Err(_) => return Err(errors),
    };

    Ok(Function {
        name: function.name,
        signature,
        body: Block {
            stmts,
            last_expr,
            span: function.body.span,
        },
        span: function.span,
    })
}
