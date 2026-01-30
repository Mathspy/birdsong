use std::sync::Arc;

use boxcar::Vec as ConcurrentVec;
use lasso::ThreadedRodeo;
use papaya::HashMap;

use crate::{
    Scope,
    hir::{self, TypeId},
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

impl hir::OLDScope {
    pub fn standard_library(interner: Arc<ThreadedRodeo>) -> Self {
        Self {
            types: [
                (
                    interner.get_or_intern("int"),
                    hir::TypeInfo {
                        value: Ty::Int,
                        // int type is builtin
                        span: Span::builtin(),
                    },
                ),
                (
                    // This is nonsense. This type doesn't have an identifier and this is the main
                    // cause of my confusion for so long. Types don't have to have an identifier AT ALL
                    interner.get_or_intern("TODO"),
                    hir::TypeInfo {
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
                ),
            ],
            effects: HashMap::new(),
            references: HashMap::from([(
                interner.get_or_intern("add"),
                Arc::new(hir::ReferenceInfo::FunctionDefinition(Ok(TypeId(2)))),
            )]),
        }
    }
}
