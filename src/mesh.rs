//! Neutral poses and axis conversion for the offline gallery only.
use anyhow::Result;
use ok_tobal2_converter::{
    geometry::{Dimensions, Geometry},
    texture,
};
type Material = (String, Vec<[u16; 2]>);
use std::{fmt::Write, fs, path::Path};

pub struct Mesh {
    vertices: Vec<[i32; 3]>,
    faces: Vec<Vec<usize>>,
    materials: Vec<Option<Material>>,
}
struct Rig(Dimensions);
impl Rig {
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
        let (rig, geometry) = Geometry::fighter(b)?;
        Some(Self::preview(geometry, Some(Rig(rig)), &[], 0))
    }
    pub fn arena(
        parts: &[&[u8]],
        textures: &[(usize, texture::Texture)],
        id: usize,
    ) -> Option<Self> {
        let geometry = Geometry::arena(parts)?;
        Some(Self::preview(geometry, None, textures, id))
    }
    fn preview(
        geometry: Geometry<'_>,
        rig: Option<Rig>,
        textures: &[(usize, texture::Texture)],
        id: usize,
    ) -> Self {
        let vertices = geometry
            .vertices
            .iter()
            .map(|v| {
                let [x, y, z] = v.position;
                match &rig {
                    Some(r) => r.point(v.bone, v.position),
                    None => [x, -y, -z],
                }
            })
            .collect();
        // OBJ previews have no per-corner UVs. Drop repeated corners
        // here, without changing the draw packet used by the native renderer.
        let mut faces = Vec::new();
        let mut materials = Vec::new();
        for packet in &geometry.faces {
            let mut face = Vec::with_capacity(4);
            let mapping = texture::resolve(packet, textures);
            let mut uv = Vec::new();
            for (i, &index) in packet.indices().iter().enumerate() {
                if !face.contains(&index) {
                    face.push(index);
                    if let Some(map) = &mapping {
                        uv.push(map.uv[i]);
                    }
                }
            }
            if face.len() >= 3 {
                faces.push(face);
                if !textures.is_empty() {
                    materials.push(mapping.map(|m| {
                        let offset = textures[m.texture].0;
                        (
                            format!("images/tim_{id:04}_{offset:06x}_{:02}.png", m.palette),
                            uv,
                        )
                    }));
                }
            }
        }
        Self {
            vertices,
            faces,
            materials,
        }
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
        let textured = self.materials.iter().flatten().count();
        let data = if textured == 0 {
            serde_json::to_string(&(&self.vertices, &self.faces))?
        } else {
            serde_json::to_string(&(&self.vertices, &self.faces, &self.materials))?
        };
        fs::write(
            out.join(format!("models/{id:04}.js")),
            format!("window.tobalMesh({id},{data});\n"),
        )?;
        let mut meta =
            serde_json::json!({"obj":file,"faces":self.faces.len(),"vertices":self.vertices.len()});
        if textured > 0 {
            meta["textured"] = textured.into();
        }
        Ok(meta)
    }
}
