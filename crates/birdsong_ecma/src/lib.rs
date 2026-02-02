use std::{
    borrow::Cow,
    collections::BTreeMap,
    fmt::{self, Display, Write},
    iter::{Fuse, Peekable},
};

enum Position {
    NotLast,
    Last,
}

/// Inspired by itertools's WithPosition implementation, taken with the permission of the MIT,
/// Apache-2 licenses
struct WithPosition<I>
where
    I: Iterator,
{
    peekable: Peekable<Fuse<I>>,
}

trait IteratorWithPosition: Iterator + Sized {
    fn with_position(self) -> WithPosition<Self> {
        WithPosition {
            peekable: self.fuse().peekable(),
        }
    }
}

impl<I> Iterator for WithPosition<I>
where
    I: Iterator,
{
    type Item = (Position, I::Item);

    fn next(&mut self) -> Option<Self::Item> {
        let item = self.peekable.next()?;

        match self.peekable.peek() {
            Some(_) => Some((Position::NotLast, item)),
            None => Some((Position::Last, item)),
        }
    }
}

impl<T> IteratorWithPosition for T where T: Iterator {}

struct List<I, T>(I)
where
    I: IntoIterator<Item = T> + Copy,
    T: Display;

impl<I, T> Display for List<I, T>
where
    I: IntoIterator<Item = T> + Copy,
    T: Display,
{
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for item in self.0.into_iter() {
            item.fmt(f)?;
        }

        Ok(())
    }
}

struct CommaSeparatedList<I, T>(I)
where
    I: IntoIterator<Item = T> + Copy,
    T: Display;

impl<I, T> Display for CommaSeparatedList<I, T>
where
    I: IntoIterator<Item = T> + Copy,
    T: Display,
{
    #[inline]
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (position, item) in self.0.into_iter().with_position() {
            item.fmt(f)?;
            if let Position::NotLast = position {
                f.write_char(',')?;
            }
        }

        Ok(())
    }
}

pub struct EcmaAst {
    pub body: Vec<EcmaStatement>,
}

impl Display for EcmaAst {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", List(&self.body))
    }
}

#[derive(Debug)]
pub enum EcmaStatement {
    RawStatement(&'static str),
    ExpressionStatement(Box<EcmaExpressionStatement>),
    ReturnStatement(Box<EcmaReturnStatement>),
    DeclarationStatement(Box<EcmaDeclarationStatement>),
    FunctionStatement(Box<EcmaFunctionStatement>),
}

impl Display for EcmaStatement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // This separates builtins, the main usecase for raw statements, from the rest of the
            // code nicely
            EcmaStatement::RawStatement(raw) => write!(f, "{raw}\n\n"),
            EcmaStatement::ExpressionStatement(ecma_expression_statement) => {
                ecma_expression_statement.fmt(f)
            }
            EcmaStatement::ReturnStatement(ecma_return_statement) => ecma_return_statement.fmt(f),
            EcmaStatement::DeclarationStatement(ecma_declaration_statement) => {
                ecma_declaration_statement.fmt(f)
            }
            EcmaStatement::FunctionStatement(ecma_function_statement) => {
                ecma_function_statement.fmt(f)
            }
        }
    }
}

#[derive(Debug)]
pub struct EcmaExpressionStatement {
    pub expression: EcmaExpression,
}

impl Display for EcmaExpressionStatement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{};", self.expression)
    }
}

#[derive(Debug)]
pub struct EcmaReturnStatement {
    pub argument: Option<EcmaExpression>,
}

impl Display for EcmaReturnStatement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "return ")?;
        if let Some(argument) = &self.argument {
            argument.fmt(f)?;
        }
        write!(f, ";")?;

        Ok(())
    }
}

#[derive(Debug)]
pub enum EcmaDeclarationStatementKind {
    Const,
}

impl Display for EcmaDeclarationStatementKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EcmaDeclarationStatementKind::Const => write!(f, "const"),
        }
    }
}

#[derive(Debug)]
pub struct EcmaDeclarationStatement {
    pub kind: EcmaDeclarationStatementKind,
    pub name: Cow<'static, str>,
    pub value: EcmaExpression,
}

impl Display for EcmaDeclarationStatement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}={};", self.kind, self.name, self.value)
    }
}

#[derive(Debug)]
pub struct EcmaFunctionStatement {
    pub is_generator: bool,
    pub name: Cow<'static, str>,
    pub params: EcmaFormalParameters,
    pub body: Vec<EcmaStatement>,
}

impl Display for EcmaFunctionStatement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "function{gen} {name}({params}){{{body}}}",
            gen = if self.is_generator { "*" } else { "" },
            name = self.name,
            params = CommaSeparatedList(&self.params.items),
            body = List(&self.body)
        )
    }
}

#[derive(Debug)]
pub enum EcmaExpression {
    NullExpression,
    CallExpression(Box<EcmaCallExpression>),
    ArrowFunctionExpression(Box<EcmaArrowFunctionExpression>),
    NumericLiteral(Box<EcmaNumericLiteral>),
    StringLiteral(Box<EcmaStringLiteral>),
    BinaryExpression(Box<EcmaBinaryExpression>),
    IdentifierExpression(Box<EcmaIdentifierExpression>),
    ObjectLiteralExpression(Box<EcmaObjectLiteralExpression>),
    YieldExpression(Box<EcmaYieldExpression>),
}

impl Display for EcmaExpression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EcmaExpression::NullExpression => f.write_str("null"),
            EcmaExpression::CallExpression(ecma_call_expression) => ecma_call_expression.fmt(f),
            EcmaExpression::ArrowFunctionExpression(ecma_arrow_function_expression) => {
                ecma_arrow_function_expression.fmt(f)
            }
            EcmaExpression::NumericLiteral(ecma_numeric_literal) => ecma_numeric_literal.fmt(f),
            EcmaExpression::StringLiteral(ecma_string_literal) => ecma_string_literal.fmt(f),
            EcmaExpression::BinaryExpression(ecma_binary_expression) => {
                ecma_binary_expression.fmt(f)
            }
            EcmaExpression::IdentifierExpression(ecma_identifier_expression) => {
                ecma_identifier_expression.fmt(f)
            }
            EcmaExpression::ObjectLiteralExpression(ecma_object_literal_expression) => {
                ecma_object_literal_expression.fmt(f)
            }
            EcmaExpression::YieldExpression(ecma_yield_expression) => ecma_yield_expression.fmt(f),
        }
    }
}

#[derive(Debug)]
pub struct EcmaCallExpression {
    pub callee: EcmaExpression,
    pub arguments: Vec<EcmaExpression>,
}

impl Display for EcmaCallExpression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Some calls require an extra pair of parentheses for disambiguating
        //
        // For example these two are different things:
        // (x) => console.log(x)("hello")
        // ((x) => console.log(x))("hello")
        let needs_parens = matches!(self.callee, EcmaExpression::ArrowFunctionExpression(_));

        if needs_parens {
            write!(f, "({})", self.callee)?;
        } else {
            write!(f, "{}", self.callee)?;
        }

        write!(f, "({})", CommaSeparatedList(&self.arguments))?;

        Ok(())
    }
}

#[derive(Debug)]
pub struct EcmaArrowFunctionExpression {
    pub params: EcmaFormalParameters,
    pub body: Vec<EcmaStatement>,
}

impl Display for EcmaArrowFunctionExpression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "({})=>{{{}}}",
            CommaSeparatedList(&self.params.items),
            List(&self.body)
        )
    }
}

#[derive(Debug)]
pub struct EcmaFormalParameters {
    pub items: Vec<EcmaFormalParameter>,
}

#[derive(Debug)]
pub struct EcmaFormalParameter {
    pub name: Cow<'static, str>,
}

impl Display for EcmaFormalParameter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.name.fmt(f)
    }
}

#[derive(Debug)]
pub struct EcmaNumericLiteral {
    pub kind: EcmaNumericLiteralKind,
    pub hex: bool,
}

#[derive(Debug)]
pub enum EcmaNumericLiteralKind {
    Int(i64),
}

impl Display for EcmaNumericLiteral {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            EcmaNumericLiteralKind::Int(int) => {
                if self.hex {
                    write!(f, "{int:#x}")
                } else {
                    write!(f, "{int}")
                }
            }
        }
    }
}

#[derive(Debug)]
pub struct EcmaStringLiteral {
    pub value: Cow<'static, str>,
}

impl Display for EcmaStringLiteral {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, r#""{}""#, self.value)
    }
}

#[derive(Debug)]
pub struct EcmaBinaryExpression {
    pub left: EcmaExpression,
    pub operator: EcmaBinaryOperator,
    pub right: EcmaExpression,
}

impl Display for EcmaBinaryExpression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.left.fmt(f)?;
        self.operator.fmt(f)?;
        self.right.fmt(f)?;

        Ok(())
    }
}

#[derive(Debug)]
pub enum EcmaBinaryOperator {
    Addition,
}

impl Display for EcmaBinaryOperator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EcmaBinaryOperator::Addition => write!(f, "+"),
        }
    }
}

#[derive(Debug)]
pub struct EcmaIdentifierExpression {
    pub id: Cow<'static, str>,
}

impl Display for EcmaIdentifierExpression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.id.fmt(f)
    }
}

#[derive(Debug)]
pub struct EcmaObjectLiteralExpression {
    /// We use BTreeMap to perserve the order of the fields otherwise the tests would be erratic
    pub object: BTreeMap<&'static str, EcmaExpression>,
}

impl Display for EcmaObjectLiteralExpression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char('{')?;
        self.object.iter().try_for_each(|(key, value)| {
            write!(f, r#"{key}:"#)?;
            value.fmt(f)?;
            f.write_char(',')?;

            Ok(())
        })?;
        f.write_char('}')?;

        Ok(())
    }
}

#[derive(Debug)]
pub struct EcmaYieldExpression {
    pub star: bool,
    pub argument: Option<EcmaExpression>,
}

impl Display for EcmaYieldExpression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("yield")?;
        if self.star {
            f.write_str("* ")?;
        } else {
            f.write_char(' ')?;
        }
        if let Some(argument) = &self.argument {
            argument.fmt(f)?;
        }

        Ok(())
    }
}
