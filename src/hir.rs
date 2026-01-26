use std::{collections::HashMap, sync::Arc};

use crate::{
    lex::InternedString,
    parse::{self, Ast},
    span::Span,
    ty::Ty,
};

pub struct Scope {
    pub types: HashMap<InternedString, Arc<HirTypeDefinition>>,
}

pub struct ScopeStack {
    pub stack: Vec<Scope>,
}

impl ScopeStack {
    fn get_type(&self, identifier: InternedString) -> Option<Arc<HirTypeDefinition>> {
        self.stack
            .iter()
            .rev()
            .find_map(|scope| scope.types.get(&identifier))
            .map(Arc::clone)
    }
}

#[derive(Debug, PartialEq)]
pub struct HirIntLitExpr {
    pub value: i64,

    pub span: Span,
}
impl HirIntLitExpr {
    fn from_ast(ast: parse::IntLitExpr, _scope: &ScopeStack) -> HirIntLitExpr {
        HirIntLitExpr {
            value: ast.value,
            span: ast.span,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct HirUnitLitExpr {
    pub span: Span,
}
impl HirUnitLitExpr {
    fn from_ast(ast: parse::UnitLitExpr, _scope: &ScopeStack) -> HirUnitLitExpr {
        HirUnitLitExpr { span: ast.span }
    }
}

#[derive(Debug, PartialEq)]
pub struct HirIdentifier {
    pub value: InternedString,

    pub span: Span,
}
impl HirIdentifier {
    fn from_ast(ast: parse::Identifier, _scope: &ScopeStack) -> HirIdentifier {
        HirIdentifier {
            value: ast.value,
            span: ast.span,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct HirFunctionCallExpr {
    pub callee: HirExpr,
    pub args: Vec<HirExpr>,

    pub span: Span,
}
impl HirFunctionCallExpr {
    fn from_ast(ast: parse::FunctionCallExpr, scope: &ScopeStack) -> HirFunctionCallExpr {
        HirFunctionCallExpr {
            callee: HirExpr::from_ast(ast.callee, scope),
            args: ast
                .args
                .into_iter()
                .map(|arg| HirExpr::from_ast(arg, scope))
                .collect(),
            span: ast.span,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum HirExpr {
    UnitLit(HirUnitLitExpr),
    IntLit(HirIntLitExpr),
    Identifier(HirIdentifier),
    FunctionCall(Box<HirFunctionCallExpr>),
}

impl HirExpr {
    pub fn span(&self) -> Span {
        match self {
            HirExpr::UnitLit(unit_lit_expr) => unit_lit_expr.span,
            HirExpr::IntLit(int_lit_expr) => int_lit_expr.span,
            HirExpr::Identifier(identifier) => identifier.span,
            HirExpr::FunctionCall(function_call_expr) => function_call_expr.span,
        }
    }

    fn from_ast(ast: parse::Expr, scope: &ScopeStack) -> HirExpr {
        match ast {
            parse::Expr::UnitLit(unit_lit_expr) => {
                HirExpr::UnitLit(HirUnitLitExpr::from_ast(unit_lit_expr, scope))
            }
            parse::Expr::IntLit(int_lit_expr) => {
                HirExpr::IntLit(HirIntLitExpr::from_ast(int_lit_expr, scope))
            }
            parse::Expr::Identifier(identifier) => {
                HirExpr::Identifier(HirIdentifier::from_ast(identifier, scope))
            }
            parse::Expr::FunctionCall(function_call_expr) => HirExpr::FunctionCall(Box::new(
                HirFunctionCallExpr::from_ast(*function_call_expr, scope),
            )),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct HirBlock {
    pub last_expr: HirExpr,

    pub span: Span,
}
impl HirBlock {
    fn from_ast(ast: parse::Block, scope: &ScopeStack) -> HirBlock {
        HirBlock {
            last_expr: HirExpr::from_ast(ast.last_expr, scope),
            span: ast.span,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct HirType {
    /// This represents an error, but we delay resolving it to type checking phase to be resolved
    /// with the rest of the type checking errors
    ///
    /// A type without a definition means we couldn't locate the type an identifier was referring to
    pub definition: Option<Arc<HirTypeDefinition>>,

    /// The span of the literal or identifier or expression with that particular type
    pub span: Span,
    /// If this type was the type of an identifier then what was that identifier originally called
    pub identifier_name: Option<InternedString>,
}

/// This represents the original location where the type was defined
#[derive(Debug, PartialEq)]
pub struct HirTypeDefinition {
    pub value: Ty,
    /// If this is None then the type is builtin; it was defined by birdsong itself
    pub span: Option<Span>,
}

impl HirType {
    fn from_ast(ast: parse::Type, scope: &ScopeStack) -> Self {
        match ast {
            parse::Type::Unit(span) => HirType {
                definition: Some(Arc::new(HirTypeDefinition {
                    value: Ty::Unit,
                    span: None,
                })),
                span,
                identifier_name: None,
            },
            parse::Type::Ident(parse::Identifier { value, span }) => {
                let definition = scope.get_type(value);

                HirType {
                    definition,
                    span,
                    identifier_name: Some(value),
                }
            }
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct HirFunction {
    pub name: HirIdentifier,
    pub return_type: HirType,
    pub body: HirBlock,

    pub span: Span,
    /// Only used for error reporting, not required for HIR processing
    pub has_default_return_type: bool,
}

impl HirFunction {
    fn from_ast(ast: parse::Function, scope: &ScopeStack) -> Self {
        let (return_type, has_default_return_type) = match ast.return_type {
            Some(ty) => (HirType::from_ast(ty, scope), false),
            None => (
                HirType {
                    definition: Some(Arc::new(HirTypeDefinition {
                        value: Ty::Unit,
                        span: None,
                    })),
                    span: Span::new(ast.args.end, ast.args.end + 1),
                    identifier_name: None,
                },
                true,
            ),
        };

        Self {
            name: HirIdentifier::from_ast(ast.name, scope),
            return_type,
            has_default_return_type,
            body: HirBlock::from_ast(ast.body, scope),
            span: ast.span,
        }
    }
}

/// This is the High-level Intermediate Representation of a Birdsong program
#[derive(Debug, PartialEq)]
pub struct Hir {
    pub functions: Vec<HirFunction>,

    pub span: Span,
}

impl Hir {
    pub fn from_ast(ast: Ast, scope: &ScopeStack) -> Self {
        Self {
            functions: ast
                .functions
                .into_iter()
                .map(|function| HirFunction::from_ast(function, scope))
                .collect(),
            span: ast.span,
        }
    }
}
