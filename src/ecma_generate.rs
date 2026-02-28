use std::{
    borrow::Cow,
    hash::{DefaultHasher, Hash},
};

use crate::{
    Scope,
    hir::{EffectDefinition, EffectKind, Expr, Function, Hir, Stmt, Ty, Typed},
};

use birdsong_ecma::{
    EcmaAst, EcmaCallExpression, EcmaExpression, EcmaExpressionStatement, EcmaFormalParameter,
    EcmaFormalParameters, EcmaFunctionStatement, EcmaIdentifierExpression, EcmaNumericLiteral,
    EcmaNumericLiteralKind, EcmaObjectLiteralExpression, EcmaReturnStatement, EcmaStatement,
    EcmaStringLiteral, EcmaYieldExpression,
};

pub fn generate_ecma(hir: Hir<Typed>, env: Scope) -> String {
    fn generate_ecma_from_effect_definition(
        effect_definition: &EffectDefinition<Typed>,
        types: &[Ty],
        scope: &Scope,
    ) -> EcmaStatement {
        let hash = {
            use std::hash::Hasher;

            let mut hasher = DefaultHasher::new();
            scope
                .interner
                .resolve(&effect_definition.name.value)
                .hash(&mut hasher);

            scope
                .interner
                .resolve(&effect_definition.operation.name.value)
                .hash(&mut hasher);
            effect_definition
                .operation
                .signature
                .args
                .items
                .iter()
                .for_each(|arg| {
                    std::mem::discriminant(&types[arg.ty.id.0].kind).hash(&mut hasher);
                });
            std::mem::discriminant(
                &types[effect_definition.operation.signature.return_type.id.0].kind,
            )
            .hash(&mut hasher);

            hasher.finish()
        };

        let [a, b, c, d, _, _, _, _] = hash.to_be_bytes();
        let ecma_safe_hash = u32::from_be_bytes([a, b, c, d]);

        EcmaStatement::FunctionStatement(Box::new(EcmaFunctionStatement {
            is_generator: true,
            name: Cow::Owned(
                scope
                    .interner
                    .resolve(&effect_definition.operation.name.value)
                    .to_owned(),
            ),
            params: EcmaFormalParameters {
                items: effect_definition
                    .operation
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
            body: vec![EcmaStatement::ReturnStatement(Box::new(
                EcmaReturnStatement {
                    argument: Some(EcmaExpression::YieldExpression(Box::new(
                        EcmaYieldExpression {
                            star: false,
                            argument: Some(EcmaExpression::ObjectLiteralExpression(Box::new(
                                EcmaObjectLiteralExpression {
                                    object: [(
                                        "eff",
                                        EcmaExpression::NumericLiteral(Box::new(
                                            EcmaNumericLiteral {
                                                kind: EcmaNumericLiteralKind::Int(i64::from(
                                                    ecma_safe_hash,
                                                )),
                                                hex: true,
                                            },
                                        )),
                                    )]
                                    .into_iter()
                                    .chain(
                                        effect_definition
                                            .operation
                                            .signature
                                            .args
                                            .items
                                            .first()
                                            .map(|arg| {
                                                Cow::Owned(
                                                    scope
                                                        .interner
                                                        .resolve(&arg.identifier.value)
                                                        .to_owned(),
                                                )
                                            })
                                            .map(|arg1| {
                                                (
                                                    "arg1",
                                                    EcmaExpression::IdentifierExpression(Box::new(
                                                        EcmaIdentifierExpression { id: arg1 },
                                                    )),
                                                )
                                            }),
                                    )
                                    .collect(),
                                },
                            ))),
                        },
                    ))),
                },
            ))],
        }))
    }

    fn generate_ecma_from_function(function: &Function<Typed>, scope: &Scope) -> EcmaStatement {
        let body = match &function.signature.effect {
            EffectKind::Total(_) => {
                vec![EcmaStatement::ReturnStatement(Box::new(
                    EcmaReturnStatement {
                        argument: Some(generate_ecma_from_expr(&function.body.last_expr, scope)),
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
                            expression: generate_ecma_from_expr(expr, scope),
                        }))
                    }
                })
                .chain(std::iter::once_with(|| {
                    EcmaStatement::ReturnStatement(Box::new(EcmaReturnStatement {
                        argument: Some(generate_ecma_from_expr(&function.body.last_expr, scope)),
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

    fn generate_ecma_from_expr(expr: &Expr<Typed>, scope: &Scope) -> EcmaExpression {
        match expr {
            // TODO: Is this the best we can convert the unit type to?
            // Technically null occupies a similar role to the unit type, a type which is inhabited
            // by only one value.
            Expr::UnitLit(_) => EcmaExpression::NullExpression,
            Expr::IntLit(int) => EcmaExpression::NumericLiteral(Box::new(EcmaNumericLiteral {
                kind: EcmaNumericLiteralKind::Int(int.value),
                hex: false,
            })),
            Expr::StringLit(string) => EcmaExpression::StringLiteral(Box::new(EcmaStringLiteral {
                value: Cow::from(scope.interner.resolve(&string.value).to_owned()),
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
                }

                let expression = generate_ecma_from_expr(&function_call_expr.callee, scope);

                let ecma_expr = if function_call_expr.args.is_empty() {
                    EcmaExpression::CallExpression(Box::new(EcmaCallExpression {
                        callee: expression,
                        arguments: vec![],
                    }))
                } else {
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

    let effects = hir
        .effects
        .iter()
        .map(|eff_def| generate_ecma_from_effect_definition(eff_def, &hir.types, &env))
        .collect::<Vec<_>>();

    let functions = hir
        .functions
        .iter()
        .map(|function| generate_ecma_from_function(function, &env))
        .collect::<Vec<_>>();

    let mut body = Vec::with_capacity(
        effects.len() + env.visted_builtin_functions.count() + hir.functions.len(),
    );
    body.extend(effects);
    body.extend(
        env.visted_builtin_functions
            .iter()
            .filter_map(|(_, func)| generate_ecma_builtin_function(func)),
    );
    body.extend(functions);

    let ecma_ast = EcmaAst { body };

    format!("{ecma_ast}")
}
