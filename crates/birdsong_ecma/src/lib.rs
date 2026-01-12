use std::fmt::{self, Display, Write};

pub struct EcmaAst {
    pub body: Vec<EcmaStatement>,
}

impl Display for EcmaAst {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for statement in &self.body {
            statement.fmt(f)?;
        }

        Ok(())
    }
}

pub enum EcmaStatement {
    ExpressionStatement(Box<EcmaExpressionStatement>),
    ReturnStatement(Box<EcmaReturnStatement>),
}

impl Display for EcmaStatement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EcmaStatement::ExpressionStatement(ecma_expression_statement) => {
                ecma_expression_statement.fmt(f)
            }
            EcmaStatement::ReturnStatement(ecma_return_statement) => ecma_return_statement.fmt(f),
        }
    }
}

pub struct EcmaExpressionStatement {
    pub expression: EcmaExpression,
}

impl Display for EcmaExpressionStatement {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{};", self.expression)?;

        Ok(())
    }
}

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

pub enum EcmaExpression {
    CallExpression(Box<EcmaCallExpression>),
    ArrowFunctionExpression(Box<EcmaArrowFunctionExpression>),
    NumericLiteral(Box<EcmaNumericLiteral>),
    BinaryExpression(Box<EcmaBinaryExpression>),
}

impl Display for EcmaExpression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EcmaExpression::CallExpression(ecma_call_expression) => ecma_call_expression.fmt(f),
            EcmaExpression::ArrowFunctionExpression(ecma_arrow_function_expression) => {
                ecma_arrow_function_expression.fmt(f)
            }
            EcmaExpression::NumericLiteral(ecma_numeric_literal) => ecma_numeric_literal.fmt(f),
            EcmaExpression::BinaryExpression(ecma_binary_expression) => {
                ecma_binary_expression.fmt(f)
            }
        }
    }
}

pub struct EcmaCallExpression {
    pub callee: EcmaExpression,
}

impl Display for EcmaCallExpression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({})()", self.callee)?;

        Ok(())
    }
}

pub struct EcmaArrowFunctionExpression {
    pub params: EcmaFormalParameters,
    pub body: Vec<EcmaStatement>,
}

impl Display for EcmaArrowFunctionExpression {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("()=>{")?;
        for statement in &self.body {
            statement.fmt(f)?;
        }
        f.write_char('}')?;

        Ok(())
    }
}

pub struct EcmaFormalParameters {
    // TODO: we haven't needed parameters yet so until then this is empty
}

pub enum EcmaNumericLiteral {
    Int(i64),
}

impl Display for EcmaNumericLiteral {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EcmaNumericLiteral::Int(int) => write!(f, "{int}"),
        }
    }
}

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
