use std::fmt;

#[inline]
pub fn clear_and_reset_cursor() {
    print!("\x1B[2J");
    print!("\x1B[1;1H");
}

pub struct TerminalSurrounded<'a> {
    inner: &'a str,
    with: (&'static str, &'static str),
}

impl<'a> fmt::Display for TerminalSurrounded<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.with.0)?;
        f.write_str(self.inner)?;
        f.write_str(self.with.1)?;

        Ok(())
    }
}

#[inline]
pub fn underline(input: &str) -> TerminalSurrounded<'_> {
    TerminalSurrounded {
        inner: input,
        with: ("\x1B[4m", "\x1B[24m"),
    }
}

pub struct Indented<'a> {
    inner: &'a str,
}

impl<'a> fmt::Display for Indented<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for line in self.inner.lines() {
            f.write_str("\t")?;
            f.write_str(line)?;
            f.write_str("\n")?;
        }

        Ok(())
    }
}

#[inline]
pub fn indented(input: &str) -> Indented<'_> {
    Indented { inner: input }
}
