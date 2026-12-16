//! SLPM-86033 attract replay groups in ALLBIN 1108. Each fighter has
//! nine pad channels. Each channel has one page per 256 frames, followed
//! by the start and duration of each press within that page.
use crate::blocks::dword;
use anyhow::{Context, Result, ensure};
pub const FILE: &str = "raw/1108.bin";
/// Logical arena 8 loads the last archive entry. Indices above it shift down.
pub const ARENAS: [usize; 22] = [
    632, 633, 634, 635, 636, 637, 638, 639, 653, 640, 641, 642, 643, 644, 645, 646, 647, 648, 649,
    650, 651, 652,
];
/// SLPM-86033 stage table in selection order. Tournament uses the
/// first thirteen. VS and the 106 recorded fights use all fifteen.
pub const BATTLE_ARENAS: [usize; 15] = {
    let stages = [1, 4, 18, 5, 14, 10, 8, 11, 0, 3, 17, 15, 7, 16, 20];
    let mut ids = [0; 15];
    let mut i = 0;
    while i < ids.len() {
        ids[i] = ARENAS[stages[i]];
        i += 1;
    }
    ids
};
const MASKS: [u16; 9] = [0x10, 0x80, 0x40, 8, 4, 0x1000, 0x4000, 0x8000, 0x2000];
pub const GROUPS: usize = 14;
#[derive(Clone, Copy)]
pub struct Demo<'a> {
    pub slots: [usize; 2],
    pub alternate: [bool; 2],
    pub arena: usize,
    pub frames: usize,
    data: &'a [u8],
}
fn word(b: &[u8], i: usize) -> Result<usize> {
    let v = b.get(i..i + 2).context("missing replay word")?;
    Ok(u16::from_le_bytes([v[0], v[1]]) as usize)
}
pub fn read(data: &[u8]) -> Result<Vec<Demo<'_>>> {
    let mut demos = Vec::new();
    let mut last = (GROUPS + 1) * 16;
    for i in 0..GROUPS {
        let start = dword(data, 16 * i + 8).context("missing replay group")?;
        let size = dword(data, 16 * i + 12).context("missing replay group length")?;
        ensure!(
            start >= last && (2..=8192).contains(&size),
            "invalid replay group"
        );
        last = start.checked_add(size).context("replay index overflow")?;
        let group = data.get(start..last).context("short replay group")?;
        ensure!(word(group, 0)? == size, "bad group size");
        let mut pos = 2;
        while pos < size {
            let len = word(group, pos)?;
            ensure!(len >= 90 && pos + len <= size, "invalid replay record");
            let b = &group[pos..pos + len];
            let mut slots = [0; 2];
            let mut alternate = [false; 2];
            for side in 0..2 {
                let actor = b[2 + side] as usize;
                ensure!(actor < 10, "invalid demo fighter");
                slots[side] = match actor {
                    2 => 3,
                    3 => 2,
                    _ => actor,
                };
                let costume = word(b, 4 + 2 * side)? & 0x7fff;
                ensure!(
                    costume == actor * 6 + 1 || costume == actor * 6 + 4,
                    "invalid demo outfit"
                );
                alternate[side] = costume == actor * 6 + 4;
            }
            let arena = *ARENAS.get(b[8] as usize).context("invalid demo arena")?;
            let frames = word(b, 24)?;
            ensure!((1..=8192).contains(&frames), "invalid replay duration");
            demos.push(Demo {
                slots,
                alternate,
                arena,
                frames,
                data: b,
            });
            pos += len;
        }
    }
    ensure!(demos.len() == 106, "incomplete demo rotation");
    Ok(demos)
}
impl Demo<'_> {
    /// Return both digital pad words for every tick. A zero duration
    /// holds through the end of this page, even on a short final page.
    pub fn pads(&self) -> Result<Vec<[u16; 2]>> {
        let mut input = vec![[0; 2]; self.frames];
        let mut start = 90;
        for side in 0..2 {
            for (j, mask) in MASKS.into_iter().enumerate() {
                let len = word(self.data, 28 + side * 18 + 2 * j)?;
                let end = start + len;
                let mut channel = self.data.get(start..end).context("short pad channel")?;
                for page in input.chunks_mut(256) {
                    let size = usize::from(*channel.first().context("missing replay page")?);
                    ensure!(
                        size % 2 == 1 && size <= channel.len(),
                        "bad replay page length"
                    );
                    for &[frame, duration] in channel[1..size].as_chunks::<2>().0 {
                        let finish = if duration == 0 {
                            256
                        } else {
                            frame as usize + duration as usize
                        };
                        for row in page.iter_mut().take(finish).skip(frame as usize) {
                            row[side] |= mask;
                        }
                    }
                    channel = &channel[size..];
                }
                ensure!(channel.is_empty(), "unexpected trailing pad data");
                start = end;
            }
        }
        ensure!(
            start == word(self.data, 26)?,
            "incorrect replay channel boundary"
        );
        Ok(input)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_short_or_overlapping_groups() {
        for n in 0..=240 {
            assert!(read(&vec![0; n]).is_err());
        }
        let mut data = vec![0; 256];
        data[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        data[12] = 64;
        assert!(read(&data).is_err());
    }
    #[test]
    fn held_input_and_partial_page() -> Result<()> {
        let mut data = vec![0u8; 90];
        for i in 0..18 {
            let page: &[u8] = if i == 0 {
                &[3, 254, 0, 3, 0, 2]
            } else {
                &[1, 1]
            };
            data[28 + i * 2] = page.len() as u8;
            data.extend(page);
        }
        data[26] = data.len() as u8;
        let demo = Demo {
            slots: [0, 1],
            alternate: [false; 2],
            arena: 632,
            frames: 259,
            data: &data,
        };
        let pads = demo.pads()?;
        assert_eq!(
            pads[253..],
            [[0, 0], [16, 0], [16, 0], [16, 0], [16, 0], [0, 0]]
        );
        data[90] = 0;
        let bad = Demo {
            slots: [0, 1],
            alternate: [false; 2],
            arena: 632,
            frames: 259,
            data: &data,
        };
        assert!(bad.pads().is_err());
        Ok(())
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn match_original_pad_reader() -> Result<()> {
        use sha2::{Digest, Sha256};
        let root =
            std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("export")?);
        let mut hash = Sha256::new();
        let mut n = 0;
        for demo in read(&std::fs::read(root.join(FILE))?)? {
            for [a, b] in demo.pads()? {
                hash.update(a.to_le_bytes());
                hash.update(b.to_le_bytes());
                n += 1;
            }
        }
        assert_eq!(n, 156656);
        // Captured by running SLPM-86033's input reader at 0x8006d8c4
        // on all 106 recordings, in archive order.
        assert_eq!(
            hash.finalize()[..],
            [
                38, 46, 159, 242, 104, 105, 72, 104, 107, 178, 70, 178, 160, 220, 98, 85, 164, 48,
                91, 233, 26, 246, 76, 136, 27, 156, 130, 186, 149, 254, 82, 185
            ]
        );
        Ok(())
    }
}
