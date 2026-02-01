use std::sync::Arc;

use boxcar::Vec as ConcurrentVec;
use lasso::ThreadedRodeo;

use crate::{
    Scope,
    hir::{self, FuncSignature, ReferenceInfoSource, TyKind},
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

impl hir::RootScope {
    pub fn standard_library(interner: Arc<ThreadedRodeo>) -> Self {
        Self {
            builtin_types: [(
                interner.get_or_intern("int"),
                hir::Ty {
                    kind: TyKind::Int,
                    // int type is builtin
                    span: Span::builtin(),
                },
            )],
            builtin_references: [(
                interner.get_or_intern("add"),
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
                ReferenceInfoSource::Function,
            )],
        }
    }
}
