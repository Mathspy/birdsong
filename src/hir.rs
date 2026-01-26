use crate::{
    lex::InternedString,
    parse::{self, Ast},
    span::Span,
};

#[derive(Debug, PartialEq)]
pub struct HirIntLitExpr {
    pub value: i64,

    pub span: Span,
}
impl HirIntLitExpr {
    fn from_ast(ast: parse::IntLitExpr) -> HirIntLitExpr {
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
    fn from_ast(ast: parse::UnitLitExpr) -> HirUnitLitExpr {
        HirUnitLitExpr { span: ast.span }
    }
}

#[derive(Debug, PartialEq)]
pub struct HirIdentifier {
    pub value: InternedString,

    pub span: Span,
}
impl HirIdentifier {
    fn from_ast(ast: parse::Identifier) -> HirIdentifier {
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
    fn from_ast(ast: parse::FunctionCallExpr) -> HirFunctionCallExpr {
        HirFunctionCallExpr {
            callee: HirExpr::from_ast(ast.callee),
            args: ast
                .args
                .into_iter()
                .map(|arg| HirExpr::from_ast(arg))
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

    fn from_ast(ast: parse::Expr) -> HirExpr {
        match ast {
            parse::Expr::UnitLit(unit_lit_expr) => {
                HirExpr::UnitLit(HirUnitLitExpr::from_ast(unit_lit_expr))
            }
            parse::Expr::IntLit(int_lit_expr) => {
                HirExpr::IntLit(HirIntLitExpr::from_ast(int_lit_expr))
            }
            parse::Expr::Identifier(identifier) => {
                HirExpr::Identifier(HirIdentifier::from_ast(identifier))
            }
            parse::Expr::FunctionCall(function_call_expr) => {
                HirExpr::FunctionCall(Box::new(HirFunctionCallExpr::from_ast(*function_call_expr)))
            }
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct HirBlock {
    pub last_expr: HirExpr,

    pub span: Span,
}
impl HirBlock {
    fn from_ast(ast: parse::Block) -> HirBlock {
        HirBlock {
            last_expr: HirExpr::from_ast(ast.last_expr),
            span: ast.span,
        }
    }
}

// TODO: This is a TERRIBLE name lol. I can't think of anything better right now
#[derive(Debug, PartialEq)]
pub enum HirParseType {
    Unit(Span),
    Ident(HirIdentifier),
}
impl HirParseType {
    pub fn span(&self) -> Span {
        *match self {
            HirParseType::Unit(span) => span,
            HirParseType::Ident(HirIdentifier { span, .. }) => span,
        }
    }

    fn from_ast(ast: parse::Type) -> HirParseType {
        match ast {
            parse::Type::Unit(span) => HirParseType::Unit(span),
            parse::Type::Ident(identifier) => {
                HirParseType::Ident(HirIdentifier::from_ast(identifier))
            }
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct HirFunction {
    pub name: HirIdentifier,
    pub return_type: HirParseType,
    pub body: HirBlock,

    pub span: Span,
    /// Only used for error reporting, not required for HIR processing
    pub has_default_return_type: bool,
}

impl HirFunction {
    fn from_ast(ast: parse::Function) -> Self {
        let (return_type, has_default_return_type) = match ast.return_type {
            Some(ty) => (HirParseType::from_ast(ty), false),
            None => (
                HirParseType::Unit(Span::new(ast.args.end, ast.args.end + 1)),
                true,
            ),
        };

        Self {
            name: HirIdentifier::from_ast(ast.name),
            return_type,
            has_default_return_type,
            body: HirBlock::from_ast(ast.body),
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
    pub fn from_ast(ast: Ast) -> Self {
        Self {
            functions: ast
                .functions
                .into_iter()
                .map(|function| HirFunction::from_ast(function))
                .collect(),
            span: ast.span,
        }
    }
}
