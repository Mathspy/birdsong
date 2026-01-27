use std::sync::Arc;

use papaya::HashMap;

use crate::{
    lex::InternedString,
    parse::{self, Ast, Identifier},
    span::Span,
    ty::Ty,
};

pub struct Scope {
    pub types: HashMap<InternedString, Arc<HirTypeDefinition>>,
    pub references: HashMap<InternedString, Arc<HirReferenceDefinition>>,
}

pub struct ScopeStack {
    pub stack: Vec<Scope>,
}

impl ScopeStack {
    fn get_type(&self, identifier: InternedString) -> Option<Arc<HirTypeDefinition>> {
        self.stack.iter().rev().find_map(|scope| {
            scope
                .types
                .get(&identifier, &scope.types.guard())
                .map(Arc::clone)
        })
    }

    pub fn get_reference(&self, identifier: InternedString) -> Option<Arc<HirReferenceDefinition>> {
        self.stack.iter().rev().find_map(|scope| {
            scope
                .references
                .get(&identifier, &scope.references.guard())
                .map(Arc::clone)
        })
    }

    pub fn push_reference(&self, identifier: InternedString, definition: HirReferenceDefinition) {
        self.stack
            .last()
            .expect("TODO")
            .references
            .pin()
            .insert(identifier, Arc::new(definition));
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
pub enum HirReferenceDefinition {
    // This needs to have the arguments as well it should have the entire function signature
    FunctionDefinition(Arc<HirTypeDefinition>),
}

pub trait HirStage {
    type ReferenceDefinition: std::fmt::Debug + PartialEq + Clone;
    type Type: std::fmt::Debug + PartialEq + Clone;
}

#[derive(Debug, Clone)]
pub struct Lowered;

impl HirStage for Lowered {
    /// A type without a definition means we couldn't locate the type an identifier was referring to
    /// which is an error. However, we delay resolving it to type checking phase to be resolved with
    /// the rest of the type checking errors this leaves lowering to be an errorless stage
    type ReferenceDefinition = Option<Arc<HirReferenceDefinition>>;
    type Type = ();
}

#[derive(Debug, Clone)]
pub struct Typed;

impl HirStage for Typed {
    type ReferenceDefinition = Arc<HirReferenceDefinition>;
    type Type = Ty;
}

#[derive(Debug, PartialEq, Clone)]
pub struct HirReference<P: HirStage> {
    pub definition: P::ReferenceDefinition,
    pub ty: P::Type,

    pub identifier: Identifier,
}

impl HirReference<Lowered> {
    fn from_ast(ast: Identifier, scope: &ScopeStack) -> HirReference<Lowered> {
        HirReference {
            definition: scope.get_reference(ast.value),
            ty: (),
            identifier: ast,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct HirFunctionCallExpr<P: HirStage> {
    pub callee: HirExpr<P>,
    pub args: Vec<HirExpr<P>>,
    pub ty: P::Type,

    pub span: Span,
}
impl HirFunctionCallExpr<Lowered> {
    fn from_ast(ast: parse::FunctionCallExpr, scope: &ScopeStack) -> HirFunctionCallExpr<Lowered> {
        HirFunctionCallExpr {
            callee: HirExpr::from_ast(ast.callee, scope),
            args: ast
                .args
                .into_iter()
                .map(|arg| HirExpr::from_ast(arg, scope))
                .collect(),
            ty: (),
            span: ast.span,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum HirExpr<P: HirStage> {
    UnitLit(HirUnitLitExpr),
    IntLit(HirIntLitExpr),
    Reference(HirReference<P>),
    FunctionCall(Box<HirFunctionCallExpr<P>>),
}

impl<P> HirExpr<P>
where
    P: HirStage,
{
    pub fn span(&self) -> Span {
        match self {
            HirExpr::UnitLit(unit_lit_expr) => unit_lit_expr.span,
            HirExpr::IntLit(int_lit_expr) => int_lit_expr.span,
            HirExpr::Reference(reference) => reference.identifier.span,
            HirExpr::FunctionCall(function_call_expr) => function_call_expr.span,
        }
    }
}

impl HirExpr<Typed> {
    pub fn ty(&self) -> Ty {
        match self {
            HirExpr::UnitLit(_) => Ty::Unit,
            HirExpr::IntLit(_) => Ty::Int,
            HirExpr::Reference(hir_reference) => hir_reference.ty.clone(),
            HirExpr::FunctionCall(hir_function_call_expr) => hir_function_call_expr.ty.clone(),
        }
    }
}

impl HirExpr<Lowered> {
    fn from_ast(ast: parse::Expr, scope: &ScopeStack) -> HirExpr<Lowered> {
        match ast {
            parse::Expr::UnitLit(unit_lit_expr) => {
                HirExpr::UnitLit(HirUnitLitExpr::from_ast(unit_lit_expr, scope))
            }
            parse::Expr::IntLit(int_lit_expr) => {
                HirExpr::IntLit(HirIntLitExpr::from_ast(int_lit_expr, scope))
            }
            parse::Expr::Identifier(identifier) => {
                HirExpr::Reference(HirReference::from_ast(identifier, scope))
            }
            parse::Expr::FunctionCall(function_call_expr) => HirExpr::FunctionCall(Box::new(
                HirFunctionCallExpr::from_ast(*function_call_expr, scope),
            )),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct HirBlock<P: HirStage> {
    pub last_expr: HirExpr<P>,

    pub span: Span,
}
impl HirBlock<Lowered> {
    fn from_ast(ast: parse::Block, scope: &ScopeStack) -> HirBlock<Lowered> {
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

    pub span: Span,
}

impl HirType {
    fn from_ast(ast: parse::Type, scope: &ScopeStack) -> Self {
        match ast {
            parse::Type::Unit(span) => HirType {
                definition: Some(Arc::new(HirTypeDefinition {
                    value: Ty::Unit,
                    // unit type is builtin
                    span: Span::builtin(),
                })),
                span,
                identifier_name: None,
            },
            parse::Type::Ident(Identifier { value, span }) => {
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
pub struct HirFunction<P: HirStage> {
    pub name: Identifier,
    pub return_type: HirType,
    pub body: HirBlock<P>,

    pub span: Span,
    /// Only used for error reporting, not required for HIR processing
    pub has_default_return_type: bool,
}

impl HirFunction<Lowered> {
    fn from_ast(ast: parse::Function, scope: &ScopeStack) -> HirFunction<Lowered> {
        let (return_type, has_default_return_type) = match ast.return_type {
            Some(ty) => (HirType::from_ast(ty, scope), false),
            None => (
                HirType {
                    definition: Some(Arc::new(HirTypeDefinition {
                        value: Ty::Unit,
                        // unit type is builtin
                        span: Span::builtin(),
                    })),
                    span: Span::new(ast.args.end, ast.args.end + 1),
                    identifier_name: None,
                },
                true,
            ),
        };

        Self {
            name: ast.name,
            return_type,
            has_default_return_type,
            body: HirBlock::from_ast(ast.body, scope),
            span: ast.span,
        }
    }
}

/// This is the High-level Intermediate Representation of a Birdsong program
#[derive(Debug, PartialEq)]
pub struct Hir<P: HirStage> {
    pub functions: Vec<HirFunction<P>>,

    pub span: Span,
}

impl Hir<Lowered> {
    pub fn from_ast(ast: Ast, scope: &ScopeStack) -> Hir<Lowered> {
        Self {
            functions: ast
                .functions
                .into_iter()
                .map(|function| {
                    let function = HirFunction::from_ast(function, scope);

                    scope.push_reference(
                        function.name.value,
                        function
                            .return_type
                            .definition
                            .as_ref()
                            .map(|definition| {
                                HirReferenceDefinition::FunctionDefinition(Arc::clone(definition))
                            })
                            .expect("TODO"),
                    );

                    function
                })
                .collect(),
            span: ast.span,
        }
    }
}
