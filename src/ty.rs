#[derive(Debug, PartialEq, Eq, Clone, Copy, Hash)]
pub struct EffectId(u64);

impl EffectId {
    pub fn new(hash: u64) -> EffectId {
        EffectId(hash)
    }

    pub fn total() -> EffectId {
        EffectId(0)
    }

    pub fn is_total(&self) -> bool {
        self.0 == 0
    }

    /// Needed for Ecma generation
    pub fn as_ecma_safe_int(self) -> u32 {
        let [a, b, c, d, _, _, _, _] = self.0.to_be_bytes();
        u32::from_be_bytes([a, b, c, d])
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FuncSignature {
    pub arg: Box<Ty>,
    pub return_type: Box<Ty>,
    pub effect: EffectId,
}

/// Currently includes built in types only
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    Unit,
    Int,
    Fn(FuncSignature),
    EffOp(FuncSignature),
}
