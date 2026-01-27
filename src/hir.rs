use std::sync::Arc;

use papaya::HashMap;

use crate::{
    lex::InternedString,
    parse::{self, Ast, Identifier},
    span::Span,
    ty::Ty,
};

pub struct Scope {
    pub types: HashMap<InternedString, Arc<TypeDefinition>>,
    pub references: HashMap<InternedString, Arc<ReferenceDefinition>>,
}

pub struct ScopeStack {
    pub stack: Vec<Scope>,
}

impl ScopeStack {
    fn get_type(&self, identifier: InternedString) -> Option<Arc<TypeDefinition>> {
        self.stack.iter().rev().find_map(|scope| {
            scope
                .types
                .get(&identifier, &scope.types.guard())
                .map(Arc::clone)
        })
    }

    pub fn get_reference(&self, identifier: InternedString) -> Option<Arc<ReferenceDefinition>> {
        self.stack.iter().rev().find_map(|scope| {
            scope
                .references
                .get(&identifier, &scope.references.guard())
                .map(Arc::clone)
        })
    }

    pub fn push_reference(&self, identifier: InternedString, definition: ReferenceDefinition) {
        self.stack
            .last()
            .expect("TODO")
            .references
            .pin()
            .insert(identifier, Arc::new(definition));
    }
}

#[derive(Debug, PartialEq)]
pub struct IntLitExpr {
    pub value: i64,

    pub span: Span,
}
impl IntLitExpr {
    fn from_ast(ast: parse::IntLitExpr, _scope: &ScopeStack) -> IntLitExpr {
        IntLitExpr {
            value: ast.value,
            span: ast.span,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct UnitLitExpr {
    pub span: Span,
}
impl UnitLitExpr {
    fn from_ast(ast: parse::UnitLitExpr, _scope: &ScopeStack) -> UnitLitExpr {
        UnitLitExpr { span: ast.span }
    }
}

#[derive(Debug, PartialEq)]
pub enum ReferenceDefinition {
    // This needs to have the arguments as well it should have the entire function signature
    FunctionDefinition(Arc<TypeDefinition>),
}

pub trait Stage {
    type ReferenceDefinition: std::fmt::Debug + PartialEq + Clone;
    type Type: std::fmt::Debug + PartialEq + Clone;
}

#[derive(Debug, Clone)]
pub struct Lowered;

impl Stage for Lowered {
    /// A type without a definition means we couldn't locate the type an identifier was referring to
    /// which is an error. However, we delay resolving it to type checking phase to be resolved with
    /// the rest of the type checking errors this leaves lowering to be an errorless stage
    type ReferenceDefinition = Option<Arc<ReferenceDefinition>>;
    type Type = ();
}

#[derive(Debug, Clone)]
pub struct Typed;

impl Stage for Typed {
    type ReferenceDefinition = Arc<ReferenceDefinition>;
    type Type = Ty;
}

#[derive(Debug, PartialEq, Clone)]
pub struct Reference<S: Stage> {
    pub definition: S::ReferenceDefinition,
    pub ty: S::Type,

    pub identifier: Identifier,
}

impl Reference<Lowered> {
    fn from_ast(ast: Identifier, scope: &ScopeStack) -> Reference<Lowered> {
        Reference {
            definition: scope.get_reference(ast.value),
            ty: (),
            identifier: ast,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct FunctionCallExpr<S: Stage> {
    pub callee: Expr<S>,
    pub args: Vec<Expr<S>>,
    pub ty: S::Type,

    pub span: Span,
}
impl FunctionCallExpr<Lowered> {
    fn from_ast(ast: parse::FunctionCallExpr, scope: &ScopeStack) -> FunctionCallExpr<Lowered> {
        FunctionCallExpr {
            callee: Expr::from_ast(ast.callee, scope),
            args: ast
                .args
                .into_iter()
                .map(|arg| Expr::from_ast(arg, scope))
                .collect(),
            ty: (),
            span: ast.span,
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Expr<S: Stage> {
    UnitLit(UnitLitExpr),
    IntLit(IntLitExpr),
    Reference(Reference<S>),
    FunctionCall(Box<FunctionCallExpr<S>>),
}

impl<S> Expr<S>
where
    S: Stage,
{
    pub fn span(&self) -> Span {
        match self {
            Expr::UnitLit(unit_lit_expr) => unit_lit_expr.span,
            Expr::IntLit(int_lit_expr) => int_lit_expr.span,
            Expr::Reference(reference) => reference.identifier.span,
            Expr::FunctionCall(function_call_expr) => function_call_expr.span,
        }
    }
}

impl Expr<Typed> {
    pub fn ty(&self) -> Ty {
        match self {
            Expr::UnitLit(_) => Ty::Unit,
            Expr::IntLit(_) => Ty::Int,
            Expr::Reference(hir_reference) => hir_reference.ty.clone(),
            Expr::FunctionCall(hir_function_call_expr) => hir_function_call_expr.ty.clone(),
        }
    }
}

impl Expr<Lowered> {
    fn from_ast(ast: parse::Expr, scope: &ScopeStack) -> Expr<Lowered> {
        match ast {
            parse::Expr::UnitLit(unit_lit_expr) => {
                Expr::UnitLit(UnitLitExpr::from_ast(unit_lit_expr, scope))
            }
            parse::Expr::IntLit(int_lit_expr) => {
                Expr::IntLit(IntLitExpr::from_ast(int_lit_expr, scope))
            }
            parse::Expr::Identifier(identifier) => {
                Expr::Reference(Reference::from_ast(identifier, scope))
            }
            parse::Expr::FunctionCall(function_call_expr) => Expr::FunctionCall(Box::new(
                FunctionCallExpr::from_ast(*function_call_expr, scope),
            )),
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct Block<S: Stage> {
    pub last_expr: Expr<S>,

    pub span: Span,
}
impl Block<Lowered> {
    fn from_ast(ast: parse::Block, scope: &ScopeStack) -> Block<Lowered> {
        Block {
            last_expr: Expr::from_ast(ast.last_expr, scope),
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
    pub definition: Option<Arc<TypeDefinition>>,

    /// The span of the literal or identifier or expression with that particular type
    pub span: Span,
    /// If this type was the type of an identifier then what was that identifier originally called
    pub identifier_name: Option<InternedString>,
}

/// This represents the original location where the type was defined
#[derive(Debug, PartialEq)]
pub struct TypeDefinition {
    pub value: Ty,

    pub span: Span,
}

impl HirType {
    fn from_ast(ast: parse::Type, scope: &ScopeStack) -> Self {
        match ast {
            parse::Type::Unit(span) => HirType {
                definition: Some(Arc::new(TypeDefinition {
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
pub struct Function<S: Stage> {
    pub name: Identifier,
    pub return_type: HirType,
    pub body: Block<S>,

    pub span: Span,
    /// Only used for error reporting, not required for HIR processing
    pub has_default_return_type: bool,
}

impl Function<Lowered> {
    fn from_ast(ast: parse::Function, scope: &ScopeStack) -> Function<Lowered> {
        let (return_type, has_default_return_type) = match ast.signature.return_type {
            Some(ty) => (HirType::from_ast(ty, scope), false),
            None => (
                HirType {
                    definition: Some(Arc::new(TypeDefinition {
                        value: Ty::Unit,
                        // unit type is builtin
                        span: Span::builtin(),
                    })),
                    span: Span::new(ast.signature.args.span.end, ast.signature.args.span.end + 1),
                    identifier_name: None,
                },
                true,
            ),
        };

        Self {
            name: ast.name,
            return_type,
            has_default_return_type,
            body: Block::from_ast(ast.body, scope),
            span: ast.span,
        }
    }
}

/// This is the High-level Intermediate Representation of a Birdsong program
#[derive(Debug, PartialEq)]
pub struct Hir<S: Stage> {
    pub functions: Vec<Function<S>>,

    pub span: Span,
}

impl Hir<Lowered> {
    pub fn from_ast(ast: Ast, scope: &ScopeStack) -> Hir<Lowered> {
        Self {
            functions: ast
                .functions
                .into_iter()
                .map(|function| {
                    let function = Function::from_ast(function, scope);

                    scope.push_reference(
                        function.name.value,
                        function
                            .return_type
                            .definition
                            .as_ref()
                            .map(|definition| {
                                ReferenceDefinition::FunctionDefinition(Arc::clone(definition))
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
