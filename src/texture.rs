//! Read TIM images and resolve texture-page and palette locations to
//! the local coordinates of a texture in a converted arena.
use crate::blocks::{dword, word};
#[cfg(feature = "cli")]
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
    if !(1..=1024).contains(&w) || !(1..=512).contains(&h) {
        return None;
    }
    let size = 12 + 2 * w * h;
    if dword(data, 0)? != size {
        return None;
    }
    Some((w, h, data.get(12..size)?, &data[size..]))
}
pub struct Texture<'a> {
    pub width: usize,
    pub height: usize,
    pub palettes: usize,
    pub size: usize,
    pub(crate) depth: usize,
    pub(crate) origin: [usize; 2],
    pub(crate) palette_origin: [usize; 2],
    pub(crate) palette_stride: usize,
    pub(crate) pixels: &'a [u8],
    pub(crate) clut: &'a [u8],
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
        let mut palette_origin = [0; 2];
        let mut palette_stride = 0;
        if per != 0 {
            palette_origin = [word(tail, 4)?, word(tail, 6)?];
            palette_stride = word(tail, 8)?;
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
            origin: [word(tail, 4)?, word(tail, 6)?],
            palette_origin,
            palette_stride,
            pixels,
            clut,
        })
    }
    #[cfg(feature = "cli")]
    pub fn image(&self, palette: usize) -> Option<RgbaImage> {
        RgbaImage::from_raw(self.width as u32, self.height as u32, self.rgba(palette)?)
    }
    pub fn rgba(&self, palette: usize) -> Option<Vec<u8>> {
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
        Some(rgba)
    }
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
            palettes.push(([x, y], w, bytes));
            continue;
        }
        let (depth, colors) = match kind {
            0 => (4, 16),
            1 => (8, 256),
            _ => return None,
        };
        let p = palettes
            .iter()
            .position(|(_, _, p)| p.len() == colors * 2)?;
        let (palette_origin, palette_stride, clut) = palettes.remove(p);
        textures.push((
            x,
            y,
            Texture {
                width: w * 16 / depth,
                height: h,
                palettes: 1,
                size: bytes.len(),
                depth,
                origin: [x, y],
                palette_origin,
                palette_stride,
                pixels: bytes,
                clut,
            },
        ));
    }
    Some(textures)
}

/// Find word-aligned TIMs and preserve the offsets used by the gallery.
pub fn scan(bytes: &[u8]) -> impl Iterator<Item = (usize, Texture<'_>)> {
    let mut offset = 0;
    std::iter::from_fn(move || {
        while bytes.len().saturating_sub(offset) >= 20 {
            let at = offset;
            if let Some(texture) = Texture::parse(&bytes[at..]) {
                offset += texture.size.next_multiple_of(4);
                return Some((at, texture));
            }
            offset += 4;
        }
        None
    })
}

#[derive(Debug, PartialEq, Eq)]
pub struct Mapping {
    /// Index in the texture list supplied to resolve.
    pub texture: usize,
    pub palette: usize,
    /// Pixel coordinates in packet order. For triangles use only the first three.
    pub uv: [[u16; 2]; 4],
}

impl Texture<'_> {
    fn palette(&self, clut: usize) -> Option<usize> {
        if self.depth == 16 {
            return Some(0);
        }
        let [x, y] = self.palette_origin;
        let stride = self.palette_stride;
        let colors = 1usize << self.depth;
        let column = ((clut & 63) * 16).checked_sub(x)?;
        let row = (clut >> 6).checked_sub(y)?;
        if column + colors > stride {
            return None;
        }
        let at = row * stride + column;
        (at.is_multiple_of(colors) && at / colors < self.palettes).then_some(at / colors)
    }
}

/// Resolve only packets whose corners and palette are present in the same
/// upload. A stage can also reference dynamic textures outside its bundle.
pub fn resolve(
    face: &crate::geometry::Face<'_>,
    textures: &[(usize, Texture<'_>)],
) -> Option<Mapping> {
    let base = match face.opcode {
        28..=31 => 8,
        34 | 35 => 4,
        _ => return None,
    };
    let data = face.packet.get(base..)?;
    let clut = word(data, 2)?;
    let page = word(data, 6)?;
    let depth = 4 << ((page >> 7) & 3);
    if depth > 16 {
        return None;
    }
    let page_x = (page & 15) * 64;
    let page_y = (page & 16) * 16;
    textures
        .iter()
        .enumerate()
        .rev()
        .find_map(|(texture, (_, t))| {
            if t.depth != depth {
                return None;
            }
            let palette = t.palette(clut)?;
            let mut uv = [[0; 2]; 4];
            for (index, offset) in [0, 4, 8, 10]
                .into_iter()
                .take(face.indices().len())
                .enumerate()
            {
                let x = (page_x * (16 / depth) + usize::from(*data.get(offset)?))
                    .checked_sub(t.origin[0] * (16 / depth))?;
                let y = (page_y + usize::from(*data.get(offset + 1)?)).checked_sub(t.origin[1])?;
                if x >= t.width || y >= t.height {
                    return None;
                }
                uv[index] = [x as u16, y as u16];
            }
            Some(Mapping {
                texture,
                palette,
                uv,
            })
        })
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
        assert_eq!(t.rgba(0).unwrap(), &[0, 0, 0, 0, 255, 0, 0, 255]);
        assert!(t.rgba(1).is_none());
        bytes.pop();
        assert!(Texture::parse(&bytes).is_none());
    }
    #[test]
    fn page_palette_and_coordinates_must_all_match() {
        // A four-pixel row at page 1, V=9. Two palettes on separate rows.
        let mut bytes = vec![0; 4];
        for v in [16u32, 8, 76] {
            bytes.extend(v.to_le_bytes());
        }
        for v in [32u16, 5, 16, 2] {
            bytes.extend(v.to_le_bytes());
        }
        bytes.extend([0; 64]);
        bytes.extend(14u32.to_le_bytes());
        for v in [64u16, 9, 1, 1, 0x3210] {
            bytes.extend(v.to_le_bytes());
        }
        let textures: Vec<_> = scan(&bytes).collect();
        assert_eq!(textures.len(), 1);
        assert_eq!(textures[0].0, 4);
        for i in 0..bytes.len() {
            assert!(scan(&bytes[..i]).next().is_none());
        }

        let mut scene = vec![0; 16];
        scene[0] = 16;
        for v in [72u32, 40, 72, 92, 1, 0, 4, 29, 1, 0] {
            scene.extend(v.to_le_bytes())
        }
        scene.extend([0; 32]);
        // Colors, CLUT and page are independent fields in a textured quad.
        scene.extend([
            0, 1, 2, 3, 0, 0, 0, 0, 0, 9, 0x82, 1, 1, 9, 1, 0, 2, 9, 3, 9,
        ]);
        let sample = |b: &[u8]| {
            let geometry = crate::geometry::Geometry::arena(&[&[], &[0; 4], b])?;
            resolve(&geometry.faces[0], &textures)
        };
        assert_eq!(
            sample(&scene),
            Some(Mapping {
                texture: 0,
                palette: 1,
                uv: [[0, 0], [1, 0], [2, 0], [3, 0]]
            })
        );
        for (field, bad) in [(10, 0x83), (14, 2), (14, 129), (18, 4), (19, 10)] {
            let mut wrong = scene.clone();
            wrong[88 + field] = bad;
            assert!(sample(&wrong).is_none());
        }
    }
}
