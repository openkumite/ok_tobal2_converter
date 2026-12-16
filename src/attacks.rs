//! Opening attack IDs from block zero of a fighter bank.
//! State and command recognition belong to the game. This reader only
//! indexes the rows used by the ordinary, unchained attack path.
use anyhow::{Result, ensure};

/// The two sets of five attack rows are 49 halfwords apart. Each row
/// contains five opponent-relative variants. Keep repeated IDs since
/// several variants can deliberately converge on the same move.
pub struct Attacks<'a>(&'a [u8]);

impl<'a> Attacks<'a> {
    /// Four-byte placeholders and common motion banks have no fighter table.
    pub fn read(bytes: &'a [u8]) -> Result<Self> {
        ensure!(
            bytes.len() == 1044,
            "expected a Tobal 2 fighter command block"
        );
        Ok(Self(bytes))
    }

    /// Return a disc action ID. Zero is an empty entry. This is not a
    /// zero-based clip index. Some fighters can reference a shared bank.
    pub fn action(&self, set: usize, row: usize, variant: usize) -> Option<u16> {
        if set >= 2 || row >= 5 || variant >= 5 {
            return None;
        }
        let offset = 2 * (153 + 49 * set + 5 * row + variant);
        let id = u16::from_le_bytes([self.0[offset], self.0[offset + 1]]);
        (id != 0).then_some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rows_use_the_original_stride_and_keep_empty_slots() {
        let mut b = [0; 1044];
        b[306..308].copy_from_slice(&0x1234u16.to_le_bytes());
        b[452..454].copy_from_slice(&0x6789u16.to_le_bytes());
        let attacks = Attacks::read(&b).unwrap();
        assert_eq!(attacks.action(0, 0, 0), Some(0x1234));
        assert_eq!(attacks.action(1, 4, 4), Some(0x6789));
        assert_eq!(attacks.action(0, 0, 1), None);
        assert_eq!(attacks.action(2, 0, 0), None);
        assert_eq!(attacks.action(0, 5, 0), None);
        assert_eq!(attacks.action(0, 0, usize::MAX), None);
        assert!(Attacks::read(&b[..4]).is_err());
        assert!(Attacks::read(&b[..1043]).is_err());
    }

    #[test]
    #[ignore = "needs a local SLPM-86033 export including parts/actions.bin"]
    fn ps1_opening_action_selection() -> Result<()> {
        use crate::{
            action::{Directory, Tables},
            motion::Bank,
        };
        use anyhow::Context;
        use sha2::{Digest, Sha256};
        use std::fs::read;
        let root = std::path::PathBuf::from(
            std::env::var_os("OK_TOBAL2_EXPORT").context("OK_TOBAL2_EXPORT")?,
        )
        .join("parts");
        let shared = read(root.join("actions.bin"))?;
        let tables = Tables::read(&shared)?;
        let mut hash = Sha256::new();
        for id in [616, 618] {
            let block = |i| read(root.join(format!("{id:04}_{i:03}.bin")));
            let data = block(0)?;
            let attacks = Attacks::read(&data)?;
            let data = block(1)?;
            let motions = block(2)?;
            let bank = Bank::read(&motions)?;
            let directory = Directory::read(&data, bank.count())?;
            for set in 0..2 {
                for row in 0..5 {
                    for variant in 0..5 {
                        let id = attacks.action(set, row, variant).context("empty attack")?;
                        let move_data = directory.action(id, &tables)?;
                        bank.clip(move_data.clip)?;
                        hash.update(id.to_le_bytes());
                    }
                }
            }
        }
        let expected = [
            0x80, 0xa5, 0x69, 0xfb, 0xfc, 0x14, 0xa7, 0x3a, 0x68, 0x47, 0xdb, 0x8e, 0xab, 0xe5,
            0xdb, 0xe5, 0xbb, 0x4, 0xe5, 0x6, 0x63, 0xe3, 0x47, 0xb, 0xb2, 0xda, 0xf5, 0xed, 0x88,
            0xd6, 0x85, 0xfb,
        ];
        assert_eq!(&hash.finalize()[..], &expected);
        Ok(())
    }
}
