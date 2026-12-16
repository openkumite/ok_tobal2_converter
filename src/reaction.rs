//! Shared reaction motion IDs. SLPM-86033 selects a row for the attack
//! and a column for the defender's stance and orientation (0x80050c98).
use crate::blocks::dword;
use anyhow::{Context, Result, ensure};

pub const FILE: &str = "parts/reactions.bin";
const ROWS: usize = 64;
const COLUMNS: usize = 8;
const SIZE: usize = ROWS * COLUMNS * 2;
/// Read the 64 common rows. Higher rows reference other motion banks.
pub fn extract(exe: &[u8]) -> Result<Vec<u8>> {
    ensure!(exe.starts_with(b"PS-X EXE"), "expected SLPM-86033");
    let base = dword(exe, 0x18)
        .and_then(|x| x.checked_sub(2048))
        .context("bad EXE load address")?;
    let at = 0x800c8cfcusize
        .checked_sub(base)
        .context("invalid reaction table address")?;
    let bytes = exe
        .get(at..at + SIZE * 2)
        .context("truncated reaction table")?;
    // Each motion ID shares an entry with a second field. The native
    // grounded hit path only reads the first halfword.
    let data: Vec<_> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|a| [a[0], a[1]])
        .collect();
    Reactions::read(&data)?;
    Ok(data)
}

pub struct Reactions([u16; ROWS * COLUMNS]);
impl Reactions {
    pub fn read(data: &[u8]) -> Result<Self> {
        ensure!(data.len() == SIZE, "invalid reaction table length");
        let ids = std::array::from_fn(|i| u16::from_le_bytes([data[i * 2], data[i * 2 + 1]]));
        ensure!(
            ids.iter().all(|n| (1..=768).contains(n)),
            "invalid reaction action"
        );
        Ok(Self(ids))
    }
    pub fn action(&self, row: u8, low: bool, quadrant: u8) -> Option<u16> {
        if quadrant >= 4 {
            return None;
        }
        self.0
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
            .flat_map(u16::to_le_bytes)
            .collect();
        let t = Reactions::read(&data)?;
        assert_eq!(t.action(0, false, 3), Some(4));
        assert_eq!(t.action(63, true, 3), Some(512));
        assert_eq!(t.action(1, false, 4), None);
        assert_eq!(t.action(64, false, 0), None);
        assert!(Reactions::read(&data[1..]).is_err());
        assert!(Reactions::read(&[0; SIZE]).is_err());
        assert!(extract(b"PS-X EXE").is_err());
        Ok(())
    }
}
