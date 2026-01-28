use std::sync::Arc;

use boxcar::Vec as ConcurrentVec;
use lasso::ThreadedRodeo;
use papaya::HashMap;

use crate::{
    Scope,
    hir::{self, TypeInfo},
    span::Span,
    ty::{EffectId, FuncSignature, Ty},
};

impl Scope {
    pub fn standard_library(interner: Arc<ThreadedRodeo>) -> Self {
        Self {
            visted_builtin_functions: Arc::new(ConcurrentVec::new()),
            interner,
        }
    }
}

impl hir::ScopeStack {
    pub fn standard_library(interner: Arc<ThreadedRodeo>) -> Self {
        hir::ScopeStack::new(hir::Scope {
            types: HashMap::from([(
                interner.get_or_intern("int"),
                Arc::new(hir::TypeInfo {
                    value: Ty::Int,
                    // int type is builtin
                    span: Span::builtin(),
                }),
            )]),
            effects: HashMap::new(),
            references: HashMap::from([(
                interner.get_or_intern("add"),
                Arc::new(hir::ReferenceInfo::FunctionDefinition(Ok(Arc::new(
                    TypeInfo {
                        value: Ty::Fn(FuncSignature {
                            arg: Box::new(Ty::Int),
                            return_type: Box::new(Ty::Fn(FuncSignature {
                                arg: Box::new(Ty::Int),
                                return_type: Box::new(Ty::Int),
                                effect: EffectId::total(),
                            })),
                            effect: EffectId::total(),
                        }),
                        // add function's definition is builtin
                        span: Span::builtin(),
                    },
                )))),
            )]),
        })
    }
}
