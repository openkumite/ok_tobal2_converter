//! Checked little-endian scalars and block directories shared by the
//! desktop exporter and the portable draw-list reader.
pub fn word(b: &[u8], i: usize) -> Option<usize> {
    Some(u16::from_le_bytes(b.get(i..i.checked_add(2)?)?.try_into().ok()?) as usize)
}
pub fn dword(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?) as usize)
}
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
}
