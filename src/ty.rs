#[derive(Debug, PartialEq, Eq, Clone, Copy, Hash)]
pub struct EffectId(pub usize);

impl EffectId {
    pub fn new(hash: usize) -> EffectId {
        EffectId(hash)
    }

    pub fn total() -> EffectId {
        EffectId(usize::MAX)
    }

    pub fn is_total(&self) -> bool {
        self.0 == usize::MAX
    }
}
