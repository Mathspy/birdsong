use std::sync::Arc;

use papaya::HashMap;

use crate::{
    lex::InternedString,
    parse::{self, Ast, Identifier},
    span::Span,
    ty::Ty,
};

#[derive(Debug, Default)]
pub struct Scope {
    pub types: HashMap<InternedString, Arc<TypeDefinition>>,
    pub references: HashMap<InternedString, Arc<ReferenceDefinition>>,
}

#[derive(Debug)]
pub struct ScopeStackNode {
    previous: Option<ScopeStack>,
    current: Scope,
}

#[derive(Debug)]
pub struct ScopeStack {
    node: Arc<ScopeStackNode>,
}

struct ScopeStackIter<'a> {
    inner: Option<&'a ScopeStack>,
}

impl<'a> Iterator for ScopeStackIter<'a> {
    type Item = &'a Scope;

    fn next(&mut self) -> Option<Self::Item> {
        let inner = self.inner?;

        self.inner = inner.node.previous.as_ref();

        Some(&inner.node.current)
    }
}

impl ScopeStack {
    pub fn new(root: Scope) -> Self {
        Self {
            node: Arc::new(ScopeStackNode {
                previous: None,
                current: root,
            }),
        }
    }

    fn iter(&self) -> ScopeStackIter<'_> {
        ScopeStackIter { inner: Some(self) }
    }

    /// Indicates entering a new scope
    fn enter(&self) -> Self {
        Self {
            node: Arc::new(ScopeStackNode {
                previous: Some(ScopeStack {
                    node: Arc::clone(&self.node),
                }),
                current: Scope::default(),
            }),
        }
    }

    fn get_type(&self, identifier: InternedString) -> Option<Arc<TypeDefinition>> {
        self.iter().find_map(|scope| {
            scope
                .types
                .get(&identifier, &scope.types.guard())
                .map(Arc::clone)
        })
    }

    pub fn get_reference(&self, identifier: InternedString) -> Option<Arc<ReferenceDefinition>> {
        self.iter().find_map(|scope| {
            scope
                .references
                .get(&identifier, &scope.references.guard())
                .map(Arc::clone)
        })
    }

    pub fn push_reference(&self, identifier: InternedString, definition: ReferenceDefinition) {
        self.node
            .current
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

/// This error means that the definition was in fact found but it itself
/// contained a reference error, this can occur in cases like this one:
///
/// ```birdsong
/// fn add_5(num: intz) -> int {
///   add(5, num)
/// }
///
/// fn other() -> int {
///   add_5(4)
/// }
/// ```
///
/// As you can see above add_5 refers to something that we were able to find. However we can't
/// tell what the type of add_5 actually is because inside of it is an invalid reference (`intz`;
/// a typo). Type checking should report this error when it checks the function itself (`add_5`) so
/// elsewhere this error can be safely ignored
#[derive(Debug, PartialEq)]
pub struct ReferenceErrorInDefinition;

impl From<ReferenceErrorInDefinition> for () {
    fn from(_: ReferenceErrorInDefinition) -> Self {}
}

// TODO: I am starting to wonder if the different types of definitions will ever matter...
#[derive(Debug, PartialEq)]
pub enum ReferenceDefinition {
    FunctionDefinition(Result<Arc<TypeDefinition>, ReferenceErrorInDefinition>),
    ArgumentDefinition(Arc<TypeDefinition>),
}

impl ReferenceDefinition {
    pub fn as_type_definition(&self) -> Result<&TypeDefinition, ReferenceErrorInDefinition> {
        match self {
            ReferenceDefinition::FunctionDefinition(type_definition) => match *type_definition {
                Ok(ref x) => Ok(x.as_ref()),
                Err(_) => Err(ReferenceErrorInDefinition),
            },
            ReferenceDefinition::ArgumentDefinition(type_definition) => Ok(type_definition),
        }
    }
}

pub trait Stage {
    type ReferenceDefinition: std::fmt::Debug + PartialEq + Clone;
    type TypeDefinition: std::fmt::Debug + PartialEq + Clone;
    type Type: std::fmt::Debug + PartialEq + Clone;
}

#[derive(Debug, Clone)]
pub struct Lowered;

impl Stage for Lowered {
    /// A reference or type without a definition means we couldn't locate the identifier that was
    /// referring to it, which is an error. However, we delay resolving the error to type checking
    /// phase to be resolved with the rest of the type checking errors.
    ///
    /// This leaves lowering to be an errorless stage
    type ReferenceDefinition = Option<Arc<ReferenceDefinition>>;
    type TypeDefinition = Option<Arc<TypeDefinition>>;
    type Type = ();
}

#[derive(Debug, Clone)]
pub struct Typed;

impl Stage for Typed {
    type ReferenceDefinition = Arc<ReferenceDefinition>;
    type TypeDefinition = Arc<TypeDefinition>;
    type Type = Ty;
}

#[derive(Debug, PartialEq, Clone)]
pub struct Reference<S: Stage> {
    pub definition: S::ReferenceDefinition,
    // TODO: Is this useful? `definition` already contains the type.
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
pub struct HirType<S: Stage> {
    pub definition: S::TypeDefinition,

    /// The span of the literal or identifier or expression with that particular type
    pub span: Span,
    /// If this type was the type of an identifier then what was that identifier called (i.e `int`)
    /// and if it's not the type of an identifier than which builtin that's not an identifier is it
    /// (i.e `()`)
    pub identifier_or_builtin: Result<InternedString, &'static str>,
}

/// This represents the original location where the type was defined
#[derive(Debug, PartialEq)]
pub struct TypeDefinition {
    pub value: Ty,

    pub span: Span,
}

impl HirType<Lowered> {
    fn from_ast(ast: parse::Type, scope: &ScopeStack) -> Self {
        match ast {
            parse::Type::Unit(span) => HirType {
                definition: Some(Arc::new(TypeDefinition {
                    value: Ty::Unit,
                    // unit type is builtin
                    span: Span::builtin(),
                })),
                span,
                identifier_or_builtin: Err("()"),
            },
            parse::Type::Ident(Identifier { value, span }) => {
                let definition = scope.get_type(value);

                HirType {
                    definition,
                    span,
                    identifier_or_builtin: Ok(value),
                }
            }
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct FunctionArgument<S: Stage> {
    pub identifier: Identifier,
    pub ty: HirType<S>,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub struct FunctionArguments<S: Stage> {
    pub items: Vec<FunctionArgument<S>>,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub struct FunctionSignature<S: Stage> {
    pub args: FunctionArguments<S>,
    pub return_type: HirType<S>,

    pub span: Span,
    /// Only used for error reporting, not required for HIR processing
    pub has_default_return_type: bool,
}

#[derive(Debug, PartialEq)]
pub struct Function<S: Stage> {
    pub name: Identifier,
    pub signature: FunctionSignature<S>,
    pub body: Block<S>,

    pub span: Span,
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
                    identifier_or_builtin: Err("()"),
                },
                true,
            ),
        };

        let function_scope = scope.enter();

        let args = ast
            .signature
            .args
            .items
            .into_iter()
            .map(|item| {
                let ty = HirType::from_ast(item.ty, scope);

                if let Some(definition) = &ty.definition {
                    function_scope.push_reference(
                        item.ident.value,
                        ReferenceDefinition::ArgumentDefinition(Arc::clone(definition)),
                    );
                }

                FunctionArgument {
                    identifier: item.ident,
                    ty,
                    span: item.span,
                }
            })
            .collect::<Vec<_>>();

        Self {
            name: ast.name,
            signature: FunctionSignature {
                args: FunctionArguments {
                    items: args,
                    span: ast.signature.args.span,
                },
                return_type,
                span: ast.signature.span,
                has_default_return_type,
            },
            body: Block::from_ast(ast.body, &function_scope),
            span: ast.span,
        }
    }

    fn to_type_definition(&self) -> Result<Arc<TypeDefinition>, ReferenceErrorInDefinition> {
        let ty = self
            .signature
            .args
            .items
            .iter()
            .rev()
            .rfold(
                self.signature
                    .return_type
                    .definition
                    .as_ref()
                    .map(|definition| definition.value.clone()),
                |return_type, arg| match (return_type, &arg.ty.definition) {
                    (Some(return_type), Some(arg)) => Some(Ty::Fn(crate::ty::FuncSignature {
                        arg: Box::new(arg.value.clone()),
                        return_type: Box::new(return_type),
                    })),
                    _ => None,
                },
            )
            .ok_or(ReferenceErrorInDefinition)?;

        Ok(Arc::new(TypeDefinition {
            value: ty,
            span: Span::new(self.name.span.start, self.signature.span.end),
        }))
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
                        ReferenceDefinition::FunctionDefinition(function.to_type_definition()),
                    );

                    function
                })
                .collect(),
            span: ast.span,
        }
    }
}
