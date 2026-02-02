use std::{borrow::Cow, collections::BTreeMap};

use crate::{
    Scope,
    hir::{EffectId, EffectKind, Expr, Function, Hir, Stmt, TyKind, Typed},
};

use birdsong_ecma::{
    EcmaAst, EcmaCallExpression, EcmaExpression, EcmaExpressionStatement, EcmaFormalParameter,
    EcmaFormalParameters, EcmaFunctionStatement, EcmaIdentifierExpression, EcmaNumericLiteral,
    EcmaNumericLiteralKind, EcmaObjectLiteralExpression, EcmaReturnStatement, EcmaStatement,
    EcmaYieldExpression,
};

pub fn generate_ecma(hir: Hir<Typed>, env: Scope) -> String {
    let effect_names = hir
        .effects
        .iter()
        .map(|def| env.interner.resolve(&def.name.value).to_owned())
        .collect::<Vec<_>>();

    // TODO: Builtin effects are causing us trouble :<
    fn ecma_effect_hash(_hashes: &[u64], _id: EffectId) -> EcmaNumericLiteral {
        // let hash = hashes[id.0];

        // let [a, b, c, d, _, _, _, _] = hash.to_be_bytes();
        // let ecma_safe_hash = u32::from_be_bytes([a, b, c, d]);

        EcmaNumericLiteral {
            kind: EcmaNumericLiteralKind::Int(i64::from(0)),
            hex: true,
        }
    }

    fn generate_ecma_from_function(
        function: &Function<Typed>,
        scope: &Scope,
        effect_names: &[String],
    ) -> EcmaStatement {
        let body = match &function.signature.effect {
            EffectKind::Total(_) => {
                vec![EcmaStatement::ReturnStatement(Box::new(
                    EcmaReturnStatement {
                        argument: Some(generate_ecma_from_expr(
                            &function.body.last_expr,
                            scope,
                            effect_names,
                        )),
                    },
                ))]
            }
            EffectKind::NonTotal(_) => function
                .body
                .stmts
                .iter()
                .map(|stmt| match stmt {
                    Stmt::ExprStmt(expr) => {
                        EcmaStatement::ExpressionStatement(Box::new(EcmaExpressionStatement {
                            expression: generate_ecma_from_expr(expr, scope, effect_names),
                        }))
                    }
                })
                .chain(std::iter::once_with(|| {
                    EcmaStatement::ReturnStatement(Box::new(EcmaReturnStatement {
                        argument: Some(generate_ecma_from_expr(
                            &function.body.last_expr,
                            scope,
                            effect_names,
                        )),
                    }))
                }))
                .collect(),
        };

        EcmaStatement::FunctionStatement(Box::new(EcmaFunctionStatement {
            is_generator: matches!(function.signature.effect, EffectKind::NonTotal(_)),
            name: Cow::Owned(scope.interner.resolve(&function.name.value).to_owned()),
            params: EcmaFormalParameters {
                items: function
                    .signature
                    .args
                    .items
                    .iter()
                    .map(|arg| EcmaFormalParameter {
                        name: scope
                            .interner
                            .resolve(&arg.identifier.value)
                            .to_owned()
                            .into(),
                    })
                    .collect(),
            },
            body,
        }))
    }

    fn generate_ecma_from_expr(
        expr: &Expr<Typed>,
        scope: &Scope,
        effect_names: &[String],
    ) -> EcmaExpression {
        match expr {
            // TODO: Is this the best we can convert the unit type to?
            // Technically null occupies a similar role to the unit type, a type which is inhabited
            // by only one value.
            Expr::UnitLit(_) => EcmaExpression::NullExpression,
            Expr::IntLit(int) => EcmaExpression::NumericLiteral(Box::new(EcmaNumericLiteral {
                kind: EcmaNumericLiteralKind::Int(int.value),
                hex: false,
            })),
            Expr::Reference(reference) => {
                EcmaExpression::IdentifierExpression(Box::new(EcmaIdentifierExpression {
                    id: scope
                        .interner
                        .resolve(&reference.identifier.value)
                        .to_owned()
                        .into(),
                }))
            }
            Expr::FunctionCall(function_call_expr) => {
                if let Expr::Reference(reference) = &function_call_expr.callee {
                    scope.mark_visited_function(reference.identifier.value);

                    if let TyKind::Fn {
                        sig,
                        is_effect_operation,
                    } = &reference.ty.0.kind
                        && *is_effect_operation
                    {
                        assert!(
                            sig.effects.len() == 1,
                            "effect operations should be guranteed to only have one effect"
                        );

                        return EcmaExpression::YieldExpression(Box::new(EcmaYieldExpression {
                            star: false,
                            argument: Some(EcmaExpression::ObjectLiteralExpression(Box::new(
                                EcmaObjectLiteralExpression {
                                    object: BTreeMap::from([
                                        (
                                            "eff",
                                            EcmaExpression::NumericLiteral(Box::new(
                                                ecma_effect_hash(&[], sig.effects[0]),
                                            )),
                                        ),
                                        (
                                            "__hack",
                                            EcmaExpression::StringLiteral(Box::new(
                                                birdsong_ecma::EcmaStringLiteral {
                                                    value: effect_names[sig.effects[0].0]
                                                        .clone()
                                                        .into(),
                                                },
                                            )),
                                        ),
                                        (
                                            "arg1",
                                            generate_ecma_from_expr(
                                                &function_call_expr.args[0],
                                                scope,
                                                effect_names,
                                            ),
                                        ),
                                    ]),
                                },
                            ))),
                        }));
                    }
                }

                let expression =
                    generate_ecma_from_expr(&function_call_expr.callee, scope, effect_names);

                let ecma_expr = if function_call_expr.args.is_empty() {
                    EcmaExpression::CallExpression(Box::new(EcmaCallExpression {
                        callee: expression,
                        arguments: vec![],
                    }))
                } else {
                    function_call_expr
                        .args
                        .iter()
                        .map(|argument| {
                            vec![generate_ecma_from_expr(argument, scope, effect_names)]
                        })
                        .fold(expression, |callee, argument| {
                            EcmaExpression::CallExpression(Box::new(EcmaCallExpression {
                                callee,
                                arguments: argument,
                            }))
                        })
                };

                match function_call_expr.ty.1.is_empty() {
                    true => ecma_expr,
                    false => EcmaExpression::YieldExpression(Box::new(EcmaYieldExpression {
                        star: true,
                        argument: Some(ecma_expr),
                    })),
                }
            }
        }
    }

    fn generate_ecma_builtin_function(func: &str) -> Option<EcmaStatement> {
        match func {
            "add" => Some(EcmaStatement::RawStatement("const add=(a)=>(b)=>a+b;")),
            // Not builtin
            _ => None,
        }
    }

    let functions = hir
        .functions
        .iter()
        .map(|function| generate_ecma_from_function(function, &env, &effect_names))
        .collect::<Vec<_>>();

    let mut body = Vec::with_capacity(env.visted_builtin_functions.count() + hir.functions.len());
    body.extend(
        env.visted_builtin_functions
            .iter()
            .filter_map(|(_, func)| generate_ecma_builtin_function(func)),
    );
    body.extend(functions);

    let ecma_ast = EcmaAst { body };

    format!("{ecma_ast}")
}
