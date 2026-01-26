#[derive(Debug, Clone, PartialEq)]
pub struct FuncSignature {
    pub arg: Box<Ty>,
    pub return_type: Box<Ty>,
}

/// Currently includes built in types only
#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
    Unit,
    Int,
    Fn(FuncSignature),
}
