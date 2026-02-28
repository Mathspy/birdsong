use std::{collections::HashSet, fmt, sync::Arc};

use boxcar::Vec as ConcurrentVec;
use lasso::ThreadedRodeo;
use papaya::HashMap;

use crate::{
    hir::{
        Block, EffectDefinition, EffectId, EffectKind, EffectOperation, Expr, Function,
        FunctionArgument, FunctionArguments, FunctionCallExpr, FunctionSignature, Hir, HirType,
        Lowered, Reference, ReferenceErrorInDefinition, ReferenceInfo, Stmt, Ty, TyKind, Typed,
    },
    parse::Identifier,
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
            TyKind::String => {
                if f.alternate() {
                    f.write_str("String")
                } else {
                    f.write_str("`String`")
                }
            }
            TyKind::Fn(sig) => {
                f.write_str("`fn(")?;
                write!(f, "{:#}", sig.arg.kind)?;
                f.write_str(") -> ")?;
                write!(f, "{:#}`", sig.return_type.kind)?;

                if !sig.effects.is_empty() {
                    todo!()
                }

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
    FunctionMissingEffect {
        caused_by_call: Span,
        effect: Identifier,
        current_effect: EffectKind<Typed>,
    },
}

impl TypeError {
    pub fn display(&self, interner: Arc<ThreadedRodeo>) -> TypeErrorDisplay<'_> {
        TypeErrorDisplay {
            error: self,
            interner,
        }
    }

    pub fn labels(
        &self,
        interner: Arc<ThreadedRodeo>,
    ) -> Option<Box<dyn Iterator<Item = miette::LabeledSpan> + '_>> {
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
            TypeError::FunctionMissingEffect {
                caused_by_call,
                effect,
                current_effect,
            } => Some(Box::new(
                [
                    miette::LabeledSpan::new_primary_with_span(
                        Some("has unaccounted for effect".to_owned()),
                        *caused_by_call,
                    ),
                    match current_effect {
                        EffectKind::Total(span) => miette::LabeledSpan::new_with_span(
                            Some(format!(
                                "help: try adding the effect: `eff {}`",
                                interner.resolve(&effect.value),
                            )),
                            *span,
                        ),
                        EffectKind::NonTotal(_) => todo!(),
                    },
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
            TypeError::FunctionMissingEffect { effect, .. } => {
                write!(
                    f,
                    "function has unaccounted for effect `{}`",
                    self.interner.resolve(&effect.value)
                )
            }
        }
    }
}

#[derive(Clone, Copy)]
struct TypeCheckExprContext<'hir> {
    types: &'hir [Ty],

    errors: &'hir ConcurrentVec<TypeError>,
    effect_sources: &'hir HashMap<EffectId, Span>,
}

/// To type check an expression we:
/// 1. Typecheck all its subexpression
/// 2. Typecheck it itself
/// 3. Return the final type that we inferred it to be
fn type_check_expr<'hir>(
    expr: Expr<Lowered>,
    context: TypeCheckExprContext<'hir>,
) -> Result<Expr<Typed>, ()> {
    match expr {
        Expr::UnitLit(unit_lit_expr) => Ok(Expr::UnitLit(unit_lit_expr)),
        Expr::IntLit(int_lit_expr) => Ok(Expr::IntLit(int_lit_expr)),
        Expr::StringLit(expr) => Ok(Expr::StringLit(expr)),
        Expr::Reference(reference) => match reference.info {
            Some(info) => {
                let type_id = info.ty?;

                Ok(Expr::Reference(Reference {
                    ty: (context.types[type_id.0].clone(), Vec::new()),
                    info: ReferenceInfo {
                        ty: type_id,
                        _source: info._source,
                    },
                    identifier: reference.identifier,
                }))
            }
            None => Err(()),
        },
        Expr::FunctionCall(function_call_expr) => {
            let callee = match function_call_expr.callee {
                Expr::UnitLit(_) | Expr::IntLit(_) | Expr::StringLit(_) => todo!(),
                Expr::Reference(reference) => {
                    let Some(info) = reference.info else {
                        context.errors.push(TypeError::UnknownFunction {
                            unknown: reference.clone(),
                        });
                        return Err(());
                    };

                    let type_id = info.ty?;
                    let ty = context.types[type_id.0].clone();

                    Expr::Reference(Reference {
                        info: ReferenceInfo {
                            ty: type_id,
                            _source: info._source,
                        },
                        ty: (ty, Vec::new()),
                        identifier: reference.identifier,
                    })
                }
                expr @ Expr::FunctionCall(_) => type_check_expr(expr, context)?,
            };

            let mut args_types = function_call_expr
                .args
                .into_iter()
                .map(|expr| type_check_expr(expr, context));

            let mut has_errors = false;
            let mut args = Vec::new();
            let mut call_effects = HashSet::new();
            let mut function_type = callee.ty();
            let remainder = loop {
                let span = function_type.span;
                match (function_type.kind, args_types.next()) {
                    (TyKind::Fn(func_signature), Some(arg_inferred_type)) => {
                        match arg_inferred_type {
                            Ok(arg) => {
                                let actual_type = arg.ty();
                                let arg_span = arg.span();

                                args.push(arg);

                                // The argument's type didn't match the function signature's type we
                                // will mark this expression as containing an error but keep going
                                if *func_signature.arg != actual_type {
                                    has_errors = true;

                                    context.errors.push(TypeError::ArgumentTypeMismatch {
                                        call: callee.span(),
                                        arg: arg_span,
                                        expected: *func_signature.arg,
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

                        if !func_signature.effects.is_empty() {
                            // If the effect is already in the map we can just ignore it we only
                            // need one span for the error cause
                            func_signature.effects.iter().for_each(|&id| {
                                let _ = context
                                    .effect_sources
                                    .pin()
                                    .try_insert(id, function_call_expr.span);

                                call_effects.insert(id);
                            })
                        }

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
                ty: (remainder, call_effects.into_iter().collect::<Vec<_>>()),
                span: function_call_expr.span,
            })))
        }
    }
}

/// To type check a function signature we:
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
        .filter_map(|arg| match arg.ty.id {
            Ok(id) => Some(FunctionArgument::<Typed> {
                identifier: arg.identifier,
                ty: HirType {
                    id,
                    span: arg.ty.span,
                    identifier_or_builtin: arg.ty.identifier_or_builtin,
                },
                span: arg.span,
            }),
            Err(ReferenceErrorInDefinition) => {
                has_errors = true;

                errors.push(TypeError::UnknownType { unknown: arg.ty });
                None
            }
        })
        .collect::<Vec<_>>();

    let return_type = match signature.return_type.id {
        Ok(return_type) => return_type,
        Err(ReferenceErrorInDefinition) => {
            errors.push(TypeError::UnknownType {
                unknown: signature.return_type,
            });
            return Err(());
        }
    };

    let effect = match signature.effect {
        EffectKind::Total(span) => EffectKind::Total(span),
        EffectKind::NonTotal(effects) => {
            let mut typed_effects = Vec::new();
            for effect in effects {
                match effect {
                    Ok(effect) => {
                        typed_effects.push(effect);
                    }
                    Err(_) => todo!(),
                }
            }

            EffectKind::NonTotal(typed_effects)
        }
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
            id: return_type,
            span: signature.return_type.span,
            identifier_or_builtin: signature.return_type.identifier_or_builtin,
        },
        effect,
        span: signature.span,
        has_default_return_type: signature.has_default_return_type,
    })
}

struct TypeCheckFunctionContext<'hir> {
    types: &'hir [Ty],
    effects: &'hir [EffectDefinition<Typed>],

    errors: &'hir ConcurrentVec<TypeError>,
}

/// To type check a function we:
/// 1. Every part of the signature refers to a type we can find
/// 2. Make sure the type returned from last expression matches the return type in signature
/// 3. Type check all subexpressions inside the function
/// 4. All effects in the function are accounted for in the function signature
fn type_check_function<'hir>(
    function: Function<Lowered>,
    context: TypeCheckFunctionContext<'hir>,
) -> Result<Function<Typed>, ()> {
    let effect_sources = HashMap::new();
    let type_check_expr_context = TypeCheckExprContext {
        types: context.types,
        errors: context.errors,
        effect_sources: &effect_sources,
    };

    let signature = type_check_function_signature(function.signature, context.errors);

    let mut stmts = Vec::new();

    for stmt in function.body.stmts {
        match stmt {
            Stmt::ExprStmt(expr) => {
                let Ok(expr) = type_check_expr(expr, type_check_expr_context) else {
                    continue;
                };

                stmts.push(Stmt::ExprStmt(expr));
            }
        }
    }

    let last_expr = type_check_expr(function.body.last_expr, type_check_expr_context);

    let signature = signature?;

    let return_type = &context.types[signature.return_type.id.0];

    let last_expr = last_expr?;

    let last_expr_type = last_expr.ty();

    if last_expr_type != *return_type {
        context.errors.push(TypeError::FunctionReturnTypeMismatch {
            expected: (return_type.clone(), signature.return_type.span),
            is_default: signature.has_default_return_type,
            found: (last_expr_type, last_expr.span()),
        });
    }

    match &signature.effect {
        EffectKind::Total(_) => {}
        EffectKind::NonTotal(effects) => {
            effects.iter().for_each(|effect| {
                effect_sources.pin().remove(&effect.id);
            });
        }
    }

    if !effect_sources.is_empty() {
        let guard = effect_sources.guard();
        let (effect, span) = effect_sources.iter(&guard).next().unwrap();
        context.errors.push(TypeError::FunctionMissingEffect {
            caused_by_call: *span,
            effect: context.effects[effect.0].name,
            current_effect: signature.effect.clone(),
        });
    }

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

fn type_check_effect_operation(
    effect_operation: EffectOperation<Lowered>,
    errors: &ConcurrentVec<TypeError>,
) -> Result<EffectOperation<Typed>, ()> {
    Ok(EffectOperation {
        name: effect_operation.name,
        signature: type_check_function_signature(effect_operation.signature, errors)?,
        span: effect_operation.span,
    })
}

fn type_check_effect_definition(
    effect_definition: EffectDefinition<Lowered>,
    errors: &ConcurrentVec<TypeError>,
) -> Result<EffectDefinition<Typed>, ()> {
    Ok(EffectDefinition {
        id: effect_definition.id,
        name: effect_definition.name,
        operation: type_check_effect_operation(effect_definition.operation, errors)?,
        span: effect_definition.span,
    })
}

pub fn type_check_hir(hir: Hir<Lowered>) -> Result<Hir<Typed>, Box<ConcurrentVec<TypeError>>> {
    let errors = Box::new(ConcurrentVec::new());

    let mut typed_effect_defs = Vec::new();
    for effect_def in hir.effects.into_iter() {
        if let Ok(typed_effect_def) = type_check_effect_definition(effect_def, &errors) {
            typed_effect_defs.push(typed_effect_def);
        }
    }

    let mut typed_functions = Vec::new();
    for function in hir.functions {
        if let Ok(typed_function) = type_check_function(
            function,
            TypeCheckFunctionContext {
                types: &hir.types,
                effects: &typed_effect_defs,
                errors: &errors,
            },
        ) {
            typed_functions.push(typed_function);
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(Hir {
        types: hir.types,
        functions: typed_functions,
        effects: typed_effect_defs,
        span: hir.span,
    })
}
