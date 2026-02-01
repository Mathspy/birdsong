use std::{borrow::Cow, collections::BTreeMap};

use crate::{
    Scope,
    hir::{EffectKind, Expr, Function, Hir, Stmt, TyKind, Typed},
    ty::EffectId,
};

use birdsong_ecma::{
    EcmaArrowFunctionExpression, EcmaAst, EcmaCallExpression, EcmaDeclarationStatement,
    EcmaDeclarationStatementKind, EcmaExpression, EcmaFormalParameter, EcmaFormalParameters,
    EcmaIdentifierExpression, EcmaNumericLiteral, EcmaNumericLiteralKind,
    EcmaObjectLiteralExpression, EcmaReturnStatement, EcmaStatement,
};

#[derive(Debug)]
struct NeedsContinutation {
    effect: EcmaObjectLiteralExpression,
}

impl NeedsContinutation {
    fn with_continutation(self, continutation: Vec<EcmaStatement>) -> EcmaStatement {
        let mut object = self.effect.object;

        object.insert(
            "cont",
            EcmaExpression::ArrowFunctionExpression(Box::new(EcmaArrowFunctionExpression {
                // TODO: parameters are not meant to be empty
                params: EcmaFormalParameters { items: Vec::new() },
                body: continutation,
            })),
        );

        EcmaStatement::ReturnStatement(Box::new(EcmaReturnStatement {
            argument: Some(EcmaExpression::ObjectLiteralExpression(Box::new(
                birdsong_ecma::EcmaObjectLiteralExpression { object },
            ))),
        }))
    }
}

pub fn generate_ecma(hir: Hir<Typed>, env: Scope) -> String {
    let effect_hashes = hir.effects.iter().map(|def| def.hash).collect::<Vec<_>>();

    fn ecma_effect_hash(hashes: &[u64], id: EffectId) -> EcmaNumericLiteral {
        let hash = hashes[id.0];

        let [a, b, c, d, _, _, _, _] = hash.to_be_bytes();
        let ecma_safe_hash = u32::from_be_bytes([a, b, c, d]);

        EcmaNumericLiteral {
            kind: EcmaNumericLiteralKind::Int(i64::from(ecma_safe_hash)),
            hex: true,
        }
    }

    fn generate_ecma_from_function(
        function: &Function<Typed>,
        scope: &Scope,
        effect_hashes: &[u64],
    ) -> EcmaStatement {
        let body = match &function.signature.effect {
            EffectKind::Total(_) => {
                vec![EcmaStatement::ReturnStatement(Box::new(
                    EcmaReturnStatement {
                        argument: Some(
                            generate_ecma_from_expr(&function.body.last_expr, scope, effect_hashes)
                                .expect("TODO"),
                        ),
                    },
                ))]
            }
            EffectKind::NonTotal(_) => {
                let last_expr =
                    generate_ecma_from_expr(&function.body.last_expr, scope, effect_hashes)
                        .expect("TODO");
                let mut body = EcmaStatement::ReturnStatement(Box::new(EcmaReturnStatement {
                    argument: Some(EcmaExpression::ObjectLiteralExpression(Box::new(
                        EcmaObjectLiteralExpression {
                            object: BTreeMap::from([
                                ("eff", EcmaExpression::NullExpression),
                                ("cont", last_expr),
                            ]),
                        },
                    ))),
                }));

                for stmt in function.body.stmts.iter().rev() {
                    let statement = match stmt {
                        Stmt::ExprStmt(expr) => generate_ecma_from_expr(expr, scope, effect_hashes),
                    };

                    match statement {
                        Ok(_) => todo!(),
                        Err(needs_continutation) => {
                            body = needs_continutation.with_continutation(vec![body])
                        }
                    }
                }

                vec![body]
            }
        };

        EcmaStatement::DeclarationStatement(Box::new(EcmaDeclarationStatement {
            kind: EcmaDeclarationStatementKind::Const,
            name: Cow::Owned(scope.interner.resolve(&function.name.value).to_owned()),
            value: EcmaExpression::ArrowFunctionExpression(Box::new(EcmaArrowFunctionExpression {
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
            })),
        }))
    }

    fn generate_ecma_from_expr(
        expr: &Expr<Typed>,
        scope: &Scope,
        effect_hashes: &[u64],
    ) -> Result<EcmaExpression, NeedsContinutation> {
        match expr {
            // TODO: Is this the best we can convert the unit type to?
            // Technically null occupies a similar role to the unit type, a type which is inhabited
            // by only one value.
            Expr::UnitLit(_) => Ok(EcmaExpression::NullExpression),
            Expr::IntLit(int) => Ok(EcmaExpression::NumericLiteral(Box::new(
                EcmaNumericLiteral {
                    kind: EcmaNumericLiteralKind::Int(int.value),
                    hex: false,
                },
            ))),
            Expr::Reference(reference) => Ok(EcmaExpression::IdentifierExpression(Box::new(
                EcmaIdentifierExpression {
                    id: scope
                        .interner
                        .resolve(&reference.identifier.value)
                        .to_owned()
                        .into(),
                },
            ))),
            Expr::FunctionCall(function_call_expr) => {
                if let Expr::Reference(reference) = &function_call_expr.callee {
                    scope.mark_visited_function(reference.identifier.value);

                    if let TyKind::Fn {
                        sig,
                        is_effect_operation,
                    } = &reference.ty.kind
                        && *is_effect_operation
                    {
                        return Err(NeedsContinutation {
                            effect: EcmaObjectLiteralExpression {
                                object: BTreeMap::from([
                                    (
                                        "eff",
                                        EcmaExpression::NumericLiteral(Box::new(ecma_effect_hash(
                                            effect_hashes,
                                            sig.effect,
                                        ))),
                                    ),
                                    (
                                        "arg1",
                                        generate_ecma_from_expr(
                                            &function_call_expr.args[0],
                                            scope,
                                            effect_hashes,
                                        )?,
                                    ),
                                ]),
                            },
                        });
                    }
                }

                let expression =
                    generate_ecma_from_expr(&function_call_expr.callee, scope, effect_hashes)
                        .expect("TODO");

                if function_call_expr.args.is_empty() {
                    return Ok(EcmaExpression::CallExpression(Box::new(
                        EcmaCallExpression {
                            callee: expression,
                            arguments: vec![],
                        },
                    )));
                }

                Ok(function_call_expr
                    .args
                    .iter()
                    .map(|argument| {
                        vec![generate_ecma_from_expr(argument, scope, effect_hashes).expect("TODO")]
                    })
                    .fold(expression, |callee, argument| {
                        EcmaExpression::CallExpression(Box::new(EcmaCallExpression {
                            callee,
                            arguments: argument,
                        }))
                    }))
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
        .map(|function| generate_ecma_from_function(function, &env, &effect_hashes))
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
