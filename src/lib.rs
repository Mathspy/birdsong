mod ecma_generate;
mod hir;
mod lex;
mod parse;
mod span;
mod standard_library;
mod ty;
mod type_check;

use crate::{
    ecma_generate::generate_ecma,
    hir::Hir,
    lex::{InternedString, Lexer},
    parse::{ParseError, Parser},
    type_check::{TypeError, type_check_function},
};
use std::{fmt, sync::Arc};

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
    interner: Arc<ThreadedRodeo>,
    kind: CompileErrorKind,
}
impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            CompileErrorKind::Parse(parse_error_kind) => parse_error_kind.fmt(f),
            CompileErrorKind::Type(type_error) => {
                type_error.display(Arc::clone(&self.interner)).fmt(f)
            }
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
    visted_builtin_functions: Arc<ConcurrentVec<String>>,
    interner: Arc<ThreadedRodeo>,
}

impl Scope {
    fn mark_visited_function(&self, func: InternedString) {
        self.visted_builtin_functions
            .push(self.interner.resolve(&func).to_owned());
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
                interner: Arc::clone(&interner),
                kind: CompileErrorKind::Parse(kind),
            })
            .collect::<Vec<_>>()
    })?;
    let hir = Hir::from_ast(ast, hir::OLDScope::standard_library(Arc::clone(&interner)));
    let env = Scope::standard_library(Arc::clone(&interner));
    let functions = hir
        .functions
        .into_iter()
        .map(|function| type_check_function(function, &hir.types))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|errors| {
            errors
                .into_iter()
                .map(|error| CompileError {
                    source: source.to_owned(),
                    interner: Arc::clone(&interner),
                    kind: CompileErrorKind::Type(error),
                })
                .collect::<Vec<_>>()
        })?;

    Ok(generate_ecma(
        Hir {
            types: hir.types,
            functions,
            effects: Vec::new(),
            span: hir.span,
        },
        env,
    ))
}
