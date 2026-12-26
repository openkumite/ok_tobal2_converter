//! Shared reaction motion IDs. SLPM-86033 selects a row for the attack
//! and a column for the defender's stance and orientation (0x80050c98).
use crate::blocks::dword;
use anyhow::{Context, Result, ensure};

pub const FILE: &str = "parts/reactions.bin";
const ROWS: usize = 64;
const COLUMNS: usize = 8;
/// The motions of a hit, then those of a hit that is blocked.
const SIZE: usize = 2 * ROWS * COLUMNS * 2;
/// Read the 64 common rows. Higher rows reference other motion banks.
pub fn extract(exe: &[u8]) -> Result<Vec<u8>> {
    ensure!(exe.starts_with(b"PS-X EXE"), "expected SLPM-86033");
    let base = dword(exe, 0x18)
        .and_then(|x| x.checked_sub(2048))
        .context("bad EXE load address")?;
    let at = 0x800c8cfcusize
        .checked_sub(base)
        .context("invalid reaction table address")?;
    let bytes = exe.get(at..at + SIZE).context("truncated reaction table")?;
    // Each motion of a hit is followed by the one of a guard (0x80050c30).
    let pairs = bytes.as_chunks::<4>().0;
    let data: Vec<_> = (0..2)
        .flat_map(|i| pairs.iter().flat_map(move |p| [p[2 * i], p[2 * i + 1]]))
        .collect();
    Reactions::read(&data)?;
    Ok(data)
}

pub struct Reactions([[u16; ROWS * COLUMNS]; 2]);
impl Reactions {
    pub fn read(data: &[u8]) -> Result<Self> {
        ensure!(data.len() == SIZE, "invalid reaction table length");
        let ids: [[u16; ROWS * COLUMNS]; 2] = std::array::from_fn(|n| {
            std::array::from_fn(|i| {
                let at = 2 * (n * ROWS * COLUMNS + i);
                u16::from_le_bytes([data[at], data[at + 1]])
            })
        });
        ensure!(
            ids.iter().flatten().all(|n| (1..=768).contains(n)),
            "invalid reaction action"
        );
        Ok(Self(ids))
    }
    /// The motion of one who is hit.
    pub fn action(&self, row: u8, low: bool, quadrant: u8) -> Option<u16> {
        self.entry(0, row, low, quadrant)
    }
    /// The motion of one who blocks it.
    pub fn guard(&self, row: u8, low: bool, quadrant: u8) -> Option<u16> {
        self.entry(1, row, low, quadrant)
    }
    fn entry(&self, table: usize, row: u8, low: bool, quadrant: u8) -> Option<u16> {
        if quadrant >= 4 {
            return None;
        }
        self.0[table]
            .get(usize::from(row) * COLUMNS + usize::from(low) * 4 + usize::from(quadrant))
            .copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reaction_index_cannot_wrap_into_another_row() -> Result<()> {
        let data: Vec<_> = (1..=(ROWS * COLUMNS) as u16)
            .chain(101..=(100 + ROWS * COLUMNS) as u16)
            .flat_map(u16::to_le_bytes)
            .collect();
        let t = Reactions::read(&data)?;
        assert_eq!(t.action(0, false, 3), Some(4));
        assert_eq!(t.action(63, true, 3), Some(512));
        assert_eq!(t.guard(0, true, 1), Some(106));
        assert_eq!(t.guard(63, true, 3), Some(612));
        assert_eq!(t.action(1, false, 4), None);
        assert_eq!(t.guard(64, false, 0), None);
        assert_eq!(t.action(64, false, 0), None);
        assert!(Reactions::read(&data[1..]).is_err());
        assert!(Reactions::read(&[0; SIZE]).is_err());
        assert!(extract(b"PS-X EXE").is_err());
        Ok(())
    }
}
