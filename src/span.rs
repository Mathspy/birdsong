#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    pub fn new(start: usize, end: usize) -> Self {
        Span { start, end }
    }

    pub fn out_of_bound() -> Self {
        Span::new(0, 0)
    }

    /// Equivelent to [`out_of_bound`](Self::out_of_bound) used to indicate the intent in the code
    pub fn builtin() -> Self {
        Span::new(0, 0)
    }
}

impl std::ops::Add<usize> for Span {
    type Output = Span;

    fn add(self, rhs: usize) -> Self::Output {
        Span::new(self.start + rhs, self.end + rhs)
    }
}

impl From<std::ops::Range<usize>> for Span {
    fn from(value: std::ops::Range<usize>) -> Self {
        Self {
            start: value.start,
            end: value.end,
        }
    }
}

impl From<Span> for miette::SourceSpan {
    fn from(value: Span) -> Self {
        Self::new(value.start.into(), value.end - value.start)
    }
}
