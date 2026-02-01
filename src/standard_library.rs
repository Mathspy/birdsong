use std::sync::Arc;

use boxcar::Vec as ConcurrentVec;
use lasso::ThreadedRodeo;
use papaya::HashMap;

use crate::{
    Scope,
    hir::{self, FuncSignature, ReferenceInfoSource, TyKind, TypeId},
    span::Span,
    ty::EffectId,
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
                    hir::Ty {
                        kind: TyKind::Int,
                        // int type is builtin
                        span: Span::builtin(),
                    },
                ),
                (
                    // This is nonsense. This type doesn't have an identifier and this is the main
                    // cause of my confusion for so long. Types don't have to have an identifier AT ALL
                    interner.get_or_intern("TODO"),
                    hir::Ty {
                        kind: TyKind::Fn {
                            is_effect_operation: false,
                            sig: FuncSignature {
                                arg: Box::new(hir::Ty {
                                    kind: TyKind::Int,
                                    // int type is builtin
                                    span: Span::builtin(),
                                }),
                                return_type: Box::new(hir::Ty {
                                    kind: TyKind::Fn {
                                        is_effect_operation: false,
                                        sig: FuncSignature {
                                            arg: Box::new(hir::Ty {
                                                kind: TyKind::Int,
                                                // int type is builtin
                                                span: Span::builtin(),
                                            }),
                                            return_type: Box::new(hir::Ty {
                                                kind: TyKind::Int,
                                                // int type is builtin
                                                span: Span::builtin(),
                                            }),
                                            effect: EffectId::total(),
                                        },
                                    },
                                    span: Span::builtin(),
                                }),
                                effect: EffectId::total(),
                            },
                        },
                        // add function's definition is builtin
                        span: Span::builtin(),
                    },
                ),
            ],
            references: HashMap::from([(
                interner.get_or_intern("add"),
                hir::ReferenceInfo {
                    ty: Ok(TypeId(2)),
                    _source: ReferenceInfoSource::Function,
                },
            )]),
        }
    }
}
