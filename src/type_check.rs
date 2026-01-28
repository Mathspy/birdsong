use std::{fmt, sync::Arc};

use boxcar::Vec as ConcurrentVec;
use lasso::ThreadedRodeo;

use crate::{
    hir::{Block, Expr, Function, FunctionCallExpr, Lowered, Reference, Typed},
    span::Span,
    ty::{FuncSignature, Ty},
};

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

#[derive(Debug)]
pub enum TypeError {
    FunctionReturnTypeMismatch {
        expected: (Ty, Span),
        is_default: bool,
        found: (Ty, Span),
    },
    UnknownFunction {
        unknown: Reference<Lowered>,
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
        }
    }
}

/// To type check an expression we:
/// 1. Typecheck all its subexpression
/// 2. Typecheck it itself
/// 3. Return the final type that we inferred it to be
fn type_check_expr(
    expr: Expr<Lowered>,
    errors: &ConcurrentVec<TypeError>,
) -> Result<Expr<Typed>, ()> {
    match expr {
        Expr::UnitLit(unit_lit_expr) => Ok(Expr::UnitLit(unit_lit_expr)),
        Expr::IntLit(int_lit_expr) => Ok(Expr::IntLit(int_lit_expr)),
        Expr::Reference(reference) => match reference.definition {
            Some(definition) => {
                let type_definition = definition.as_type_definition()?;

                Ok(Expr::Reference(Reference {
                    ty: type_definition.value.clone(),
                    definition,
                    identifier: reference.identifier,
                }))
            }
            None => todo!(),
        },
        Expr::FunctionCall(function_call_expr) => {
            let callee_span = function_call_expr.callee.span();

            let callee = match function_call_expr.callee {
                Expr::UnitLit(_) | Expr::IntLit(_) => todo!(),
                Expr::Reference(reference) => {
                    let Some(definition) = reference.definition else {
                        errors.push(TypeError::UnknownFunction {
                            unknown: reference.clone(),
                            span: callee_span,
                        });
                        return Err(());
                    };

                    let ty = definition.as_type_definition()?.value.clone();

                    Expr::Reference(Reference {
                        definition,
                        ty,
                        identifier: reference.identifier,
                    })
                }
                expr @ Expr::FunctionCall(_) => type_check_expr(expr, errors)?,
            };

            let mut args_types = function_call_expr
                .args
                .into_iter()
                .map(|expr| type_check_expr(expr, errors));

            let mut error = false;
            let mut args = Vec::new();
            let mut function_type = callee.ty();
            let remainder = loop {
                match (function_type, args_types.next()) {
                    (Ty::Fn(func_signature), Some(arg_inferred_type)) => {
                        match arg_inferred_type {
                            Ok(arg) => {
                                let actual_type = arg.ty();
                                let arg_span = arg.span();

                                args.push(arg);

                                // The argument's type didn't match the function signature's type we
                                // will mark this expression as containing an error but keep going
                                if *func_signature.arg != actual_type {
                                    error = true;

                                    errors.push(TypeError::ArgumentTypeMismatch {
                                        call: callee.span(),
                                        arg: arg_span,
                                        expected: Ty::Int,
                                        found: actual_type,
                                    });
                                }
                            }
                            Err(()) => {
                                // We couldn't infer the argument type due to an error, we keep
                                // going but mark the expression as containing and let the rest of
                                // the errors accumlate
                                error = true;
                            }
                        };

                        function_type = *func_signature.return_type;
                    }
                    (ty, None) => break ty,
                    (_, Some(_)) => todo!("too many arguments"),
                }
            };

            if error {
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
/// 1. Make sure the type returned from last expression matches the return type in signature
/// 2. Type check all subexpressions inside the function
pub fn type_check_function(
    function: Function<Lowered>,
) -> Result<Function<Typed>, Box<ConcurrentVec<TypeError>>> {
    let errors = Box::new(ConcurrentVec::new());

    let last_expr = type_check_expr(function.body.last_expr, &errors);

    let Some(return_type) = function
        .signature
        .return_type
        .definition
        .as_ref()
        .map(|def| &def.value)
    else {
        todo!();
    };

    let Ok(last_expr) = last_expr else {
        return Err(errors);
    };

    let last_expr_type = last_expr.ty();

    if last_expr_type != *return_type {
        errors.push(TypeError::FunctionReturnTypeMismatch {
            expected: (return_type.clone(), function.signature.return_type.span),
            is_default: function.signature.has_default_return_type,
            found: (last_expr_type, last_expr.span()),
        });
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(Function {
        name: function.name,
        signature: function.signature,
        body: Block {
            last_expr,
            span: function.body.span,
        },
        span: function.span,
    })
}
