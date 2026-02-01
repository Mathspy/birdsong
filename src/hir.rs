use std::sync::{Arc, atomic::AtomicUsize};

use boxcar::Vec as ConcurrentVec;
use papaya::HashMap;

use crate::{
    lex::InternedString,
    parse::{self, Ast, Identifier},
    span::Span,
};

pub struct RootScope {
    pub builtin_types: [(InternedString, Ty); 1],
    pub builtin_references: [(InternedString, Ty, ReferenceInfoSource); 1],
}

#[derive(Debug, Default)]
struct Scope {
    pub types: HashMap<InternedString, TypeId>,
    pub effects: HashMap<InternedString, EffectId>,
    pub references: HashMap<InternedString, ReferenceInfo>,
}

#[derive(Debug)]
pub struct ScopeStackNode {
    previous: Option<ScopeStack>,
    current: Scope,
}

/// This is a stack with data sharing that tracks scopes during AST lowering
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

/// The context needed to lower the AST into an HIR
#[derive(Debug)]
struct AstLoweringContext {
    stack: ScopeStack,

    types: Arc<ConcurrentVec<Ty>>,
    next_effect_id: Arc<AtomicUsize>,
}

impl AstLoweringContext {
    fn new(root: Scope, types: ConcurrentVec<Ty>) -> Self {
        Self {
            stack: ScopeStack {
                node: Arc::new(ScopeStackNode {
                    previous: None,
                    current: root,
                }),
            },
            types: Arc::new(types),
            next_effect_id: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn end(self) -> Arc<ConcurrentVec<Ty>> {
        self.types
    }

    fn iter_stack(&self) -> ScopeStackIter<'_> {
        ScopeStackIter {
            inner: Some(&self.stack),
        }
    }

    /// Indicates entering a new scope
    fn enter(&self) -> Self {
        Self {
            stack: ScopeStack {
                node: Arc::new(ScopeStackNode {
                    previous: Some(ScopeStack {
                        node: Arc::clone(&self.stack.node),
                    }),
                    current: Scope::default(),
                }),
            },
            types: Arc::clone(&self.types),
            next_effect_id: Arc::clone(&self.next_effect_id),
        }
    }

    fn push_type(&self, info: Ty) -> TypeId {
        TypeId(self.types.push(info))
    }

    fn get_type(&self, identifier: InternedString) -> Option<TypeId> {
        self.iter_stack()
            .find_map(|scope| scope.types.get(&identifier, &scope.types.guard()).copied())
    }

    fn get_effect(&self, identifier: InternedString) -> Option<EffectId> {
        self.iter_stack().find_map(|scope| {
            scope
                .effects
                .get(&identifier, &scope.effects.guard())
                .copied()
        })
    }

    fn new_effect(&self, identifier: InternedString) -> EffectId {
        let id = EffectId::new(
            self.next_effect_id
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        );
        self.stack.node.current.effects.pin().insert(identifier, id);

        id
    }

    pub fn get_reference(&self, identifier: InternedString) -> Option<ReferenceInfo> {
        self.iter_stack().find_map(|scope| {
            scope
                .references
                .get(&identifier, &scope.references.guard())
                .copied()
        })
    }

    pub fn push_reference(&self, identifier: InternedString, info: ReferenceInfo) {
        self.stack
            .node
            .current
            .references
            .pin()
            .insert(identifier, info);
    }
}

#[derive(Debug, PartialEq)]
pub struct IntLitExpr {
    pub value: i64,

    pub span: Span,
}
impl IntLitExpr {
    fn from_ast(ast: parse::IntLitExpr, _context: &AstLoweringContext) -> IntLitExpr {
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
    fn from_ast(ast: parse::UnitLitExpr, _context: &AstLoweringContext) -> UnitLitExpr {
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
#[derive(Debug, PartialEq, Clone, Copy)]
pub struct ReferenceErrorInDefinition;

impl From<ReferenceErrorInDefinition> for () {
    fn from(_: ReferenceErrorInDefinition) -> Self {}
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum ReferenceInfoSource {
    Function,
    EffectOperation,
    Argument,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub struct ReferenceInfo {
    pub ty: Result<TypeId, ReferenceErrorInDefinition>,
    pub _source: ReferenceInfoSource,
}

pub trait Stage {
    type ReferenceInfo: std::fmt::Debug + PartialEq + Clone;
    type TypeInfo: std::fmt::Debug + PartialEq + Clone;
    type Type: std::fmt::Debug + Clone;
    type Effect: std::fmt::Debug + PartialEq;
}

#[derive(Debug, Clone)]
pub enum Lowered {}

impl Stage for Lowered {
    /// A reference or type without info means we couldn't locate the identifier that was referring
    /// to it, which is an error. However, we delay resolving the error to type checking phase to be
    /// resolved with the rest of the type checking errors.
    ///
    /// This leaves lowering to be an errorless stage
    type ReferenceInfo = Option<ReferenceInfo>;
    type TypeInfo = Option<TypeId>;
    type Type = ();
    // TODO: Better error please
    type Effect = Result<Effect, ()>;
}

#[derive(Debug, Clone)]
pub enum Typed {}

impl Stage for Typed {
    type ReferenceInfo = ReferenceInfo;
    type TypeInfo = TypeId;
    type Type = Ty;
    type Effect = Effect;
}

#[derive(Debug, PartialEq, Clone)]
pub struct Reference<S: Stage> {
    pub info: S::ReferenceInfo,
    // TODO: Is this useful? `info` already contains the type.
    pub ty: S::Type,

    pub identifier: Identifier,
}

impl Reference<Lowered> {
    fn from_ast(ast: Identifier, context: &AstLoweringContext) -> Reference<Lowered> {
        Reference {
            info: context.get_reference(ast.value),
            ty: (),
            identifier: ast,
        }
    }
}

#[derive(Debug)]
pub struct FunctionCallExpr<S: Stage> {
    pub callee: Expr<S>,
    pub args: Vec<Expr<S>>,
    pub ty: S::Type,

    pub span: Span,
}
impl FunctionCallExpr<Lowered> {
    fn from_ast(
        ast: parse::FunctionCallExpr,
        context: &AstLoweringContext,
    ) -> FunctionCallExpr<Lowered> {
        let args = if ast.args.is_empty() {
            vec![Expr::UnitLit(UnitLitExpr {
                span: ast.callee.span(),
            })]
        } else {
            ast.args
                .into_iter()
                .map(|arg| Expr::from_ast(arg, context))
                .collect()
        };

        FunctionCallExpr {
            callee: Expr::from_ast(ast.callee, context),
            args,
            ty: (),
            span: ast.span,
        }
    }
}

#[derive(Debug)]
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
            &Expr::UnitLit(UnitLitExpr { span }) => Ty {
                kind: TyKind::Unit,
                span,
            },
            &Expr::IntLit(IntLitExpr { span, .. }) => Ty {
                kind: TyKind::Int,
                span,
            },
            Expr::Reference(hir_reference) => hir_reference.ty.clone(),
            Expr::FunctionCall(hir_function_call_expr) => hir_function_call_expr.ty.clone(),
        }
    }
}

impl Expr<Lowered> {
    fn from_ast(ast: parse::Expr, context: &AstLoweringContext) -> Expr<Lowered> {
        match ast {
            parse::Expr::UnitLit(unit_lit_expr) => {
                Expr::UnitLit(UnitLitExpr::from_ast(unit_lit_expr, context))
            }
            parse::Expr::IntLit(int_lit_expr) => {
                Expr::IntLit(IntLitExpr::from_ast(int_lit_expr, context))
            }
            parse::Expr::Identifier(identifier) => {
                Expr::Reference(Reference::from_ast(identifier, context))
            }
            parse::Expr::FunctionCall(function_call_expr) => Expr::FunctionCall(Box::new(
                FunctionCallExpr::from_ast(*function_call_expr, context),
            )),
        }
    }
}

#[derive(Debug)]
pub enum Stmt<S: Stage> {
    ExprStmt(Expr<S>),
}
impl Stmt<Lowered> {
    fn from_ast(ast: parse::Stmt, context: &AstLoweringContext) -> Stmt<Lowered> {
        match ast {
            parse::Stmt::ExprStmt(expr) => Stmt::ExprStmt(Expr::from_ast(expr, context)),
        }
    }
}

#[derive(Debug)]
pub struct Block<S: Stage> {
    pub stmts: Vec<Stmt<S>>,
    pub last_expr: Expr<S>,

    pub span: Span,
}
impl Block<Lowered> {
    fn from_ast(ast: parse::Block, context: &AstLoweringContext) -> Block<Lowered> {
        Block {
            stmts: ast
                .stmts
                .into_iter()
                .map(|stmt| Stmt::from_ast(stmt, context))
                .collect(),
            last_expr: Expr::from_ast(ast.last_expr, context),
            span: ast.span,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FuncSignature {
    pub arg: Box<Ty>,
    pub return_type: Box<Ty>,
    pub effect: EffectId,
}

/// Currently includes built in types only
#[derive(Clone, Debug, PartialEq)]
pub enum TyKind {
    Unit,
    Int,
    Fn {
        sig: FuncSignature,
        is_effect_operation: bool,
    },
}

#[derive(Clone, Debug)]
pub struct Ty {
    pub kind: TyKind,
    pub span: Span,
}

impl PartialEq for Ty {
    fn eq(&self, other: &Self) -> bool {
        self.kind == other.kind
    }
}

#[derive(Debug, PartialEq)]
pub struct HirType<S: Stage> {
    pub info: S::TypeInfo,

    /// The span of the literal or identifier or expression with that particular type
    pub span: Span,
    /// If this type was the type of an identifier then what was that identifier called (i.e `int`)
    /// and if it's not the type of an identifier than which builtin that's not an identifier is it
    /// (i.e `()`)
    pub identifier_or_builtin: Result<InternedString, &'static str>,
}

// TODO: the field in this is only public temporarily
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeId(pub usize);

impl TypeId {
    fn unit() -> TypeId {
        TypeId(0)
    }
}

impl HirType<Lowered> {
    fn from_ast(ast: parse::Type, context: &AstLoweringContext) -> Self {
        match ast {
            parse::Type::Unit(span) => HirType {
                info: Some(TypeId::unit()),
                span,
                identifier_or_builtin: Err("()"),
            },
            parse::Type::Ident(Identifier { value, span }) => {
                let info = context.get_type(value);

                HirType {
                    info,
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

#[derive(Debug, PartialEq, Eq, Clone, Copy, Hash)]
pub struct EffectId(pub usize);

impl EffectId {
    pub fn new(hash: usize) -> EffectId {
        EffectId(hash)
    }

    pub fn total() -> EffectId {
        EffectId(usize::MAX)
    }

    pub fn is_total(&self) -> bool {
        self.0 == usize::MAX
    }
}

#[derive(Clone, Debug)]
pub struct Effect {
    pub id: EffectId,
    pub identifier: Identifier,
}

impl PartialEq for Effect {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for Effect {}

#[derive(Debug, PartialEq, Clone)]
pub enum EffectKind<S: Stage> {
    Total(Span),
    NonTotal(S::Effect),
}

#[derive(Debug, PartialEq)]
pub struct FunctionSignature<S: Stage> {
    pub args: FunctionArguments<S>,
    pub return_type: HirType<S>,
    pub effect: EffectKind<S>,

    pub span: Span,
    /// Only used for error reporting, not required for HIR processing
    pub has_default_return_type: bool,
}

impl FunctionSignature<Lowered> {
    fn from_ast(
        ast: parse::FunctionSignature,
        context: &AstLoweringContext,
    ) -> FunctionSignature<Lowered> {
        let (return_type, has_default_return_type) = match ast.return_type {
            Some(ty) => (HirType::from_ast(ty, context), false),
            None => (
                HirType {
                    info: Some(TypeId::unit()),
                    span: Span::new(ast.args.span.end, ast.args.span.end + 1),
                    identifier_or_builtin: Err("()"),
                },
                true,
            ),
        };

        let args = ast
            .args
            .items
            .into_iter()
            .map(|item| {
                let ty = HirType::from_ast(item.ty, context);

                if let Some(id) = &ty.info {
                    context.push_reference(
                        item.ident.value,
                        ReferenceInfo {
                            ty: Ok(*id),
                            _source: ReferenceInfoSource::Argument,
                        },
                    );
                }

                FunctionArgument {
                    identifier: item.ident,
                    ty,
                    span: item.span,
                }
            })
            .collect::<Vec<_>>();

        let effect = match ast.effect {
            Some(parse::Effect::Ident(ident)) => EffectKind::NonTotal(
                context
                    .get_effect(ident.value)
                    .map(|id| Effect {
                        id,
                        identifier: ident,
                    })
                    .ok_or(()),
            ),
            Some(parse::Effect::Total(span)) => EffectKind::Total(span),
            None => EffectKind::Total(Span::new(return_type.span.end, return_type.span.end + 1)),
        };

        FunctionSignature {
            args: FunctionArguments {
                items: args,
                span: ast.args.span,
            },
            return_type,
            effect,
            span: ast.span,
            has_default_return_type,
        }
    }

    fn as_ty(
        &self,
        types: &ConcurrentVec<Ty>,
        is_effect_operation: bool,
    ) -> Result<Ty, ReferenceErrorInDefinition> {
        let return_type = types[self
            .return_type
            .info
            .as_ref()
            .ok_or(ReferenceErrorInDefinition)?
            .0]
            .clone();

        if self.args.items.is_empty() {
            return Ok(Ty {
                kind: TyKind::Fn {
                    is_effect_operation,
                    sig: FuncSignature {
                        arg: Box::new(Ty {
                            kind: TyKind::Unit,
                            span: self.return_type.span,
                        }),
                        return_type: Box::new(return_type),
                        effect: match &self.effect {
                            EffectKind::Total(_) => EffectId::total(),
                            EffectKind::NonTotal(effect) => effect
                                .as_ref()
                                .map(|effect| effect.id)
                                .map_err(|_| ReferenceErrorInDefinition)?,
                        },
                    },
                },
                span: self.span,
            });
        }

        let mut ty = return_type;
        for (arg_count, arg) in self.args.items.iter().rev().enumerate() {
            match &arg.ty.info {
                Some(arg) => {
                    let arg_ty = types[arg.0].clone();

                    // Only the last call to an effect operation can be an effect operation
                    //
                    // Meaning currying an effect operation itself is just like calling any regular
                    // old function until the last parameter is supplied
                    let (is_effect_operation, effect) = if arg_count == 0 {
                        (
                            is_effect_operation,
                            match &self.effect {
                                EffectKind::Total(_) => EffectId::total(),
                                EffectKind::NonTotal(effect) => effect
                                    .as_ref()
                                    .map(|effect| effect.id)
                                    .map_err(|_| ReferenceErrorInDefinition)?,
                            },
                        )
                    } else {
                        (false, EffectId::total())
                    };

                    ty = Ty {
                        span: arg_ty.span,
                        kind: TyKind::Fn {
                            is_effect_operation,
                            sig: FuncSignature {
                                arg: Box::new(arg_ty),
                                return_type: Box::new(ty),
                                effect,
                            },
                        },
                    };
                }
                None => return Err(ReferenceErrorInDefinition),
            };
        }

        Ok(ty)
    }
}

#[derive(Debug)]
pub struct Function<S: Stage> {
    pub name: Identifier,
    pub signature: FunctionSignature<S>,
    pub body: Block<S>,

    pub span: Span,
}

impl Function<Lowered> {
    fn from_ast(ast: parse::Function, context: &AstLoweringContext) -> Function<Lowered> {
        let function_scope = context.enter();

        let signature = FunctionSignature::from_ast(ast.signature, &function_scope);

        Self {
            name: ast.name,
            signature,
            body: Block::from_ast(ast.body, &function_scope),
            span: ast.span,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct EffectOperation<S: Stage> {
    pub name: Identifier,
    pub signature: FunctionSignature<S>,

    pub span: Span,
}

#[derive(Debug, PartialEq)]
pub struct EffectDefinition<S: Stage> {
    pub id: EffectId,
    pub hash: u64,
    pub name: Identifier,
    pub operation: EffectOperation<S>,

    pub span: Span,
}

impl EffectDefinition<Lowered> {
    fn from_ast(
        ast: parse::EffectDefinition,
        context: &AstLoweringContext,
    ) -> EffectDefinition<Lowered> {
        use std::hash::{DefaultHasher, Hash, Hasher};

        let mut hasher = DefaultHasher::new();
        ast.hash(&mut hasher);
        let hash = hasher.finish();

        let id = context.new_effect(ast.name.value);

        // FunctionSignature::from_ast expects to be one scope deeper so it may add the arguments
        // to the scope but we don't really care about those so we just pass in this useless scope and drop
        // it later
        let useless_scope = context.enter();

        let signature = FunctionSignature {
            effect: EffectKind::NonTotal(Ok(Effect {
                id,
                identifier: ast.name,
            })),
            ..FunctionSignature::from_ast(ast.operation.signature, &useless_scope)
        };

        context.push_reference(
            ast.operation.name.value,
            ReferenceInfo {
                ty: signature
                    .as_ty(&context.types, true)
                    .map(|ty| context.push_type(ty)),
                _source: ReferenceInfoSource::EffectOperation,
            },
        );

        EffectDefinition {
            id,
            hash,
            name: ast.name,
            operation: EffectOperation {
                name: ast.operation.name,
                signature,
                span: ast.span,
            },
            span: ast.span,
        }
    }
}

/// This is the High-level Intermediate Representation of a Birdsong program
#[derive(Debug)]
pub struct Hir<S: Stage> {
    pub types: Arc<[Ty]>,

    pub effects: Vec<EffectDefinition<S>>,
    pub functions: Vec<Function<S>>,

    pub span: Span,
}

impl Hir<Lowered> {
    pub fn from_ast(ast: Ast, root: RootScope) -> Hir<Lowered> {
        // We create the iterator from builtin types so that their ids can be known and stable
        let types = [Ty {
            kind: TyKind::Unit,
            span: Span::builtin(),
        }]
        .into_iter()
        .collect::<ConcurrentVec<_>>();

        let root = Scope {
            types: root
                .builtin_types
                .into_iter()
                .map(|(ident, info)| {
                    let index = types.push(info);
                    (ident, TypeId(index))
                })
                .collect::<HashMap<InternedString, TypeId>>(),
            effects: HashMap::new(),
            references: root
                .builtin_references
                .into_iter()
                .map(|(ident, ty, source)| {
                    let index = types.push(ty);

                    (
                        ident,
                        ReferenceInfo {
                            ty: Ok(TypeId(index)),
                            _source: source,
                        },
                    )
                })
                .collect(),
        };

        let context = AstLoweringContext::new(root, types);

        let effects = ast
            .effects
            .into_iter()
            .map(|effect| EffectDefinition::from_ast(effect, &context))
            .collect();

        let functions = ast
            .functions
            .into_iter()
            .map(|function| {
                let function = Function::from_ast(function, &context);

                context.push_reference(
                    function.name.value,
                    ReferenceInfo {
                        ty: function
                            .signature
                            .as_ty(&context.types, false)
                            .map(|ty| context.push_type(ty)),
                        _source: ReferenceInfoSource::Function,
                    },
                );

                function
            })
            .collect();

        let type_definitions = Arc::into_inner(context.end())
            .expect("TODO")
            .into_iter()
            .collect::<Arc<[Ty]>>();

        Self {
            types: type_definitions,
            effects,
            functions,
            span: ast.span,
        }
    }
}
