//! PSX TIM textures, VAB sample directories and SPU ADPCM.
use crate::pack::{dword, word};
use image::RgbaImage;

fn colour(c: usize) -> [u8; 4] {
    let channel = |shift: u32| {
        let v = ((c >> shift) & 31) as u8;
        (v << 3) | (v >> 2)
    };
    [
        channel(0),
        channel(5),
        channel(10),
        if c == 0 { 0 } else { 255 },
    ]
}
fn block(data: &[u8]) -> Option<(usize, usize, &[u8], &[u8])> {
    let (w, h) = (word(data, 8)?, word(data, 10)?);
    let size = 12 + 2 * w * h;
    if w == 0 || h == 0 || w > 1024 || h > 512 || dword(data, 0)? != size {
        return None;
    }
    Some((w, h, data.get(12..size)?, &data[size..]))
}
pub struct Texture<'a> {
    pub width: usize,
    pub height: usize,
    pub palettes: usize,
    pub size: usize,
    depth: usize,
    pixels: &'a [u8],
    clut: &'a [u8],
}
impl<'a> Texture<'a> {
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        if dword(bytes, 0)? != 16 {
            return None;
        }
        let (depth, per) = match dword(bytes, 4)? {
            8 => (4, 16),
            9 => (8, 256),
            2 => (16, 0),
            3 => (24, 0),
            _ => return None,
        };
        let mut tail = &bytes[8..];
        let mut clut = &[][..];
        let mut palettes = 1;
        if per != 0 {
            let (_, _, colours, rest) = block(tail)?;
            palettes = colours.len() / (per * 2);
            if palettes == 0 || colours.len() != palettes * per * 2 {
                return None;
            }
            clut = colours;
            tail = rest;
        }
        let (w, height, pixels, rest) = block(tail)?;
        let width = w * 16 / depth;
        if width == 0 {
            return None;
        }
        Some(Self {
            width,
            height,
            palettes,
            size: bytes.len() - rest.len(),
            depth,
            pixels,
            clut,
        })
    }
    pub fn image(&self, palette: usize) -> Option<RgbaImage> {
        if palette >= self.palettes {
            return None;
        }
        let mut rgba = Vec::with_capacity(self.width * self.height * 4);
        for row in self.pixels.chunks_exact(self.pixels.len() / self.height) {
            for x in 0..self.width {
                let c = match self.depth {
                    4 => colour(word(
                        self.clut,
                        2 * (palette * 16 + usize::from((row[x / 2] >> (4 * (x % 2))) & 15)),
                    )?),
                    8 => colour(word(self.clut, 2 * (palette * 256 + row[x] as usize))?),
                    16 => colour(word(row, 2 * x)?),
                    _ => [row[x * 3], row[x * 3 + 1], row[x * 3 + 2], 255],
                };
                rgba.extend(c);
            }
        }
        RgbaImage::from_raw(self.width as u32, self.height as u32, rgba)
    }
}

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
/// Character texture uploads keep palettes and packed pixels in separate
/// VRAM rectangles. Preserve every rectangle and its coordinates.
pub fn uploads(data: &[u8]) -> Option<Vec<(usize, usize, Texture<'_>)>> {
    let n = dword(data, 0)?;
    if n > 1024 {
        return None;
    }
    let mut pos = 4;
    let mut palettes = vec![];
    let mut textures = vec![];
    for _ in 0..n {
        let x = word(data, pos)?;
        let y = word(data, pos + 2)?;
        let kind = dword(data, pos + 4)?;
        let w = word(data, pos + 8)?;
        let h = word(data, pos + 10)?;
        if w == 0 || h == 0 || w > 1024 || h > 512 {
            return None;
        }
        pos += 12;
        let bytes = data.get(pos..pos + 2 * w * h)?;
        pos += bytes.len();
        if kind == 256 {
            palettes.push(bytes);
            continue;
        }
        let (depth, colors) = match kind {
            0 => (4, 16),
            1 => (8, 256),
            _ => return None,
        };
        let p = palettes.iter().position(|p| p.len() == colors * 2)?;
        let clut = palettes.remove(p);
        textures.push((
            x,
            y,
            Texture {
                width: w * 16 / depth,
                height: h,
                palettes: 1,
                size: bytes.len(),
                depth,
                pixels: bytes,
                clut,
            },
        ));
    }
    Some(textures)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colour_and_bounds() {
        let mut bytes = vec![
            16, 0, 0, 0, 2, 0, 0, 0, 16, 0, 0, 0, 0, 0, 0, 0, 2, 0, 1, 0, 0, 0, 31, 0,
        ];
        let t = Texture::parse(&bytes).unwrap();
        assert_eq!(t.image(0).unwrap().as_raw(), &[0, 0, 0, 0, 255, 0, 0, 255]);
        assert!(t.image(1).is_none());
        bytes.pop();
        assert!(Texture::parse(&bytes).is_none());
    }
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
