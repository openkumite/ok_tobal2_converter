//! Pictures of their own: what a new Quest begins with, and what comes after a tournament, who made the game and the
//! best times (0x8001b978, 0x8007cba8 and 0x8007b934 of SLPM-86033).
use crate::{
    blocks::{dword, word},
    texture::Texture,
    vram::Vram,
};
use anyhow::{Context, Result, ensure};

/// Who made the game, and the record with the letters.
pub const RECORD: usize = 11;
pub const LETTERS: usize = 8;
pub const SONG: usize = 19;
/// What a new Quest begins with, a song too.
pub const PROLOGUE: usize = 1102;
pub const PROLOGUE_SONG: usize = 0;
/// Where each letter is.
pub const FILE: &str = "parts/staff.bin";

const FONTS: [usize; 3] = [0x800c_a7bc, 0x800c_9f4c, 0x800c_a384];
const FIRST: u8 = b'!';
const COUNT: usize = 90;
const SIZE: usize = 12;
/// How high the screen is, and how far above it a line is gone.
const BOTTOM: i32 = 480;
const GONE: i32 = -16;
/// Ticks until the first line comes.
const WAIT: usize = 128;

pub fn extract(exe: &[u8]) -> Result<Vec<u8>> {
    let base = dword(exe, 0x18)
        .and_then(|n| n.checked_sub(2048))
        .context("bad EXE load address")?;
    let mut fonts = vec![];
    for at in FONTS {
        let at = at.checked_sub(base).context("bad font base")?;
        fonts.extend(exe.get(at..at + COUNT * SIZE).context("short font")?);
    }
    let fonts = Letters::read(&fonts)?.0;
    Ok(fonts)
}
/// A part of a texture page, and where on the screen it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece {
    pub page: u16,
    pub clut: u16,
    pub uv: [u8; 2],
    pub at: [i32; 2],
    pub size: [i32; 2],
}
pub struct Letters(Vec<u8>);
impl Letters {
    pub fn read(b: &[u8]) -> Result<Self> {
        ensure!(b.len() == FONTS.len() * COUNT * SIZE, "bad letters");
        let letters = Self(b.to_vec());
        ensure!(
            letters.letter(0, b'A').is_some_and(|l| l.size == [8, 16])
                && letters.letter(1, b'1').is_some_and(|l| l.size == [16, 20])
                && letters.letter(2, b'A').is_some_and(|l| l.size == [14, 30]),
            "unrecognized letters"
        );
        Ok(letters)
    }
    fn letter(&self, font: usize, c: u8) -> Option<Piece> {
        let i = usize::from(c.checked_sub(FIRST)?);
        let at = (font * COUNT + i) * SIZE;
        piece(&self.0, at).filter(|p| i < COUNT && p.size[0] > 0)
    }
}
/// The big letters of the best times: the record with them, and which one each character is and how far it moves the
/// next one.
pub const TIMES: usize = 1361;
pub const TIMES_FILE: &str = "parts/times.bin";
const STEPS: usize = 2 * 65;
const PICTURES: usize = 40;

pub fn extract_times(exe: &[u8]) -> Result<Vec<u8>> {
    let base = dword(exe, 0x18)
        .and_then(|n| n.checked_sub(2048))
        .context("bad EXE load address")?;
    let at = 0x800c_abf4_usize
        .checked_sub(base)
        .context("bad letter base")?;
    let steps = exe.get(at..at + STEPS).context("short letters")?;
    ensure!(
        steps[66..68] == [0, 19] && steps[..2] == [255, 16],
        "unrecognized big letters"
    );
    Ok(steps.to_vec())
}
pub struct Big {
    steps: Vec<u8>,
    pieces: Vec<Piece>,
    pub mem: Vram,
}
impl Big {
    pub fn read(steps: &[u8], record: &[u8]) -> Result<Self> {
        ensure!(steps.len() == STEPS, "bad big letters");
        let end = 16 + 12 * PICTURES;
        ensure!(dword(record, 8) == Some(end), "unrecognized big letters");
        let mut mem = Vram::default();
        mem.upload(&record[end..])?;
        let pieces = (0..PICTURES)
            .map(|i| piece(record, 16 + 12 * i).context("short big letters"))
            .collect::<Result<_>>()?;
        Ok(Self {
            steps: steps.to_vec(),
            pieces,
            mem,
        })
    }
    /// Its picture, if it has one, and its step. Small letters look like big ones.
    pub fn letter(&self, c: u8) -> (Option<Piece>, i32) {
        let i = usize::from(c.to_ascii_uppercase().saturating_sub(b' '));
        let Some(&[picture, step]) = self
            .steps
            .get(2 * i..2 * i + 2)
            .and_then(|s| s.first_chunk())
        else {
            return (None, 0);
        };
        (self.pieces.get(usize::from(picture)).copied(), step.into())
    }
}
fn piece(b: &[u8], at: usize) -> Option<Piece> {
    let half = |k| word(b, at + k);
    Some(Piece {
        page: half(0)? as u16,
        clut: half(6)? as u16,
        uv: (half(4)? as u16).to_le_bytes(),
        at: [0; 2],
        size: [half(8)? as i32, half(10)? as i32],
    })
}
/// The letters of the record [`LETTERS`].
pub fn letters(record: &[u8]) -> Result<Vram> {
    let count = dword(record, 0).context("short letters")?;
    let mut mem = Vram::default();
    let mut rest = record.get(4..).unwrap_or_default();
    for _ in 0..count {
        let image = Texture::parse(rest).context("invalid letters")?;
        mem.tim(&image)?;
        rest = &rest[image.size..];
    }
    Ok(mem)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    tick: usize,
    x: i32,
    font: usize,
    text: Vec<u8>,
}
/// The lines come from below and go up a pixel every other tick.
pub struct Roll {
    letters: Letters,
    lines: Vec<Line>,
}
impl Roll {
    pub fn read(letters: &[u8], text: &[u8]) -> Result<Self> {
        let mut rest = text.split(|&c| c == 0).next().unwrap_or_default();
        ensure!(!rest.is_empty(), "nobody made this");
        let (mut lines, mut tick) = (vec![], WAIT);
        while let Some(&first) = rest.first() {
            let (x, font, mut wait) = match first {
                7 => (48, 0, 36),
                27 => (100, 2, 60),
                13 => (300, 1, 40),
                _ => (100, 1, 40),
            };
            rest = &rest[usize::from(matches!(first, 7 | 27 | 13))..];
            let end = rest.iter().position(|c| matches!(c, 9 | 10));
            let text = rest[..end.unwrap_or(rest.len())].to_vec();
            rest = end.map_or(&[], |end| &rest[end + 1..]);
            let blank = rest.iter().take_while(|&&c| c == 10).count();
            rest = &rest[blank..];
            wait += 28 * blank;
            lines.push(Line {
                tick,
                x,
                font,
                text,
            });
            // (the other half of a line comes with it)
            let plain = !matches!(first, 7 | 27 | 13);
            if !(blank == 0 && plain && rest.first() == Some(&13)) {
                tick += wait + 1;
            }
        }
        let letters = Letters::read(letters)?;
        Ok(Self { letters, lines })
    }
    /// How long it is.
    pub fn len(&self) -> usize {
        let last = self.lines.last().map_or(0, |l| l.tick);
        last + 2 * (BOTTOM - GONE) as usize
    }
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
    /// What there is to see in a tick.
    pub fn pieces(&self, tick: usize) -> impl Iterator<Item = Piece> {
        self.lines
            .iter()
            .filter(move |l| l.tick <= tick)
            .map(move |l| (l, BOTTOM - ((tick - l.tick) / 2) as i32))
            .filter(|(_, y)| *y >= GONE)
            .flat_map(move |(l, y)| {
                let mut x = l.x;
                l.text.iter().filter_map(move |&c| {
                    let letter = self.letters.letter(l.font, c);
                    let at = [x, y];
                    x += letter.map_or(8, |l| l.size[0]);
                    letter.map(|l| Piece { at, ..l })
                })
            })
    }
}

/// The picture of the record [`PROLOGUE`], which fills the screen: where its four parts are, and its texture.
pub fn prologue(record: &[u8]) -> Result<([Piece; 4], Vram)> {
    let (at, rest) = (dword(record, 4), dword(record, 8));
    ensure!(at == Some(16) && rest == Some(64), "unrecognized picture");
    let mut mem = Vram::default();
    mem.upload(&record[64..])?;
    let mut parts = vec![];
    for i in 0..4_usize {
        let half = |k| word(record, 16 + 12 * i + k).context("short picture");
        parts.push(Piece {
            page: half(2)? as u16,
            clut: half(6)? as u16,
            uv: [0; 2],
            at: [256 * (i as i32 % 2), 240 * (i as i32 / 2)],
            size: [half(8)? as i32, half(10)? as i32],
        });
    }
    ensure!(parts.iter().all(|p| p.size == [256, 240]), "odd picture");
    Ok((parts.try_into().ok().context("no picture")?, mem))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn letters() -> Vec<u8> {
        let mut b = vec![0; FONTS.len() * COUNT * SIZE];
        for (font, c, w, h) in [(0, b'A', 8, 16), (1, b'1', 16, 20), (2, b'A', 14, 30)] {
            let at = (font * COUNT + usize::from(c - FIRST)) * SIZE;
            (b[at + 8], b[at + 10]) = (w, h);
        }
        b
    }
    #[test]
    fn lines_follow_each_other() -> Result<()> {
        let roll = Roll::read(&letters(), b"\x07A\n\x1bA\n\nl\t\rr\nend\n\0junk")?;
        let lines: Vec<_> = roll
            .lines
            .iter()
            .map(|l| (l.tick, l.x, l.font, &l.text[..]))
            .collect();
        assert_eq!(
            lines,
            [
                (128, 48, 0, &b"A"[..]),
                (165, 100, 2, b"A"),
                (254, 100, 1, b"l"),
                (254, 300, 1, b"r"),
                (295, 100, 1, b"end"),
            ]
        );
        assert_eq!(roll.pieces(127).count(), 0);
        assert_eq!(roll.pieces(130).next().map(|p| p.at), Some([48, 479]));
        assert_eq!(roll.pieces(roll.len()).count(), 0);
        assert!(Roll::read(&letters(), b"\0").is_err());
        assert!(Roll::read(&[], b"A").is_err());
        Ok(())
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT with the letters of a pak"]
    fn everybody_can_be_read() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("disc")?);
        let raw = |id: usize| std::fs::read(root.join(format!("raw/{id:04}.bin")));
        let roll = Roll::read(&std::fs::read(root.join(FILE))?, &raw(RECORD)?)?;
        assert_eq!(roll.lines.len(), 192);
        let mem = super::letters(&raw(LETTERS)?)?;
        // Every letter there is has something to see.
        let seen = |mem: &Vram, p: &Piece| {
            let [w, h] = p.size.map(|n| n as u8);
            (0..h).any(|y| (0..w).any(|x| mem.texel(p.page, p.clut, p.uv[0] + x, p.uv[1] + y) != 0))
        };
        for line in &roll.lines {
            for &c in line.text.iter().filter(|c| **c > b' ') {
                let letter = roll.letters.letter(line.font, c);
                assert!(letter.is_none_or(|l| seen(&mem, &l)), "{}", char::from(c));
            }
        }
        let big = Big::read(&std::fs::read(root.join(TIMES_FILE))?, &raw(TIMES)?)?;
        for c in (b'A'..=b'Z').chain(b'0'..=b'9').chain(*b"'\".") {
            let (letter, step) = big.letter(c);
            assert!(
                step > 0 && letter.is_some_and(|l| seen(&big.mem, &l)),
                "{}",
                char::from(c)
            );
        }
        assert!(big.letter(b' ') == (None, 16) && big.letter(b'a') == big.letter(b'A'));
        assert_eq!(big.letter(200), (None, 0));
        let (parts, mem) = prologue(&raw(PROLOGUE)?)?;
        assert!(
            parts
                .iter()
                .all(|p| mem.texel(p.page, p.clut, 128, 120) != 0)
        );
        println!("{} ticks", roll.len());
        Ok(())
    }
}
