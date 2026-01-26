mod ecma_generate;
mod hir;
mod lex;
mod parse;
mod span;
mod standard_library;
mod type_check;

use crate::{
    ecma_generate::generate_ecma,
    hir::{Hir, HirIdentifier, HirParseType},
    lex::{InternedString, Lexer},
    parse::{ParseError, Parser},
    standard_library::Func,
    type_check::{Ty, TypeError, type_check_function},
};
use std::{collections::HashMap, fmt, sync::Arc};

use boxcar::Vec as ConcurrentVec;
use lasso::ThreadedRodeo;
use miette::Diagnostic;

#[derive(Debug)]
enum CompileErrorKind {
    Parse(ParseError),
    Type(TypeError),
}

#[derive(Debug)]
pub struct CompileError {
    source: String,
    kind: CompileErrorKind,
}
impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            CompileErrorKind::Parse(parse_error_kind) => parse_error_kind.fmt(f),
            CompileErrorKind::Type(type_error) => type_error.fmt(f),
        }
    }
}
impl std::error::Error for CompileError {}
impl Diagnostic for CompileError {
    fn source_code(&self) -> Option<&dyn miette::SourceCode> {
        Some(&self.source)
    }

    fn labels(&self) -> Option<Box<dyn Iterator<Item = miette::LabeledSpan> + '_>> {
        match &self.kind {
            CompileErrorKind::Parse(parse_error_kind) => parse_error_kind.labels(),
            CompileErrorKind::Type(type_error) => type_error.labels(),
        }
    }
}

#[derive(Clone)]
pub struct Scope {
    functions: Arc<HashMap<InternedString, Func>>,
    types: Arc<HashMap<InternedString, Ty>>,

    visted_builtin_functions: Arc<ConcurrentVec<Func>>,
    interner: Arc<ThreadedRodeo>,
}

impl Scope {
    fn get_func(&self, name: InternedString) -> Option<Func> {
        self.functions.get(&name).copied()
    }

    fn mark_visited_function(&self, func: &Func) {
        self.visted_builtin_functions.push(*func);
    }

    fn get_type(&self, return_type: &HirParseType) -> Option<Ty> {
        match return_type {
            HirParseType::Unit(_) => Some(Ty::Unit),
            HirParseType::Ident(HirIdentifier { value, .. }) => self.types.get(value).cloned(),
        }
    }
}

pub fn compile_to_ecma(source: &str) -> Result<String, Vec<CompileError>> {
    let interner = Arc::new(ThreadedRodeo::new());
    let lexer = Lexer::new(source, Arc::clone(&interner));
    let tokens = lexer.lex();
    let ast = Parser::new(&tokens).parse_program().map_err(|kind| {
        kind.into_iter()
            .map(|kind| CompileError {
                source: source.to_owned(),
                kind: CompileErrorKind::Parse(kind),
            })
            .collect::<Vec<_>>()
    })?;
    let hir = Hir::from_ast(ast);
    let env = Scope::standard_library(interner);
    hir.functions
        .iter()
        .try_for_each(|function| type_check_function(function, &env))
        .map_err(|errors| {
            errors
                .into_iter()
                .map(|error| CompileError {
                    source: source.to_owned(),
                    kind: CompileErrorKind::Type(error),
                })
                .collect::<Vec<_>>()
        })?;

    Ok(generate_ecma(hir, env))
}
