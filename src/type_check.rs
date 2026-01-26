use std::{fmt, sync::Arc};

use boxcar::Vec as ConcurrentVec;
use lasso::ThreadedRodeo;

use crate::{
    hir::{HirExpr, HirFunction, HirReference, HirReferenceDefinition, Lowered},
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
        unknown: HirReference<Lowered>,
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
fn type_check_expr(expr: &HirExpr<Lowered>, errors: &ConcurrentVec<TypeError>) -> Option<Ty> {
    match expr {
        HirExpr::UnitLit(_) => Some(Ty::Unit),
        HirExpr::IntLit(_) => Some(Ty::Int),
        HirExpr::Reference(_) => todo!(),
        HirExpr::FunctionCall(function_call_expr) => {
            let function_type = match &function_call_expr.callee {
                HirExpr::UnitLit(_) | HirExpr::IntLit(_) => todo!(),
                HirExpr::Reference(reference) => {
                    let function_type =
                        reference
                            .definition
                            .as_deref()
                            .map(|definition| match definition {
                                HirReferenceDefinition::FunctionDefinition(hir_type_definition) => {
                                    hir_type_definition.value.clone()
                                }
                            });

                    let Some(function_type) = function_type else {
                        errors.push(TypeError::UnknownFunction {
                            unknown: reference.clone(),
                            span: function_call_expr.callee.span(),
                        });
                        return None;
                    };

                    function_type
                }
                expr @ HirExpr::FunctionCall(_) => match type_check_expr(expr, errors)? {
                    Ty::Unit => todo!(),
                    Ty::Int => todo!(),
                    ty @ Ty::Fn(_) => ty,
                },
            };

            let mut args_types = function_call_expr
                .args
                .iter()
                .map(|expr| Some((type_check_expr(expr, errors)?, expr.span())));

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
pub fn type_check_function(
    function: &HirFunction<Lowered>,
) -> Result<(), Box<ConcurrentVec<TypeError>>> {
    let errors = Box::new(ConcurrentVec::new());

    let ty = type_check_expr(&function.body.last_expr, &errors);

    let Some(return_type) = function
        .return_type
        .definition
        .as_ref()
        .map(|def| &def.value)
    else {
        todo!();
    };

    let Some(ty) = ty else {
        return Err(errors);
    };

    if ty != *return_type {
        errors.push(TypeError::FunctionReturnTypeMismatch {
            expected: (return_type.clone(), function.return_type.span),
            is_default: function.has_default_return_type,
            found: (ty, function.body.last_expr.span()),
        });
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(())
}
