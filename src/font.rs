//! The two proportional fonts of a match: the glyphs in record 1093 and how far each character moves the next one,
//! from SLPM-86033.
use crate::blocks::{dword, word};
use anyhow::{Context, Result, ensure};

pub const FILE: &str = "parts/fonts.bin";
/// The record with the glyphs.
pub const RECORD: usize = 1093;
const BIG: usize = 64;
const SMALL: usize = 96;
const SIZE: usize = 2 * (BIG + SMALL);

/// The characters from the space on: a glyph (below zero: none) and a step.
pub fn extract(exe: &[u8]) -> Result<Vec<u8>> {
    ensure!(exe.starts_with(b"PS-X EXE"), "expected SLPM-86033");
    let base = dword(exe, 0x18)
        .and_then(|n| n.checked_sub(2048))
        .context("bad EXE load address")?;
    let at = 0x800c_accc_usize
        .checked_sub(base)
        .context("bad font table base")?;
    let steps = exe.get(at..at + SIZE).context("short font table")?;
    let glyph = |font: usize, c: u8| steps[2 * (font * BIG + usize::from(c - 32))];
    ensure!(
        [
            glyph(0, b'K'),
            glyph(0, b'0'),
            glyph(1, b'A'),
            glyph(1, b'0')
        ] == [29, 1, 84, 74],
        "unrecognized font table"
    );
    Ok(steps.to_vec())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Big,
    Small,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyph {
    pub page: u16,
    pub clut: u16,
    pub uv: [u8; 2],
    pub size: [i32; 2],
}
pub struct Fonts {
    steps: Vec<u8>,
    glyphs: Vec<Glyph>,
}
impl Fonts {
    /// [`extract`]'s file and the record 1093.
    pub fn read(steps: &[u8], record: &[u8]) -> Result<Self> {
        ensure!(steps.len() == SIZE, "bad font table");
        let half = |at| word(record, at).context("short font record");
        let glyphs = (0..120)
            .map(|i| {
                let at = 16 + 12 * i;
                let [uv, w, h] = [half(at + 4)?, half(at + 8)?, half(at + 10)?];
                Ok(Glyph {
                    page: half(at + 2)? as u16,
                    clut: half(at + 6)? as u16,
                    uv: (uv as u16).to_le_bytes(),
                    size: [w as i32, h as i32],
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self {
            steps: steps.to_vec(),
            glyphs,
        })
    }
    /// The picture of a character, if it has one, and its step.
    pub fn glyph(&self, size: Size, c: char) -> (Option<Glyph>, i32) {
        let (first, count, space) = match size {
            Size::Big => (0, BIG, 20),
            Size::Small => (BIG, SMALL, 6),
        };
        let at = (c as usize)
            .checked_sub(32)
            .filter(|&n| n < count)
            .map(|n| 2 * (first + n));
        let glyph = at
            .and_then(|at| self.glyphs.get(usize::from(self.steps[at])))
            .filter(|g| g.size[0] > 0)
            .copied();
        let step = at.filter(|_| glyph.is_some());
        (
            glyph,
            step.map_or(space, |at| i32::from(self.steps[at + 1])),
        )
    }
    pub fn width(&self, size: Size, text: &str) -> i32 {
        text.chars().map(|c| self.glyph(size, c).1).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_has_its_glyph_and_step() -> Result<()> {
        let mut steps = vec![0xff; SIZE];
        steps[2 * 33..2 * 33 + 2].copy_from_slice(&[2, 28]);
        steps[2 * (64 + 65)..2 * (64 + 65) + 2].copy_from_slice(&[1, 12]);
        let mut record = vec![0; 16 + 12 * 120];
        record[42..52].copy_from_slice(&[0x1d, 0, 56, 212, 0x71, 0x57, 28, 0, 40, 0]);
        record[30..40].copy_from_slice(&[0x1c, 0, 204, 40, 0x73, 0x57, 12, 0, 16, 0]);
        let fonts = Fonts::read(&steps, &record)?;
        let big = Glyph {
            page: 0x1d,
            clut: 0x5771,
            uv: [56, 212],
            size: [28, 40],
        };
        assert_eq!(fonts.glyph(Size::Big, 'A'), (Some(big), 28));
        assert_eq!(
            fonts.glyph(Size::Small, 'a').0.map(|g| g.uv),
            Some([204, 40])
        );
        assert_eq!(fonts.glyph(Size::Big, 'é'), (None, 20));
        assert_eq!(fonts.width(Size::Small, "a a"), 30);
        assert!(Fonts::read(&steps[1..], &record).is_err());
        assert!(Fonts::read(&steps, &record[..99]).is_err());
        assert!(extract(b"PS-X EXE").is_err());
        Ok(())
    }
}
