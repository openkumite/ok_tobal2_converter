//! VAB sample directories and SPU ADPCM.
use crate::blocks::word;
/// Return ranges into the VB body. The first of the 256 size words is reserved.
pub fn sample_ranges(vh: &[u8], len: usize) -> Option<Vec<std::ops::Range<usize>>> {
    if !vh.starts_with(b"pBAV") {
        return None;
    }
    let samples = word(vh, 22)?;
    let offset = 32 + 128 * 16 + word(vh, 18)? * 16 * 32;
    if samples > 255 || offset + 512 > vh.len() {
        return None;
    }
    let mut start = 0;
    let mut ranges = vec![];
    for i in 1..=samples {
        let end = start + 8 * word(vh, offset + i * 2)?;
        if end > len {
            return None;
        }
        ranges.push(start..end);
        start = end;
    }
    Some(ranges)
}
pub fn spu(data: &[u8]) -> Vec<i16> {
    let mut out = Vec::with_capacity(data.len() / 16 * 28);
    let mut last = [0i32; 2];
    for block in data.as_chunks::<16>().0 {
        let shift = block[0] & 15;
        let Some(&(a, b)) =
            [(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)].get((block[0] >> 4) as usize)
        else {
            break;
        };
        for x in &block[2..] {
            for nibble in [x & 15, x >> 4] {
                let sample = ((i32::from(nibble) << 28) >> 16) >> shift;
                let sample =
                    (sample + ((a * last[0] + b * last[1] + 32) >> 6)).clamp(-32768, 32767);
                out.push(sample as i16);
                last = [sample, last[0]];
            }
        }
        if block[1] & 1 != 0 {
            break;
        }
    }
    out
}
/// Small voices and effects are cheap to seek as PCM in a browser.
pub fn wav(samples: &[i16], rate: u32) -> Vec<u8> {
    let len = (samples.len() * 2) as u32;
    let mut data = b"RIFF".to_vec();
    data.extend((36 + len).to_le_bytes());
    data.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    data.extend(rate.to_le_bytes());
    data.extend((rate * 2).to_le_bytes());
    data.extend(b"\x02\0\x10\0data");
    data.extend(len.to_le_bytes());
    for s in samples {
        data.extend(s.to_le_bytes());
    }
    data
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn samples_are_signed_low_nibble_first() {
        let mut b = [0u8; 32];
        b[1] = 1;
        b[2] = 0x8f;
        let pcm = spu(&b);
        assert_eq!(pcm.len(), 28);
        assert_eq!(pcm[..2], [-4096, -32768]);
        assert_eq!(wav(&pcm, 22050).len(), 100);
    }
    #[test]
    fn bad_banks_do_not_overrun() {
        let mut h = vec![0u8; 2592];
        h[..4].copy_from_slice(b"pBAV");
        h[22] = 1;
        h[2082] = 2;
        assert!(sample_ranges(&h, 15).is_none());
        assert_eq!(sample_ranges(&h, 16).unwrap()[0], 0..16);
    }
}
