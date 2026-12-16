//! SLPM-86033's executable holds the sector map for ALLBIN.BIN.
//! Keep the disc's resource numbers, including reserved slots.
use anyhow::{Context, Result, ensure};
use std::collections::BTreeSet;

pub fn word(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i.checked_add(2)?)?.try_into().ok()?) as usize)
}
pub fn dword(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?) as usize)
}
#[derive(Debug)]
pub struct Entry {
    pub sector: usize,
    pub kind: u8,
    pub size: usize,
}
impl Entry {
    pub fn bytes<'a>(&self, archive: &'a [u8]) -> Result<&'a [u8]> {
        let start = self.sector.checked_mul(2048).context("sector offset")?;
        archive
            .get(start..)
            .and_then(|s| s.get(..self.size))
            .context("record outside archive")
    }
}
pub struct Fighter {
    pub name: String,
    pub slots: Vec<usize>,
}
pub struct Index {
    pub records: Vec<Entry>,
    pub roster: Vec<Fighter>,
    pub gaps: Vec<(usize, usize)>,
}
// The normal fighters have two costumes with three detail slots each.
// DMX has one entry. Quest fighters use one triplet and may reuse IDs.
// Chocobo and Dog have an additional costume in a separate table range.
fn model_slots(i: usize) -> Vec<usize> {
    let mut slots: Vec<_> = match i {
        0..=14 => (6 * i..6 * i + 6).collect(),
        15 => vec![90],
        _ => (91 + 3 * (i - 16)..94 + 3 * (i - 16)).collect(),
    };
    match i {
        25 => slots.extend(0x1f0..0x1f3),
        16 => slots.extend(0x1f3..0x1f6),
        _ => {}
    }
    slots
}
impl Index {
    pub fn read(exe: &[u8], archive: &[u8]) -> Result<Self> {
        ensure!(
            exe.starts_with(b"PS-X EXE"),
            "Invalid PlayStation executable"
        );
        let base = dword(exe, 0x18)
            .and_then(|x| x.checked_sub(2048))
            .context("invalid load address")?;
        // Find the first six-part character pack and verify the entire table.
        let anchor = exe
            .windows(12)
            .position(|x| x == [0x69, 9, 0, 0, 1, 0xd0, 0x61, 0, 0x76, 9, 0, 0])
            .context("unrecognized ALLBIN table revision")?;
        let start = anchor.checked_sub(12 * 8).context("truncated file index")?;
        let table = exe
            .get(start..start + 1362 * 8)
            .context("short file index")?;
        let mut records = vec![];
        let mut used = BTreeSet::new();
        for row in table.as_chunks::<8>().0 {
            let entry = Entry {
                sector: dword(row, 0).unwrap(),
                kind: row[4],
                size: dword(row, 4).unwrap() >> 8,
            };
            ensure!(
                entry.kind <= 13 && entry.size > 0,
                "invalid record {}",
                records.len()
            );
            entry
                .bytes(archive)
                .with_context(|| format!("resource {}", records.len()))?;
            used.extend(entry.sector..entry.sector + entry.size.div_ceil(2048));
            records.push(entry);
        }
        let mut gaps = vec![];
        let mut at = 0;
        for sector in used.into_iter().chain([archive.len().div_ceil(2048)]) {
            if sector > at {
                gaps.push((at, sector - at));
            }
            at = sector + 1;
        }
        let mut roster = vec![];
        let models = start + 0x2b1c;
        let names = start + 0x3138;
        for i in 0..201 {
            let offset = dword(exe, names + i * 4)
                .and_then(|p| p.checked_sub(base))
                .context("invalid fighter pointer")?;
            let string = exe
                .get(offset..)
                .context("fighter name outside executable")?;
            let end = string
                .iter()
                .take(64)
                .position(|&b| b == 0)
                .context("unterminated fighter name")?;
            let name = String::from_utf8_lossy(&string[..end]).trim().to_string();
            ensure!(!name.is_empty() && name != "N", "missing name for slot {i}");
            let mut slots = Vec::new();
            for j in model_slots(i) {
                let slot = word(exe, models + j * 2).context("short fighter table")? & 0x3fff;
                slots.push(slot);
                ensure!(
                    records.get(slot).is_some_and(|r| r.kind == 1),
                    "unexpected model index for fighter {i}"
                );
            }
            roster.push(Fighter { name, slots });
        }
        Ok(Self {
            records,
            roster,
            gaps,
        })
    }
}
/// Count, N+1 byte offsets, then the N blocks. Zero-length blocks are valid.
pub fn parts(data: &[u8]) -> Vec<&[u8]> {
    let Some(count @ 1..=1024) = dword(data, 0) else {
        return vec![];
    };
    let header = 8 + 4 * count;
    if header > data.len() || dword(data, 4) != Some(header) {
        return vec![];
    }
    let mut pos = header;
    let mut blocks = Vec::with_capacity(count);
    for i in 0..count {
        let next = dword(data, 8 + i * 4).unwrap();
        let Some(bytes) = data.get(pos..next) else {
            return vec![];
        };
        blocks.push(bytes);
        pos = next;
    }
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordered_spans_only() {
        let mut data = [2, 0, 0, 0, 16, 0, 0, 0, 17, 0, 0, 0, 19, 0, 0, 0, 5, 6, 7];
        assert_eq!(parts(&data), [&[5][..], &[6, 7][..]]);
        data[12] = 16;
        assert!(parts(&data).is_empty());
        data[12] = 20;
        assert!(parts(&data).is_empty());
        for n in 0..16 {
            assert!(parts(&data[..n]).is_empty())
        }
    }
    #[test]
    fn invalid_extents() {
        assert!(
            Entry {
                sector: usize::MAX,
                kind: 0,
                size: 1
            }
            .bytes(&[])
            .is_err()
        );
        assert!(Index::read(b"PS-X EXE", &[]).is_err());
    }
}

#[test]
fn costumes_do_not_shift_the_quest_table() {
    assert_eq!(model_slots(1), [6, 7, 8, 9, 10, 11]);
    assert_eq!(model_slots(14), [84, 85, 86, 87, 88, 89]);
    assert_eq!(model_slots(15), [90]);
    assert_eq!(model_slots(16), [91, 92, 93, 499, 500, 501]);
    assert_eq!(model_slots(25), [118, 119, 120, 496, 497, 498]);
    assert_eq!(model_slots(200), [643, 644, 645]);
}
