use std::borrow::Cow;

use crate::{
    Scope,
    hir::{Hir, HirExpr, HirFunction, Typed},
};

use birdsong_ecma::{
    EcmaArrowFunctionExpression, EcmaAst, EcmaCallExpression, EcmaDeclarationStatement,
    EcmaDeclarationStatementKind, EcmaExpression, EcmaFormalParameters, EcmaIdentifierExpression,
    EcmaNumericLiteral, EcmaReturnStatement, EcmaStatement,
};

pub fn generate_ecma(ast: Hir<Typed>, env: Scope) -> String {
    fn generate_ecma_from_function(function: &HirFunction<Typed>, scope: &Scope) -> EcmaStatement {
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

    fn generate_ecma_from_expr(expr: &HirExpr<Typed>, scope: &Scope) -> EcmaExpression {
        match expr {
            // TODO: Is this the best we can convert the unit type to?
            // Technically null occupies a similar role to the unit type, a type which is inhabited
            // by only one value.
            HirExpr::UnitLit(_) => EcmaExpression::NullExpression,
            HirExpr::IntLit(int) => {
                EcmaExpression::NumericLiteral(Box::new(EcmaNumericLiteral::Int(int.value)))
            }
            HirExpr::Reference(reference) => {
                EcmaExpression::IdentifierExpression(Box::new(EcmaIdentifierExpression {
                    id: scope
                        .interner
                        .resolve(&reference.identifier.value)
                        .to_owned()
                        .into(),
                }))
            }
            HirExpr::FunctionCall(function_call_expr) => {
                if let HirExpr::Reference(reference) = &function_call_expr.callee {
                    scope.mark_visited_function(reference.identifier.value);
                }

                let expression = generate_ecma_from_expr(&function_call_expr.callee, scope);

                if function_call_expr.args.is_empty() {
                    return EcmaExpression::CallExpression(Box::new(EcmaCallExpression {
                        callee: expression,
                        arguments: vec![],
                    }));
                }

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

    fn generate_ecma_builtin_function(func: &str) -> Option<EcmaStatement> {
        match func {
            "add" => Some(EcmaStatement::RawStatement("const add=(a)=>(b)=>a+b;")),
            // Not builtin
            _ => None,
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
            .filter_map(|(_, func)| generate_ecma_builtin_function(func)),
    );
    body.extend(functions);

    let ecma_ast = EcmaAst { body };

    format!("{ecma_ast}")
}
