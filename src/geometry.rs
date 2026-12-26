//! Read figures and arena geometry directly from unpacked player data.
//! Keep local coordinates and matrix selectors until the native game
//! supplies the animated pose. Index slots can be rebound between faces.
use crate::blocks::{dword, word};

#[derive(Debug, Clone, Copy)]
pub struct Vertex {
    pub bone: usize,
    pub position: [i32; 3],
    /// Actor-local normal in signed 12-bit fixed point.
    pub normal: Option<[i32; 3]>,
    /// Which normal of a fighter model that is.
    pub lit: Option<usize>,
    /// Smooth fighter packets store one RGB word per vertex.
    pub color: Option<[u8; 3]>,
}

#[derive(Debug)]
pub struct Face<'a> {
    corners: [usize; 4],
    pub opcode: u8,
    pub normal: Option<[i32; 3]>,
    /// Which normal of a fighter model that is.
    pub lit: Option<usize>,
    /// Per-corner modulation from a stage packet.
    pub shades: [Option<[u8; 3]>; 4],
    /// Flat fighter packets select one entry from the current color group.
    pub color: Option<[u8; 3]>,
    /// Original packet, including any palette, page, color and UV fields.
    pub packet: &'a [u8],
}

impl Face<'_> {
    /// Resolved corners in packet order, including repeated vertices.
    /// This preserves the correspondence with per-corner texture coordinates.
    pub fn indices(&self) -> &[usize] {
        &self.corners[..3 + usize::from(self.opcode & 1)]
    }
}

/// An object of the scenery around a ring, by where its vertices and faces are in the mesh.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scenery {
    pub vertices: std::ops::Range<usize>,
    pub faces: std::ops::Range<usize>,
    /// A sphere around it. The camera sees only what is behind a plane of the arena.
    pub center: [i32; 3],
    pub radius: i32,
}

#[derive(Debug, Default)]
pub struct Geometry<'a> {
    pub vertices: Vec<Vertex>,
    pub faces: Vec<Face<'a>>,
    /// Only of an arena. What is in none of them is the ring, which is drawn 4/3 as large.
    pub scenery: Vec<Scenery>,
}

/// Where each joint is from the one before it: the limbs, then (20..25) a tail, (26, 27) paws, (28, 29) a second
/// neck and a jaw, and (36, 37) the eyes. Joints a body has not are far away.
pub type Dimensions = [[i32; 3]; 38];

fn triple(b: &[u8], at: usize) -> Option<[i32; 3]> {
    let h = |off| word(b, off).map(|n| n as i16 as i32);
    Some([h(at)?, h(at + 2)?, h(at + 4)?])
}
/// What a model says about its body (0x80072a48): records of a kind and their size, up to one of kind zero.
fn record(b: &[u8], kind: usize) -> Option<&[u8]> {
    let mut p: usize = 24;
    loop {
        let (k, size) = (dword(b, p)?, dword(b, p.checked_add(4)?)?);
        if k == 0 || size < 8 {
            return None;
        }
        let end = p.checked_add(size)?;
        if k == kind {
            return b.get(p + 8..end);
        }
        p = end;
    }
}
fn dimensions(b: &[u8]) -> Option<Dimensions> {
    let rows = record(b, 1).filter(|r| r.len() == 304)?;
    let mut offsets = [[0; 3]; 38];
    for (i, row) in offsets.iter_mut().enumerate() {
        *row = triple(rows, i * 8)?;
    }
    Some(offsets)
}
/// A part of a body that changes its shape: a hand that opens, or a paw.
pub struct Shape {
    /// The left and the right hand, then the left and the right paw.
    pub part: usize,
    /// Its first vertex in the mesh.
    pub first: usize,
    /// Where its vertices are in each shape, from the closed hand on.
    pub keys: Vec<Vec<[i32; 3]>>,
}
/// The head of a close-up model, whose vertices and normals another record moves ([`crate::face`]).
pub struct Talk {
    pub points: std::ops::Range<usize>,
    pub normals: std::ops::Range<usize>,
}
/// The part of a fighter model that talks (0x800724e0).
pub fn talk(b: &[u8]) -> Option<Talk> {
    let b = b.get(dword(b, 4)?..)?;
    let row = record(b, 7)?.get(8 + 2 * 44..)?;
    let part = |count: usize, first: usize| {
        let (count, first) = (dword(row, count)?, dword(row, first)? / 8);
        Some(first..first.checked_add(count)?)
    };
    (dword(row, 0)? > 0)
        .then(|| {
            Some(Talk {
                points: part(4, 12)?,
                normals: part(8, 16)?,
            })
        })
        .flatten()
}
/// The most a part can be changed.
pub const OPEN: u8 = 31;
impl Shape {
    /// Where its vertices are, from the first shape (0) to the last ([`OPEN`]) (0x800726a0).
    pub fn blend(&self, weight: u8) -> impl Iterator<Item = [f32; 3]> + '_ {
        let way = usize::from(weight.min(OPEN)) * 128 * (self.keys.len() - 1);
        let (from, part) = (way >> 12, (way & 4095) as f32 / 4096.);
        self.keys[from]
            .iter()
            .zip(&self.keys[from + 1])
            .map(move |(a, b)| std::array::from_fn(|i| a[i] as f32 + (b[i] - a[i]) as f32 * part))
    }
}
/// The parts of a fighter model that change their shape. Of a face that talks see [`talk`].
pub fn shapes(b: &[u8]) -> Vec<Shape> {
    let Some((b, rows)) = dword(b, 4)
        .and_then(|at| b.get(at..))
        .and_then(|b| Some((b, record(b, 7)?)))
    else {
        return Vec::new();
    };
    let read = |part: usize, row: usize| {
        let row = rows.get(8 + row * 44..)?;
        let (keys, bytes, first) = (dword(row, 0)?, dword(row, 4)?, dword(row, 8)?);
        let (v, stop) = (dword(b, 4)?, dword(b, 8)?);
        if !(2..=8).contains(&keys) || first % 8 != 0 {
            return None;
        }
        let points = b.get(v..stop)?;
        let key = |i: usize| {
            let at = dword(row, 12 + i * 4)?;
            let key = points.get(at..at.checked_add(bytes)?)?;
            (0..bytes / 8).map(|i| triple(key, i * 8)).collect()
        };
        let keys = (0..keys).map(key).collect::<Option<_>>()?;
        Some(Shape {
            part,
            first: first / 8,
            keys,
        })
    };
    [0, 1, 3, 4]
        .into_iter()
        .enumerate()
        .filter_map(|(part, row)| read(part, row))
        .collect()
}
/// How high the body of a fighter model stands, in the units of its stats.
pub fn height(b: &[u8]) -> Option<usize> {
    dword(record(b.get(dword(b, 4)?..)?, 2)?, 0)
}

impl<'a> Geometry<'a> {
    /// First, decompressed block of a fighter model, in disc units.
    pub fn fighter(b: &'a [u8]) -> Option<(Dimensions, Self)> {
        if dword(b, 0)? != 0x90000000 {
            return None;
        }
        let b = b.get(dword(b, 4)?..)?;
        let rig = dimensions(b)?;
        let mut mesh = Self::default();
        let first = dword(b, 20)?.checked_add(16)?;
        mesh.batch(b, first, true)?;
        (!mesh.faces.is_empty()).then_some((rig, mesh))
    }
    /// A Quest tile is a single object with a bounded collision stream
    /// preceding its draw list. Index zero is normally the empty tile.
    pub fn room(b: &'a [u8]) -> Option<Self> {
        if dword(b, 0)? != 0x80000003 {
            return None;
        }
        let mut mesh = Self::default();
        let start = dword(b, 4)?;
        if start != 0 {
            let batch = b.get(start..)?;
            let pc = if dword(batch, 16)? as i32 == -4 {
                let bytes = dword(batch, 20)?;
                if bytes < 8 {
                    return None;
                }
                16usize.checked_add(bytes)?
            } else {
                16
            };
            mesh.batch(batch, pc, false)?;
        }
        Some(mesh)
    }

    /// A thing of Quest. A second table of colors can take the place of its own.
    pub fn thing(b: &'a [u8], colors: Option<usize>) -> Option<Self> {
        let mut mesh = Self::default();
        let pc = match dword(b, 16)? as i32 {
            -4 => 16usize.checked_add(dword(b, 20)?)?,
            _ => 16,
        };
        mesh.colored(b, pc, colors, false)?;
        (!mesh.faces.is_empty()).then_some(mesh)
    }

    /// What a fighter throws (record 1087), with the normal and the color of a fighter at each vertex.
    pub fn tool(b: &'a [u8]) -> Option<Self> {
        if dword(b, 0)? != 0x90000000 {
            return None;
        }
        let mut mesh = Self::default();
        mesh.batch(b.get(dword(b, 4)?..)?, 16, true)?;
        (!mesh.faces.is_empty()).then_some(mesh)
    }

    /// Main layers in block 1 and optional scenery in block 2. Unknown
    /// layer types are omitted. A malformed object is skipped as a unit.
    pub fn arena(parts: &[&'a [u8]]) -> Option<Self> {
        let mut mesh = Self::default();
        let main = *parts.get(1)?;
        // Some stages wrap several layers in a second block directory.
        let layers = if dword(main, 0)? == u32::MAX as usize {
            crate::blocks::parts(&main[4..])
        } else {
            vec![main]
        };
        for b in layers {
            if dword(b, 0) == Some(0x80000002)
                && let Some(n @ 0..=1024) = dword(b, 4)
            {
                mesh.objects(b, 8 + 8 * n, n + 1, false);
            }
        }
        if let Some(b) = parts.get(2)
            && let Some(n @ 16..=4096) = dword(b, 0)
        {
            // The first offset doubles as the end of the directory. Its
            // record starts at byte zero, followed by the other objects
            // and a four-byte null terminator.
            if (n - 4).is_multiple_of(12) && n <= b.len() && dword(b, n - 4) == Some(0) {
                mesh.objects(b, 0, (n - 4) / 12, true);
            }
        }
        (!mesh.faces.is_empty()).then_some(mesh)
    }
    fn objects(&mut self, b: &'a [u8], start: usize, count: usize, scenery: bool) {
        for i in 0..count {
            let Some(offset) = dword(b, start + i * 12) else {
                break;
            };
            if offset == 0 {
                continue;
            }
            let Some(block) = b.get(offset..) else {
                continue;
            };
            let (nv, nf) = (self.vertices.len(), self.faces.len());
            if self.batch(block, 16, false).is_none() {
                self.vertices.truncate(nv);
                self.faces.truncate(nf);
            } else if scenery && let Some(center) = triple(b, start + i * 12 + 4) {
                // SLPM-86033 0x8001eb48.
                self.scenery.push(Scenery {
                    vertices: nv..self.vertices.len(),
                    faces: nf..self.faces.len(),
                    center,
                    radius: word(b, start + i * 12 + 10).unwrap_or(0) as i32,
                });
            }
        }
    }
    fn batch(&mut self, b: &'a [u8], pc: usize, fighter: bool) -> Option<()> {
        self.colored(b, pc, None, fighter)
    }
    fn colored(
        &mut self,
        b: &'a [u8],
        mut pc: usize,
        table: Option<usize>,
        fighter: bool,
    ) -> Option<()> {
        let mut f = dword(b, 0)?;
        let mut v = dword(b, 4)?;
        let stop = dword(b, 8)?;
        let end = dword(b, 12)?;
        if !(pc < v && v <= stop && stop <= f && f <= end && end <= b.len()) {
            return None;
        }
        let commands = b.get(..v)?;
        // Fighter colors follow the packets. Op 2 consumes one word for
        // each position, including duplicated seams. Op 1 uses a palette
        // shared by several flat packets until op -7 advances its byte offset.
        let mut normals = stop;
        let mut colors = table.unwrap_or(end);
        let rgb = |offset: usize| -> Option<[u8; 3]> {
            b.get(offset..offset.checked_add(3)?)?.try_into().ok()
        };
        let mut slots = [None; 256];
        let mut bone = 0;
        while pc.checked_add(4)? <= commands.len() {
            let op = dword(commands, pc)? as i32;
            if op == 0 {
                break;
            }
            let arg = dword(commands, pc + 4)?;
            pc += 8;
            match op {
                -3 => bone = arg,
                // SLPM-86033 0x800254e8. The three fields in each
                // tile vertex are signed Y12, X10 and Z10, in eighths
                // of the horizontal and vertical motion coordinates.
                -6 if !fighter => {
                    let count = dword(commands, pc)?;
                    pc += 4;
                    for slot in slots.get_mut(arg..arg.checked_add(count)?)? {
                        if stop - v < 4 || self.vertices.len() >= 100000 {
                            return None;
                        }
                        let raw = dword(b, v)? as i32;
                        v += 4;
                        *slot = Some(self.vertices.len());
                        self.vertices.push(Vertex {
                            bone,
                            position: [
                                (raw << 10 >> 22) * 8,
                                (raw << 20 >> 20) * 8,
                                (raw >> 22) * 8,
                            ],
                            normal: None,
                            lit: None,
                            color: None,
                        });
                    }
                }
                1 | 2 => {
                    let count = dword(commands, pc)?;
                    pc += if op == 1 { 4 } else { 8 };
                    for slot in slots.get_mut(arg..arg.checked_add(count)?)? {
                        if stop - v < 8 || self.vertices.len() >= 100000 {
                            return None;
                        }
                        let [x, y, z] = triple(b, v)?;
                        v += 8;
                        *slot = Some(self.vertices.len());
                        self.vertices.push(Vertex {
                            bone,
                            position: [x, y, z],
                            lit: (op == 2 && fighter).then_some((normals - stop) / 8),
                            normal: if op == 2 && fighter {
                                let normal = triple(b.get(..dword(b, 0)?)?, normals);
                                normals = normals.checked_add(8)?;
                                normal
                            } else {
                                None
                            },
                            color: if op == 2 {
                                let value = rgb(colors);
                                colors = colors.checked_add(4)?;
                                value
                            } else {
                                None
                            },
                        });
                    }
                }
                10 | 11 | 13 | 19 | 24..=35 => {
                    let size = match op & !1 {
                        // (only the corners)
                        10 => 12 + 4 * (op as usize & 1),
                        12 => 24,
                        18 => 16,
                        24 => 8,
                        26 => 8,
                        28 | 30 => 20,
                        32 => 4,
                        34 => 16,
                        _ => return None,
                    };
                    if arg > (end - f) / size || self.faces.len() + arg > 100000 {
                        return None;
                    }
                    for _ in 0..arg {
                        let mut face = [0; 4];
                        for (j, index) in face.iter_mut().enumerate().take(3 + (op as usize & 1)) {
                            // Older stage records store byte offsets into a
                            // word table, later batches store byte indices.
                            let slot = if op < 24 {
                                let offset = dword(b, f + j * 4)?;
                                if !offset.is_multiple_of(4) {
                                    return None;
                                }
                                offset / 4
                            } else {
                                usize::from(*b.get(f + j)?)
                            };
                            *index = (*slots.get(slot)?)?;
                        }
                        self.faces.push(Face {
                            corners: face,
                            opcode: op as u8,
                            lit: (fighter && (24..=29).contains(&op))
                                .then(|| (normals - stop) / 8 + usize::from(b[f + 4])),
                            normal: if fighter && (24..=29).contains(&op) {
                                triple(
                                    b.get(..dword(b, 0)?)?,
                                    normals.checked_add(usize::from(b[f + 4]) * 8)?,
                                )
                            } else {
                                None
                            },
                            shades: if !fighter && matches!(op, 26 | 27 | 30 | 31) {
                                std::array::from_fn(|j| {
                                    colors
                                        .checked_add(usize::from(b[f + 4 + j]) * 4)
                                        .and_then(rgb)
                                })
                            } else {
                                [None; 4]
                            },
                            color: if (24..=31).contains(&op) {
                                rgb(colors.checked_add(usize::from(b[f + 5]) * 4)?)
                            } else {
                                None
                            },
                            packet: &b[f..f + size],
                        });
                        f += size;
                    }
                }
                -7 => colors = colors.checked_add(arg)?,
                3 => normals = normals.checked_add(arg)?,
                6 => {}
                _ => return None,
            }
        }
        (f == end).then_some(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn synthetic_triangle(bone: u32) -> Vec<u8> {
        let mut block = vec![0u8; 76];
        for (i, value) in [72u32, 48, 72, 76, (-3i32) as u32, bone, 1, 0, 3, 32, 1, 0]
            .into_iter()
            .enumerate()
        {
            block[4 * i..4 * i + 4].copy_from_slice(&value.to_le_bytes());
        }
        block[48..54].copy_from_slice(&[1, 0, 255, 255, 3, 0]);
        block[72..].copy_from_slice(&[0, 1, 2, 0]);
        block
    }

    #[test]
    fn scenery_starts_at_the_first_directory_entry() {
        let mut b = vec![0; 16];
        b[0] = 16;
        b[4..12].copy_from_slice(&[90, 255, 0, 3, 167, 242, 236, 0]);
        b.extend(synthetic_triangle(0));
        let main = 0x80000002u32.to_le_bytes();
        let arena = Geometry::arena(&[&[], &main, &b]).unwrap();
        assert_eq!(arena.faces.len(), 1);
        assert_eq!(arena.vertices[0].position, [1, -1, 3]);
        assert_eq!(arena.faces[0].packet, [0, 1, 2, 0]);
        let around = Scenery {
            vertices: 0..3,
            faces: 0..1,
            center: [-166, 768, -3417],
            radius: 236,
        };
        assert_eq!(arena.scenery, [around]);
        for n in 0..b.len() {
            assert!(Geometry::arena(&[&[], &main, &b[..n]]).is_none());
        }
        b[12] = 1;
        assert!(Geometry::arena(&[&[], &main, &b]).is_none());
    }

    #[test]
    fn a_tool_has_smooth_sides_of_three_and_four_corners() {
        // Vertices, normals, the corners of both kinds, and colors.
        let words = [
            152u32,
            56,
            88,
            180,
            -3i32 as u32,
            1,
            2,
            0,
            4,
            4,
            10,
            1,
            11,
            1,
        ];
        let mut b: Vec<u8> = [0x90000000, 8]
            .iter()
            .chain(&words)
            .flat_map(|w| w.to_le_bytes())
            .collect();
        for i in 0..4 {
            b.extend([i, 0, 2, 0, 3, 0, 0, 0]);
        }
        for i in 0..4 {
            b.extend([0, i, 0, 0, 0, 0, 0, 0]);
        }
        b.resize(8 + 152, 0);
        b.extend(
            [0u32, 4, 8, 0, 4, 8, 12]
                .iter()
                .flat_map(|w| w.to_le_bytes()),
        );
        b.extend([218, 28, 10, 2].repeat(4));
        let mesh = Geometry::tool(&b).unwrap();
        assert_eq!(mesh.faces.len(), 2);
        assert_eq!(mesh.faces[0].indices(), [0, 1, 2]);
        assert_eq!(mesh.faces[1].indices(), [0, 1, 2, 3]);
        assert_eq!(mesh.vertices[3].position, [3, 2, 3]);
        assert_eq!(mesh.vertices[1].normal, Some([256, 0, 0]));
        assert_eq!(mesh.vertices[2].color, Some([218, 28, 10]));
        // (colors can be missing, as in a fighter)
        for n in 0..8 + 180 {
            assert!(Geometry::tool(&b[..n]).is_none());
        }
    }

    #[test]
    fn invalid_object_leaves_no_dangling_vertices() {
        let mut b = vec![0; 28];
        b[0] = 28;
        b[12] = 104;
        b.extend(synthetic_triangle(9));
        b[100] = 99;
        b.extend(synthetic_triangle(11));
        let arena = Geometry::arena(&[&[], &[0; 4], &b]).unwrap();
        assert_eq!(arena.vertices.len(), 3);
        assert_eq!(arena.vertices[0].bone, 11);
        assert_eq!(arena.faces[0].indices(), [0, 1, 2]);
    }

    #[test]
    fn a_shape_goes_through_its_keys() {
        let keys = [[0, 0, 0], [100, 0, 0], [100, 200, 0]]
            .map(|p| vec![p])
            .into();
        let s = Shape {
            part: 0,
            first: 0,
            keys,
        };
        let at = |w| s.blend(w).next().unwrap();
        assert_eq!(at(0), [0.; 3]);
        assert_eq!(at(8), [50., 0., 0.]);
        assert_eq!(at(16), [100., 0., 0.]);
        assert_eq!(at(24), [100., 100., 0.]);
        assert_eq!(at(OPEN), [100., 187.5, 0.]);
        assert_eq!(at(255), at(OPEN));
        assert!(shapes(&[0; 8]).is_empty());
    }

    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn everybody_opens_the_hands() {
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").unwrap());
        let mut hands = 0;
        for id in 0..600 {
            let Ok(b) = std::fs::read(root.join(format!("parts/{id:04}_000.bin"))) else {
                continue;
            };
            let Some((_, mesh)) = Geometry::fighter(&b) else {
                continue;
            };
            for s in shapes(&b) {
                let part = &mesh.vertices[s.first..s.first + s.keys[0].len()];
                let bone = [38, 44, 0, 0][s.part];
                assert!(s.part > 1 || part.iter().all(|v| v.bone == bone), "{id}");
                // (the mesh has the closed hand)
                assert!(
                    part.iter().zip(&s.keys[0]).all(|(v, k)| v.position == *k),
                    "{id}"
                );
                hands += usize::from(s.part < 2);
            }
        }
        for s in crate::roster::STARTERS.iter().flat_map(|s| s.models) {
            let b = std::fs::read(root.join(format!("parts/{s:04}_000.bin"))).unwrap();
            assert!(shapes(&b).len() >= 2, "{s}");
        }
        assert_eq!(hands, 331);
    }

    #[test]
    fn local_coordinates_keep_matrix_selectors_and_corner_order() {
        let mut b = synthetic_triangle(34);
        b[36] = 33;
        b[75] = 1;
        let mut geometry = Geometry::default();
        geometry.batch(&b, 16, false).unwrap();
        assert_eq!(geometry.vertices[0].bone, 34);
        assert_eq!(geometry.vertices[0].position, [1, -1, 3]);
        assert_eq!(geometry.faces[0].indices(), [0, 1, 2, 1]);
        b[24] = 2;
        b[28..32].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Geometry::default().batch(&b, 16, false).is_none());
    }

    #[test]
    fn triangles_resolve_the_current_vertex_slots() {
        let mut b = vec![0u8; 68];
        for (i, n) in [64u32, 40, 64, 68, 1, 4, 3, 32, 1, 0]
            .into_iter()
            .enumerate()
        {
            b[i * 4..i * 4 + 4].copy_from_slice(&n.to_le_bytes());
        }
        b[40..46].copy_from_slice(&[1, 0, 2, 0, 3, 0]);
        b[64..].copy_from_slice(&[4, 5, 6, 0]);
        let mut mesh = Geometry::default();
        mesh.batch(&b, 16, false).unwrap();
        assert_eq!(mesh.faces[0].indices(), [0, 1, 2]);
        assert_eq!(mesh.vertices[0].position, [1, 2, 3]);
        b[64] = 3;
        assert!(Geometry::default().batch(&b, 16, false).is_none());
        b[64] = 4;
        for n in 0..b.len() {
            assert!(Geometry::default().batch(&b[..n], 16, false).is_none());
        }
    }
}

#[test]
fn stage_quad_offsets_are_aligned_and_bounded() {
    let mut b = vec![0u8; 88];
    for (i, n) in [72u32, 40, 72, 88, 1, 0, 4, 19, 1, 0]
        .into_iter()
        .enumerate()
    {
        b[4 * i..4 * i + 4].copy_from_slice(&n.to_le_bytes());
    }
    b[72] = 12;
    b[76] = 8;
    b[80] = 4;
    let mut mesh = Geometry::default();
    mesh.batch(&b, 16, false).unwrap();
    assert_eq!(mesh.faces[0].indices(), [3, 2, 1, 0]);
    for invalid in [11, 16, 255] {
        b[72] = invalid;
        assert!(Geometry::default().batch(&b, 16, false).is_none());
    }
}
