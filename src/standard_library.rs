use std::{collections::HashMap, sync::Arc};

use boxcar::Vec as ConcurrentVec;
use lasso::ThreadedRodeo;

use crate::{Scope, Ty, hir, type_check::FuncSignature};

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
                        inner: hir::HirTypeInner::Int,
                        span: None,
                    }),
                )]),
            }],
        }
    }
}
