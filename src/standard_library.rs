use std::{collections::HashMap, sync::Arc};

use boxcar::Vec as ConcurrentVec;
use lasso::ThreadedRodeo;

use crate::{
    Scope,
    hir::{self, HirType, HirTypeDefinition},
    span::Span,
    ty::{FuncSignature, Ty},
};

/// Currently includes built in functions only
// TODO: This can be moved to type checking once it's not just standard library functions
#[derive(Clone, Copy)]
pub enum Func {
    Add,
}

impl Func {
    pub fn signature(&self) -> FuncSignature {
        match self {
            Func::Add => FuncSignature {
                arg: Box::new(Ty::Int),
                return_type: Box::new(Ty::Fn(FuncSignature {
                    arg: Box::new(Ty::Int),
                    return_type: Box::new(Ty::Int),
                })),
            },
        }
    }
}

impl Scope {
    pub fn standard_library(interner: Arc<ThreadedRodeo>) -> Self {
        Self {
            functions: Arc::new(HashMap::from([(interner.get_or_intern("add"), Func::Add)])),

            visted_builtin_functions: Arc::new(ConcurrentVec::new()),
            interner,
        }
    }
}

impl hir::ScopeStack {
    pub fn standard_library(interner: Arc<ThreadedRodeo>) -> Self {
        Self {
            stack: vec![hir::Scope {
                types: HashMap::from([(
                    interner.get_or_intern("int"),
                    Arc::new(hir::HirTypeDefinition {
                        value: Ty::Int,
                        // int type is builtin
                        span: Span::builtin(),
                    }),
                )]),
                references: HashMap::from([(
                    interner.get_or_intern("add"),
                    Arc::new(hir::HirReferenceDefinition::FunctionDefinition(HirType {
                        definition: Some(Arc::new(HirTypeDefinition {
                            value: Ty::Fn(FuncSignature {
                                arg: Box::new(Ty::Int),
                                return_type: Box::new(Ty::Fn(FuncSignature {
                                    arg: Box::new(Ty::Int),
                                    return_type: Box::new(Ty::Int),
                                })),
                            }),
                            // add function's definition is builtin
                            span: Span::builtin(),
                        })),
                        // add function's return type is builtin
                        span: Span::builtin(),
                        identifier_name: None,
                    })),
                )]),
            }],
        }
    }
}
