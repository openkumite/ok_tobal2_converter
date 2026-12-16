//! Tobal 2 character blocks (0x0b). Each 256 output bytes start a new
//! four-bit mode. Codewords can straddle bytes and block boundaries.
use crate::blocks::dword;
use anyhow::{Context, Result, ensure};
struct Bits<'a> {
    data: &'a [u8],
    bit: usize,
}
impl Bits<'_> {
    fn take(&mut self, n: usize) -> Result<usize> {
        let p = self.bit / 8;
        let shift = self.bit % 8;
        let bytes = self
            .data
            .get(p..p + (shift + n).div_ceil(8))
            .context("truncated 0x0b stream")?;
        let mut value = 0;
        for (i, &b) in bytes.iter().enumerate() {
            value |= usize::from(b) << (i * 8)
        }
        self.bit += n;
        Ok((value >> shift) & ((1 << n) - 1))
    }
    fn run(&mut self) -> Result<usize> {
        if self.take(1)? == 0 {
            return Ok(1);
        }
        if self.take(1)? == 0 {
            return Ok(2);
        }
        match self.take(4)? {
            0 => self.take(8),
            n => Ok(n),
        }
    }
}
pub fn decode(data: &[u8]) -> Result<Vec<u8>> {
    let header = dword(data, 0).context("missing compression header")?;
    let size = header >> 8;
    ensure!(
        header & 255 == 11 && size.is_multiple_of(4),
        "invalid 0x0b header"
    );
    let mut bits = Bits { data, bit: 32 };
    let mut dst = vec![0u8; size];
    for block in dst.chunks_mut(256) {
        let mode = bits.take(4)?;
        ensure!(mode <= 6, "unknown 0x0b mode {mode}");
        if mode == 0 {
            for b in block {
                *b = bits.take(8)? as u8;
            }
            continue;
        }
        let width = 4 << ((mode - 1) / 2);
        let count = block.len() * 8 / width;
        let mut dictionary = [0; 16];
        let mut cursor = 0;
        let mut index = 0;
        while index < count {
            let n = bits.run()?;
            ensure!(n > 0 && n <= count - index, "invalid 0x0b run");
            let cached = mode.is_multiple_of(2);
            cursor = (cursor + 1) & ((1 << (width / 4)) - 1);
            let value = if cached && bits.take(1)? != 0 {
                dictionary[if width == 4 {
                    cursor
                } else {
                    bits.take(width / 4)?
                }]
            } else {
                bits.take(width)?
            };
            dictionary[cursor] = value;
            for j in index..index + n {
                match width {
                    4 => block[j / 2] |= (value as u8) << ((j % 2) * 4),
                    8 => block[j] = value as u8,
                    _ => block[j * 2..j * 2 + 2].copy_from_slice(&(value as u16).to_le_bytes()),
                }
            }
            index += n;
        }
    }
    Ok(dst)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nibble_runs_and_truncation() {
        assert_eq!(decode(&[11, 4, 0, 0, 0x31, 2, 0, 0]).unwrap(), [0; 4]);
        assert!(decode(&[11, 4, 0, 0, 0x31]).is_err());
        assert!(decode(&[11, 4, 0, 0, 0xf]).is_err());
        assert!(decode(&[11, 4, 0, 0, 0x33, 0]).is_err());
    }
    #[test]
    fn raw_misaligned() {
        assert_eq!(
            decode(&[11, 4, 0, 0, 0x10, 0x32, 0x54, 0x76, 8]).unwrap(),
            [0x21, 0x43, 0x65, 0x87]
        );
    }
}
