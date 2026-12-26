//! The disc's movies: 320×240 pictures as the console's decoder takes them, with sound. A pack holds the pictures of
//! one as they are on the disc, behind a table that says where each one is and when it is due. The sound is a file of
//! its own, as a song is (`xa`).
use crate::blocks::{dword, word};
use anyhow::{Context, Result, ensure};
use std::sync::LazyLock;

/// In the order of the program (0x800d4804 of SLPM-86033).
pub const NAMES: [&str; 18] = [
    "TUTO", "DFLOGO", "OPENING", "QST_TGAR", "QST_STN", "QST_FUI2", "QST_MARK", "QST_END",
    "END_CHUJ", "END_EPON", "END_HOM", "END_OLI", "END_FEI", "END_MAR", "END_ILL", "END_GREN",
    "END_DV", "END_CHAC",
];
pub const WIDTH: usize = 320;
pub const HEIGHT: usize = 240;
/// The disc is read at this many sectors a second, and a movie is as fast as it is read.
pub const SECTORS: usize = 150;
const MAGIC: [u8; 4] = *b"T2MV";
const ENTRY: usize = 8;
/// Pictures of the longest one, and some.
const MOST: usize = 10_000;

pub fn pictures_file(movie: usize) -> String {
    format!("movie/{movie:02}.bin")
}
pub fn sound_file(movie: usize) -> String {
    format!("movie/{movie:02}.xa")
}

/// Raw sectors of a movie, one after the other, become the two files.
#[derive(Default)]
pub struct Reader {
    /// Where each picture ends, and the sector with its last part.
    ends: Vec<(u32, u32)>,
    pictures: Vec<u8>,
    sound: Vec<u8>,
    /// Bytes of the picture being read that are still to come, and its next part.
    open: Option<(usize, usize)>,
    sector: u32,
}
impl Reader {
    pub fn push(&mut self, raw: &[u8]) -> Result<()> {
        const DATA: usize = 2016;
        let at = self.sector;
        self.sector += 1;
        if let Some(groups) = crate::xa::groups(raw) {
            self.sound.extend_from_slice(groups);
            return Ok(());
        }
        let b = raw.get(24..24 + 2048).context("short movie sector")?;
        if b[..4] != [0x60, 1, 1, 0x80] {
            return Ok(());
        }
        let field = |at| word(b, at).context("short movie header");
        let (part, parts) = (field(4)?, field(6)?);
        if part == 0 {
            let size = dword(b, 12).context("short movie header")?;
            ensure!(
                [field(16)?, field(18)?] == [WIDTH, HEIGHT],
                "unknown movie size"
            );
            ensure!(
                self.open.is_none() && size <= parts * DATA,
                "broken movie picture"
            );
            self.open = Some((size, 0));
        }
        let Some((left, next)) = &mut self.open else {
            return Ok(());
        };
        ensure!(*next == part, "missing part of a movie picture");
        let n = DATA.min(*left);
        self.pictures.extend_from_slice(&b[32..32 + n]);
        (*left, *next) = (*left - n, part + 1);
        if part + 1 == parts {
            ensure!(*left == 0, "short movie picture");
            self.open = None;
            self.ends.push((u32::try_from(self.pictures.len())?, at));
        }
        Ok(())
    }
    /// The pictures and the sound. A disc image without its audio sectors has no sound.
    pub fn finish(self) -> Result<(Vec<u8>, Vec<u8>)> {
        ensure!(!self.ends.is_empty(), "movie without pictures");
        let mut out = Vec::with_capacity(8 + self.ends.len() * ENTRY + self.pictures.len());
        out.extend(MAGIC);
        out.extend(u32::try_from(self.ends.len())?.to_le_bytes());
        for (end, sector) in &self.ends {
            out.extend(end.to_le_bytes());
            out.extend(sector.to_le_bytes());
        }
        out.extend(self.pictures);
        Ok((out, self.sound))
    }
}

/// The table before the pictures.
pub struct Index(Vec<(usize, usize)>);
/// Bytes at the start of a movie with which [`Index::size`] is known.
pub const HEAD: usize = 8;
impl Index {
    /// Bytes of the head and the table.
    pub fn size(head: &[u8]) -> Option<usize> {
        let n = head.starts_with(&MAGIC).then(|| dword(head, 4)).flatten()?;
        (n <= MOST).then_some(HEAD + n * ENTRY)
    }
    pub fn read(data: &[u8]) -> Option<Self> {
        let table = data.get(HEAD..Self::size(data)?)?;
        let entries = table.as_chunks::<ENTRY>().0.iter();
        let ends: Vec<_> = entries
            .map(|e| Some((dword(e, 0)?, dword(e, 4)?)))
            .collect::<Option<_>>()?;
        ends.is_sorted().then_some(Self(ends))
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    /// How many pictures are read after this many sectors.
    pub fn due(&self, sectors: usize) -> usize {
        self.0.partition_point(|(_, at)| *at < sectors)
    }
    /// Where a picture is in the file.
    pub fn place(&self, picture: usize) -> Option<std::ops::Range<usize>> {
        let start = HEAD + self.0.len() * ENTRY;
        let from = match picture.checked_sub(1) {
            Some(before) => self.0.get(before)?.0,
            None => 0,
        };
        Some(start + from..start + self.0.get(picture)?.0)
    }
}

/// Where the values of a block go, from the low frequencies to the high ones.
const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
/// What the library gives the decoder to scale them by, by their place.
const SCALE: [u8; 64] = [
    2, 16, 19, 22, 26, 27, 29, 34, 16, 16, 22, 24, 27, 29, 34, 37, 19, 22, 26, 27, 29, 34, 34, 38,
    22, 22, 26, 27, 29, 34, 37, 40, 22, 26, 27, 29, 32, 35, 40, 48, 26, 27, 29, 32, 35, 40, 48, 58,
    26, 27, 29, 34, 38, 46, 56, 69, 27, 29, 35, 38, 46, 56, 69, 83,
];
/// The codes of MPEG-1 for so many zeros and a level after them, as (code, bits), from level 1 on.
const CODES: [&[(u16, u8)]; 32] = [
    &[
        (3, 2),
        (4, 4),
        (5, 5),
        (6, 7),
        (0x26, 8),
        (0x21, 8),
        (0xa, 10),
        (0x1d, 12),
        (0x18, 12),
        (0x13, 12),
        (0x10, 12),
        (0x1a, 13),
        (0x19, 13),
        (0x18, 13),
        (0x17, 13),
        (0x1f, 14),
        (0x1e, 14),
        (0x1d, 14),
        (0x1c, 14),
        (0x1b, 14),
        (0x1a, 14),
        (0x19, 14),
        (0x18, 14),
        (0x17, 14),
        (0x16, 14),
        (0x15, 14),
        (0x14, 14),
        (0x13, 14),
        (0x12, 14),
        (0x11, 14),
        (0x10, 14),
        (0x18, 15),
        (0x17, 15),
        (0x16, 15),
        (0x15, 15),
        (0x14, 15),
        (0x13, 15),
        (0x12, 15),
        (0x11, 15),
        (0x10, 15),
    ],
    &[
        (3, 3),
        (6, 6),
        (0x25, 8),
        (0xc, 10),
        (0x1b, 12),
        (0x16, 13),
        (0x15, 13),
        (0x1f, 15),
        (0x1e, 15),
        (0x1d, 15),
        (0x1c, 15),
        (0x1b, 15),
        (0x1a, 15),
        (0x19, 15),
        (0x13, 16),
        (0x12, 16),
        (0x11, 16),
        (0x10, 16),
    ],
    &[(5, 4), (4, 7), (0xb, 10), (0x14, 12), (0x14, 13)],
    &[(7, 5), (0x24, 8), (0x1c, 12), (0x13, 13)],
    &[(6, 5), (0xf, 10), (0x12, 12)],
    &[(7, 6), (9, 10), (0x12, 13)],
    &[(5, 6), (0x1e, 12), (0x14, 16)],
    &[(4, 6), (0x15, 12)],
    &[(7, 7), (0x11, 12)],
    &[(5, 7), (0x11, 13)],
    &[(0x27, 8), (0x10, 13)],
    &[(0x23, 8), (0x1a, 16)],
    &[(0x22, 8), (0x19, 16)],
    &[(0x20, 8), (0x18, 16)],
    &[(0xe, 10), (0x17, 16)],
    &[(0xd, 10), (0x16, 16)],
    &[(8, 10), (0x15, 16)],
    &[(0x1f, 12)],
    &[(0x1a, 12)],
    &[(0x19, 12)],
    &[(0x17, 12)],
    &[(0x16, 12)],
    &[(0x1f, 13)],
    &[(0x1e, 13)],
    &[(0x1d, 13)],
    &[(0x1c, 13)],
    &[(0x1b, 13)],
    &[(0x1f, 16)],
    &[(0x1e, 16)],
    &[(0x1d, 16)],
    &[(0x1c, 16)],
    &[(0x1b, 16)],
];
/// By the next 16 bits: (bits of the code, or 0 for none; zeros; level).
static LOOKUP: LazyLock<Vec<(u8, u8, u8)>> = LazyLock::new(|| {
    let mut all = vec![(0, 0, 0); 1 << 16];
    for (zeros, codes) in CODES.iter().enumerate() {
        for (level, &(code, bits)) in codes.iter().enumerate() {
            let from = usize::from(code) << (16 - bits);
            all[from..from + (1 << (16 - bits))].fill((bits, zeros as u8, level as u8 + 1));
        }
    }
    all
});
/// cos((2x + 1)uπ/16)/2 by u and x, with the first row over √2.
static WAVES: LazyLock<[[f32; 8]; 8]> = LazyLock::new(|| {
    std::array::from_fn(|u| {
        std::array::from_fn(|x| {
            let wave = (std::f64::consts::PI / 16. * ((2 * x + 1) * u) as f64).cos() / 2.;
            (if u == 0 {
                wave / std::f64::consts::SQRT_2
            } else {
                wave
            }) as f32
        })
    })
});

/// 16-bit words, each from its high bit on.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}
impl Bits<'_> {
    /// The next 16 bits. After the end there are zeros, which are no code.
    fn peek(&self) -> u16 {
        let at = self.at / 16 * 2;
        let half = |at| word(self.data, at).unwrap_or(0) as u32;
        ((half(at) << 16 | half(at + 2)) << (self.at % 16) >> 16) as u16
    }
    fn take(&mut self, n: usize) -> u16 {
        let bits = self.peek() >> (16 - n);
        self.at += n;
        bits
    }
    /// One block, as its 64 brightnesses around 0.
    fn block(&mut self, scale: i32) -> Option<[[f32; 8]; 8]> {
        let signed = |v: u16| i32::from((v << 6) as i16 >> 6);
        let mut block = [[0.; 8]; 8];
        block[0][0] = (signed(self.take(10)) * i32::from(SCALE[0])) as f32;
        let mut place = 0;
        // (rows with something in them)
        let mut rows = 1u8;
        loop {
            let next = self.peek();
            let (zeros, level) = if next >> 14 == 0b10 {
                self.at += 2;
                break;
            } else if next >> 10 == 1 {
                self.at += 6;
                (usize::from(self.take(6)), signed(self.take(10)))
            } else {
                let (bits, zeros, level) = LOOKUP[usize::from(next)];
                if bits == 0 {
                    return None;
                }
                self.at += usize::from(bits);
                let level = i32::from(level);
                (
                    usize::from(zeros),
                    if self.take(1) == 1 { -level } else { level },
                )
            };
            place += zeros + 1;
            let at = usize::from(*ZIGZAG.get(place)?);
            block[at / 8][at % 8] = ((level * i32::from(SCALE[at]) * scale + 4) >> 3) as f32;
            rows |= 1 << (at / 8);
        }
        Some(turn_back(&block, rows))
    }
}
/// The inverse cosine transform.
fn turn_back(block: &[[f32; 8]; 8], rows: u8) -> [[f32; 8]; 8] {
    let waves = &*WAVES;
    let mut across = [[0f32; 8]; 8];
    for v in (0..8).filter(|v| rows >> v & 1 == 1) {
        for u in 0..8 {
            let by = block[v][u];
            if by != 0. {
                (0..8).for_each(|x| across[v][x] += by * waves[u][x]);
            }
        }
    }
    let mut out = [[0f32; 8]; 8];
    for v in (0..8).filter(|v| rows >> v & 1 == 1) {
        for y in 0..8 {
            let by = waves[v][y];
            (0..8).for_each(|x| out[y][x] += by * across[v][x]);
        }
    }
    out
}

/// One picture into 320×240 colors with their red first. False if it is broken. What came before the fault is there.
pub fn decode(data: &[u8], out: &mut [[u8; 4]]) -> bool {
    let head = [2, 4, 6].map(|at| word(data, at).unwrap_or(0));
    if head[0] != 0x3800 || head[2] != 2 || out.len() != WIDTH * HEIGHT {
        return false;
    }
    let mut bits = Bits {
        data: &data[8..],
        at: 0,
    };
    let scale = head[1] as i32;
    // (from top to bottom, then the next column)
    for column in 0..WIDTH / 16 {
        for row in 0..HEIGHT / 16 {
            let mut blocks = [[[0f32; 8]; 8]; 6];
            for b in &mut blocks {
                let Some(block) = bits.block(scale) else {
                    return false;
                };
                *b = block;
            }
            let [red, blue, light @ ..] = &blocks;
            for y in 0..16 {
                let line = &mut out[(row * 16 + y) * WIDTH + column * 16..][..16];
                for (x, px) in line.iter_mut().enumerate() {
                    let l = light[y / 8 * 2 + x / 8][y % 8][x % 8] + 128.;
                    let (r, b) = (red[y / 2][x / 2], blue[y / 2][x / 2]);
                    let color = [l + 1.402 * r, l - 0.3437 * b - 0.7143 * r, l + 1.772 * b];
                    // (this rounds and stops at 0 and 255)
                    *px = [
                        (color[0] + 0.5) as u8,
                        (color[1] + 0.5) as u8,
                        (color[2] + 0.5) as u8,
                        255,
                    ];
                }
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_code_is_the_start_of_another() {
        let codes = CODES.iter().flat_map(|c| c.iter()).chain(&[(1, 6), (2, 2)]);
        let mut used = vec![false; 1 << 16];
        for &(code, bits) in codes.clone() {
            let from = usize::from(code) << (16 - bits);
            for u in &mut used[from..from + (1 << (16 - bits))] {
                assert!(!std::mem::replace(u, true), "{code:x}/{bits}");
            }
        }
        assert_eq!(codes.count(), 113);
        // (what is left starts with zeros)
        assert!(
            used.iter()
                .rposition(|u| !u)
                .is_some_and(|last| last < 0x10)
        );
    }

    fn words(bits: &str) -> Vec<u8> {
        let mut bits = bits.replace(' ', "");
        while !bits.len().is_multiple_of(16) {
            bits.push('0');
        }
        let words = bits
            .as_bytes()
            .chunks(16)
            .map(|w| w.iter().fold(0u16, |n, b| n << 1 | u16::from(b - b'0')));
        words.flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn a_picture_of_one_color() {
        let mut data = vec![0, 0, 0, 0x38, 1, 0, 2, 0];
        // Red -128, blue 0, light 64: (value · 2)/8 of each.
        data.extend(words(
            &["1000000000 10 0000000000 10", &"0100000000 10".repeat(4)]
                .concat()
                .repeat(300),
        ));
        let mut out = vec![[9; 4]; WIDTH * HEIGHT];
        assert!(decode(&data, &mut out));
        assert!(
            out.iter().all(|p| *p == [13, 255, 192, 255]),
            "{:?}",
            out[0]
        );
        assert!(!decode(&data[..200], &mut out));
        assert!(!decode(&data, &mut out[1..]));
        assert!(!decode(&[], &mut out));
    }

    #[test]
    fn the_table_says_which_picture_is_due() -> Result<()> {
        let sector = |part: u16, size: u32, fill: u8| {
            let mut s = vec![0; 2352];
            s[24..28].copy_from_slice(&[0x60, 1, 1, 0x80]);
            s[28..30].copy_from_slice(&part.to_le_bytes());
            s[30..32].copy_from_slice(&2u16.to_le_bytes());
            s[36..40].copy_from_slice(&size.to_le_bytes());
            s[40..44].copy_from_slice(&[64, 1, 240, 0]);
            s[56..2072].fill(fill);
            s
        };
        let mut r = Reader::default();
        for (part, fill) in [(0, 1), (1, 2), (0, 3), (1, 4)] {
            r.push(&sector(part, 2020, fill))?;
        }
        let (data, sound) = r.finish()?;
        assert!(sound.is_empty());
        let index = Index::read(&data).context("table")?;
        assert_eq!((index.len(), Index::size(&data)), (2, Some(24)));
        assert_eq!([0, 1, 2, 3, 4, 9].map(|n| index.due(n)), [0, 0, 1, 1, 2, 2]);
        let second = index.place(1).context("picture")?;
        let second = &data[second];
        assert_eq!(
            (second.len(), second[0], second[2015], second[2016]),
            (2020, 3, 3, 4)
        );
        assert!(index.place(2).is_none() && Index::read(&data[..20]).is_none());

        let mut r = Reader::default();
        r.push(&sector(0, 2020, 0))?;
        assert!(r.push(&sector(0, 2020, 0)).is_err());
        Ok(())
    }

    #[cfg(feature = "cli")]
    #[test]
    #[ignore = "needs OK_TOBAL2_CUE"]
    fn every_picture_of_the_disc_is_whole() -> Result<()> {
        let cue = std::env::var("OK_TOBAL2_CUE")?;
        let disc = ok_converter_common::disc::Disc::open_path(cue.as_ref())?;
        let mut files = std::collections::BTreeMap::new();
        crate::play::movies_from_disc(&disc, |name, data| {
            files.insert(name.to_owned(), data.to_vec());
            Ok(())
        })?;
        let mut all = vec![];
        for id in 0..NAMES.len() {
            let data = &files[&pictures_file(id)];
            let index = Index::read(data).context("table")?;
            let step = index.len().div_ceil(8);
            let decoded = std::thread::scope(|s| {
                let index = &index;
                let work = (0..index.len()).step_by(step).map(|from| {
                    s.spawn(move || {
                        let mut out = vec![[0; 4]; WIDTH * HEIGHT];
                        let end = (from + step).min(index.len());
                        (from..end)
                            .all(|n| index.place(n).is_some_and(|p| decode(&data[p], &mut out)))
                    })
                });
                work.collect::<Vec<_>>()
                    .into_iter()
                    .all(|t| t.join().unwrap_or(false))
            });
            assert!(decoded, "{}", NAMES[id]);
            let sound = files[&sound_file(id)].len() / crate::xa::SECTOR;
            all.push((index.len(), sound));
        }
        assert_eq!(all[..3], [(4265, 5351), (369, 210), (1848, 2329)]);
        assert_eq!(all[7], (1124, 1430));
        Ok(())
    }
}
