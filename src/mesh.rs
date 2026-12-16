//! Read the game's draw lists. These are inspection meshes, without game
//! animation or skin materials. A slot may be rebound between draw batches.
use crate::pack::{dword, word};
use anyhow::Result;
use std::{fmt::Write, fs, path::Path};

#[derive(Default)]
pub struct Mesh {
    vertices: Vec<[i32; 3]>,
    faces: Vec<Vec<usize>>,
}
fn triple(b: &[u8], at: usize) -> Option<[i32; 3]> {
    let h = |off| word(b, off).map(|n| n as i16 as i32);
    Some([h(at)?, h(at + 2)?, h(at + 4)?])
}
struct Rig([[i32; 3]; 20]);
impl Rig {
    fn read(b: &[u8]) -> Option<Self> {
        let mut p = 24;
        // Optional material labels precede the limb dimensions.
        if dword(b, p)? == 11 {
            p += dword(b, p + 4)?;
        }
        if dword(b, p)? != 1 || dword(b, p + 4)? != 312 {
            return None;
        }
        let mut offsets = [[0; 3]; 20];
        for (i, row) in offsets.iter_mut().enumerate() {
            *row = triple(b, p + 8 + i * 8)?;
        }
        Some(Self(offsets))
    }
    // Approximate neutral stance. Local X follows the long axis of a
    // limb. Ignore extra animated attachments' offsets in the preview.
    fn point(&self, bone: usize, [x, y, z]: [i32; 3]) -> [i32; 3] {
        let d = &self.0;
        let len = |i: usize| d[i][0].clamp(0, 4096);
        match bone {
            5..=20 => {
                let side = if bone >= 13 { 6 } else { 2 };
                let link = (bone - 5) % 8;
                let hip = len(side);
                let knee = hip + len(side + 1);
                let ankle = knee + len(side + 2);
                let lateral = d[side][2].clamp(-2048, 2048);
                match link {
                    0 | 1 => [z + lateral, -hip - x, -y],
                    2 | 3 => [z + lateral, -knee - x, -y],
                    4 | 5 => [z + lateral, -ankle - x, -y],
                    _ => [z + lateral, -ankle - len(side + 3) + y, x - d[side + 3][1]],
                }
            }
            33..=44 => {
                let (side, sgn) = if bone >= 39 { (16, 1) } else { (12, -1) };
                let link = (bone - 33) % 6;
                let shoulder = d[side][2].abs().min(2048) + len(side + 1);
                let dist = shoulder
                    + if link >= 2 { len(side + 2) } else { 0 }
                    + if link >= 4 { len(side + 3) } else { 0 };
                [sgn * (dist + x), len(side) - sgn * z, -y]
            }
            45..=51 => [z, len(11) - x, -y],
            _ => [z, -x, -y],
        }
    }
}
impl Mesh {
    pub fn fighter(b: &[u8]) -> Option<Self> {
        if dword(b, 0)? != 0x90000000 {
            return None;
        }
        let b = b.get(dword(b, 4)?..)?;
        let rig = Rig::read(b)?;
        let mut mesh = Self::default();
        let first = dword(b, 20)? + 16;
        mesh.batch(b, first, Some(&rig))?;
        (!mesh.faces.is_empty()).then_some(mesh)
    }
    pub fn arena(parts: &[&[u8]]) -> Option<Self> {
        let mut mesh = Self::default();
        let main = *parts.get(1)?;
        // Some stages wrap several layers in a second block directory.
        let layers = if dword(main, 0)? == u32::MAX as usize {
            crate::pack::parts(&main[4..])
        } else {
            vec![main]
        };
        for b in layers {
            if dword(b, 0) == Some(0x80000002)
                && let Some(n @ 0..=1024) = dword(b, 4)
            {
                mesh.objects(b, 8 + 8 * n, n + 1);
            }
        }
        if let Some(b) = parts.get(2)
            && let Some(n @ 16..=4096) = dword(b, 0)
        {
            mesh.objects(b, 12, (n - 4) / 12);
        }
        (!mesh.faces.is_empty()).then_some(mesh)
    }
    fn objects(&mut self, b: &[u8], start: usize, count: usize) {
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
            if self.batch(block, 16, None).is_none() {
                self.vertices.truncate(nv);
                self.faces.truncate(nf);
            }
        }
    }
    fn batch(&mut self, b: &[u8], mut pc: usize, rig: Option<&Rig>) -> Option<()> {
        let mut f = dword(b, 0)?;
        let mut v = dword(b, 4)?;
        let stop = dword(b, 8)?;
        let end = dword(b, 12)?;
        if !(pc < v && v <= stop && stop <= f && f <= end && end <= b.len()) {
            return None;
        }
        let commands = b.get(..v)?;
        let mut slots = [None; 256];
        let mut bone = 0;
        while pc + 4 <= commands.len() {
            let op = dword(commands, pc)? as i32;
            if op == 0 {
                break;
            }
            let arg = dword(commands, pc + 4)?;
            pc += 8;
            match op {
                -3 => bone = arg,
                1 | 2 => {
                    let count = dword(commands, pc)?;
                    pc += if op == 1 { 4 } else { 8 };
                    for slot in slots.get_mut(arg..arg + count)? {
                        if v + 8 > stop || self.vertices.len() >= 100000 {
                            return None;
                        }
                        let [x, y, z] = triple(b, v)?;
                        v += 8;
                        *slot = Some(self.vertices.len());
                        self.vertices.push(match rig {
                            Some(r) => r.point(bone, [x, y, z]),
                            None => [x, -y, -z],
                        });
                    }
                }
                13 | 19 | 24..=35 => {
                    let size = match op & !1 {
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
                        let mut face = Vec::with_capacity(4);
                        for j in 0..3 + (op as usize & 1) {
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
                            let k = (*slots.get(slot)?)?;
                            if !face.contains(&k) {
                                face.push(k)
                            }
                        }
                        if face.len() >= 3 {
                            self.faces.push(face)
                        }
                        f += size;
                    }
                }
                -7 | 3 | 6 => {}
                _ => return None,
            }
        }
        (f == end).then_some(())
    }
    pub fn save(&self, out: &Path, id: usize) -> Result<serde_json::Value> {
        let file = format!("models/{id:04}.obj");
        let mut obj = String::from("# Tobal 2 inspection mesh\n");
        for [x, y, z] in &self.vertices {
            writeln!(obj, "v {x} {y} {z}")?;
        }
        for face in &self.faces {
            obj.push('f');
            for i in face {
                write!(obj, " {}", i + 1)?;
            }
            obj.push('\n');
        }
        fs::write(out.join(&file), obj)?;
        let data = serde_json::to_string(&(&self.vertices, &self.faces))?;
        fs::write(
            out.join(format!("models/{id:04}.js")),
            format!("window.tobalMesh({id},{data});\n"),
        )?;
        Ok(serde_json::json!({"obj":file,"faces":self.faces.len(),"vertices":self.vertices.len()}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let mut mesh = Mesh::default();
        mesh.batch(&b, 16, None).unwrap();
        assert_eq!(mesh.faces, [vec![0, 1, 2]]);
        assert_eq!(mesh.vertices[0], [1, -2, -3]);
        b[64] = 3;
        assert!(Mesh::default().batch(&b, 16, None).is_none());
        b[64] = 4;
        for n in 0..b.len() {
            assert!(Mesh::default().batch(&b[..n], 16, None).is_none());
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
    let mut mesh = Mesh::default();
    mesh.batch(&b, 16, None).unwrap();
    assert_eq!(mesh.faces, [vec![3, 2, 1, 0]]);
    for invalid in [11, 16, 255] {
        b[72] = invalid;
        assert!(Mesh::default().batch(&b, 16, None).is_none());
    }
}
