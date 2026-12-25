//! PS1 image transfers used by the match. Keep the original page and
//! palette coordinates so a packet can select a palette independently.
use crate::blocks::{dword, parts, word};
use crate::texture::Texture;
use anyhow::{Context, Result, ensure};

const WORDS: usize = 1024 * 512;
pub struct Vram(Vec<u16>);
impl Default for Vram {
    fn default() -> Self {
        Self(vec![0; WORDS])
    }
}
impl Vram {
    fn write(&mut self, x: usize, y: usize, w: usize, h: usize, bytes: &[u8]) -> Result<()> {
        ensure!(
            w > 0 && h > 0 && x + w <= 1024 && y + h <= 512 && bytes.len() == 2 * w * h,
            "invalid Tobal 2 image bounds"
        );
        for (dy, row) in bytes.chunks_exact(w * 2).enumerate() {
            let start = (y + dy) * 1024 + x;
            for (pix, raw) in self.0[start..start + w]
                .iter_mut()
                .zip(row.as_chunks::<2>().0)
            {
                *pix = u16::from_le_bytes(*raw);
            }
        }
        Ok(())
    }

    /// Commands can upload several independent images into one texture page.
    pub fn upload(&mut self, b: &[u8]) -> Result<()> {
        let count = dword(b, 0).context("missing transfer count")?;
        ensure!((1..=1024).contains(&count), "invalid transfer count");
        let mut at = 4;
        for _ in 0..count {
            let field = |offset| word(b, at + offset).context("short transfer header");
            let (x, y, w, h) = (field(0)?, field(2)?, field(8)?, field(10)?);
            ensure!(x + w <= 1024 && y + h <= 512, "transfer outside PS1 VRAM");
            at += 12;
            let end = at + 2 * w * h;
            self.write(x, y, w, h, b.get(at..end).context("short image transfer")?)?;
            at = end;
        }
        Ok(())
    }
    pub fn hud(&mut self, id: usize, b: &[u8]) -> Result<()> {
        let images = match id {
            1089 => dword(b, 0)
                .and_then(|n| n.checked_mul(8))
                .and_then(|n| n.checked_add(4))
                .and_then(|i| b.get(i..)),
            1093 | 1097 | 1100 => parts(b).get(1).copied(),
            _ => None,
        };
        self.upload(images.context("missing HUD transfers")?)
    }
    pub fn tim(&mut self, t: &Texture<'_>) -> Result<()> {
        let [x, y] = t.origin;
        let [cx, cy] = t.palette_origin;
        if !t.clut.is_empty() {
            let w = t.palette_stride;
            ensure!(w > 0, "empty palette");
            self.write(cx, cy, w, t.clut.len() / (2 * w), t.clut)?;
        }
        self.write(x, y, t.width * t.depth / 16, t.height, t.pixels)
    }
    /// Decode the 4, 8 or 16 bit texel addressed by a GPU packet. A zero
    /// word is transparent. The high bit belongs to the blending mode.
    #[inline]
    pub fn texel(&self, page: u16, clut: u16, u: u8, v: u8) -> u16 {
        self.sampler(page, clut).texel(u, v)
    }
    /// What all texels of one packet have in common, worked out once.
    #[inline]
    pub fn sampler(&self, page: u16, clut: u16) -> Sampler<'_> {
        let depth = u32::from((page >> 7) & 3);
        Sampler {
            // (it is always as large; without a page nothing is seen)
            words: self.0.first_chunk().filter(|_| depth != 3),
            x: usize::from(page & 15) * 64,
            y: usize::from(page & 16) * 16,
            clut: usize::from(clut & 0x7fff) * 16,
            depth: depth.min(2),
        }
    }
}
/// Reads the texels of one page through one palette.
#[derive(Clone, Copy)]
pub struct Sampler<'a> {
    words: Option<&'a [u16; WORDS]>,
    x: usize,
    y: usize,
    clut: usize,
    depth: u32,
}
impl Sampler<'_> {
    #[inline(always)]
    pub fn texel(&self, u: u8, v: u8) -> u16 {
        let Some(words) = self.words else { return 0 };
        let (px, y) = (usize::from(u), self.y + usize::from(v));
        let packed = words[(1024 * y + ((self.x + (px >> (2 - self.depth))) & 1023)) % WORDS];
        if self.depth == 2 {
            return packed;
        }
        let bits = 4 << self.depth;
        let index = (packed >> ((px * bits) & 15)) & ((1 << bits) - 1);
        words[(self.clut + usize::from(index)) % WORDS]
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn palette_index_is_independent_of_upload_order() -> Result<()> {
        let mut mem = Vram::default();
        mem.write(64, 256, 1, 1, &[0x12, 0x30])?;
        mem.write(16, 2, 4, 1, &[0, 0, 11, 0, 22, 0, 33, 0])?;
        assert_eq!(
            [0, 1, 2, 3].map(|u| mem.texel(17, 129, u, 0)),
            [22, 11, 0, 33]
        );
        assert_eq!(mem.texel(17 | 256, 0, 0, 0), 0x3012);
        assert!(mem.upload(&[1, 0, 0, 0, 0]).is_err());
        assert!(mem.hud(1089, &[255; 4]).is_err());
        Ok(())
    }
}
