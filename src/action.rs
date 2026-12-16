//! The directory in block one selects motion clips and actions using the
//! same one-based slot. The final descriptor holds the stream end offset.
use anyhow::{Context, Result, ensure};

pub const HEADERS: usize = 54;
// Ordinary fighter banks use indices 0..43. Twenty motions from
// the shared bank also read pairs 44 and 45.
pub const PAIRS: usize = 46;
const LEGACY_SIZE: usize = HEADERS * 8 + 44 * 2;
pub const TABLE_SIZE: usize = HEADERS * 8 + PAIRS * 2;

/// A local disc export of the shared action records. Skip the entry at
/// index zero, which is an inline-header marker, not a table reference.
pub struct Tables<'a>(&'a [u8]);
impl<'a> Tables<'a> {
    pub fn read(data: &'a [u8]) -> Result<Self> {
        ensure!(
            matches!(data.len(), LEGACY_SIZE | TABLE_SIZE),
            "wrong action table size"
        );
        Ok(Self(data))
    }
    fn header(&self, index: u8) -> Result<&'a [u8]> {
        ensure!(
            (1..=HEADERS).contains(&(index as usize)),
            "unknown shared action header"
        );
        let pos = (index as usize - 1) * 8;
        Ok(&self.0[pos..pos + 8])
    }
    fn pair(&self, index: u8) -> Result<[u8; 2]> {
        let pos = HEADERS * 8 + 2 * index as usize;
        Ok(self
            .0
            .get(pos..pos + 2)
            .context("action pair outside table")?
            .try_into()?)
    }
}
pub struct Directory<'a> {
    data: &'a [u8],
    base: u16,
    limit: u16,
}
#[derive(Debug)]
pub struct Action<'a> {
    pub id: u16,
    pub clip: usize,
    pub flags: u32,
    /// Raw phase markers, still in the disc's one-based numbering.
    pub markers: [u8; 3],
    pub pair: [u8; 2],
    pub shared: Option<u8>,
    pub script: &'a [u8],
}
fn half(b: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        b.get(at..at + 2)
            .context("truncated action offset")?
            .try_into()?,
    ))
}
impl<'a> Directory<'a> {
    pub fn read(data: &'a [u8], clips: usize) -> Result<Self> {
        let base = half(data, 0)?;
        let limit = half(data, 2)?;
        ensure!(
            limit > base && usize::from(limit - base - 1) == clips,
            "action and motion counts disagree"
        );
        let mut prev = 8 + clips * 4;
        for i in 0..=clips {
            let next = half(data, 4 + 4 * i)? as usize;
            ensure!(
                next >= prev && next <= data.len() && next.is_multiple_of(2),
                "bad action offset {i}"
            );
            prev = next;
        }
        Ok(Self { data, base, limit })
    }
    pub fn ids(&self) -> std::ops::Range<u16> {
        self.base + 1..self.limit
    }
    pub fn action(&self, id: u16, tables: &Tables<'a>) -> Result<Action<'a>> {
        ensure!(self.ids().contains(&id), "action outside bank");
        let index = usize::from(id - self.base);
        let at = 4 * index;
        let start = half(self.data, at)? as usize;
        let end = half(self.data, at + 4)? as usize;
        let body = &self.data[start..end];
        let shared = self.data[at + 2];
        let (h, script) = if shared == 0 {
            body.split_at_checked(8)
                .context("missing inline action header")?
        } else {
            (tables.header(shared)?, body)
        };
        let flags = u32::from_le_bytes(h[..4].try_into()?);
        let markers = if shared == 0 {
            [h[4], h[5], h[6]]
        } else {
            [h[4], self.data[at + 3], self.data[at + 3]]
        };
        Ok(Action {
            id,
            clip: index - 1,
            flags,
            markers,
            pair: tables.pair(h[7])?,
            shared: (shared != 0).then_some(shared),
            script,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_legacy_table_can_only_read_its_own_pairs() -> Result<()> {
        let data = [0; TABLE_SIZE];
        let legacy = Tables::read(&data[..LEGACY_SIZE])?;
        assert!(legacy.pair(43).is_ok());
        assert!(legacy.pair(44).is_err());
        assert!(Tables::read(&data[..TABLE_SIZE - 1]).is_err());
        let full = Tables::read(&data)?;
        assert!(full.pair(45).is_ok());
        assert!(full.pair(46).is_err());
        Ok(())
    }
    #[test]
    fn inline_and_shared_actions_use_different_marker_sources() -> Result<()> {
        let mut bytes = vec![0, 4, 3, 4, 16, 0, 0, 44, 28, 0, 1, 19, 28, 0, 0, 0];
        bytes.extend([1, 2, 3, 4, 2, 4, 21, 0, 7, 8, 9, 10]);
        let mut data = [0; TABLE_SIZE];
        data[..8].copy_from_slice(&[5, 6, 7, 8, 1, 12, 15, 1]);
        data[HEADERS * 8..HEADERS * 8 + 4].copy_from_slice(&[3, 4, 5, 6]);
        let tables = Tables::read(&data)?;
        let d = Directory::read(&bytes, 2)?;
        let a = d.action(1025, &tables)?;
        assert_eq!((a.clip, a.markers, a.pair), (0, [2, 4, 21], [3, 4]));
        assert_eq!(a.script, [7, 8, 9, 10]);
        let a = d.action(1026, &tables)?;
        assert_eq!((a.clip, a.markers, a.pair), (1, [1, 19, 19], [5, 6]));
        assert!(a.script.is_empty());
        assert!(d.action(1024, &tables).is_err() && d.action(1027, &tables).is_err());
        assert!(Directory::read(&bytes, 1).is_err());
        Ok(())
    }
    #[test]
    fn invalid_pointers_and_table_ids_do_not_cross_banks() -> Result<()> {
        let mut bytes = [0, 0, 2, 0, 12, 0, 55, 0, 12, 0, 0, 0];
        let tables = Tables::read(&[0; TABLE_SIZE])?;
        assert!(Directory::read(&bytes, 1)?.action(1, &tables).is_err());
        bytes[6] = 0;
        assert!(Directory::read(&bytes, 1)?.action(1, &tables).is_err());
        for bad in [0, 11, 14, 255] {
            bytes[8] = bad;
            assert!(Directory::read(&bytes, 1).is_err());
        }
        assert!(Tables::read(&[]).is_err());
        Ok(())
    }
}
