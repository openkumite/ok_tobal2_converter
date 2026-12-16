//! Quest scenes have three parallel ALLBIN directories. Keep rooms in
//! tile space so identical meshes can be shared across the map.
use crate::{
    blocks::{dword, parts},
    geometry::Geometry,
};
use anyhow::{Context, Result, ensure};

pub const COUNT: usize = 51;
pub const INTRO: &str = "parts/prologue.txt";

/// SLPM-86033 with the English patch keeps the opening speech separate
/// from the NPC banks. Export only printable text, never an executable
/// block. Leave the file absent for other revisions.
pub fn prologue(exe: &[u8]) -> Option<&str> {
    if !exe.starts_with(b"PS-X EXE") {
        return None;
    }
    let start = 0x800d7d28usize.checked_sub(dword(exe, 0x18)?.checked_sub(2048)?)?;
    let window = exe.get(start..start.checked_add(352)?)?;
    let text = &window[..window.iter().position(|&n| n == 0)?];
    if text.len() < 32
        || !text.contains(&b'\n')
        || !text
            .iter()
            .all(|b| b.is_ascii_graphic() || matches!(b, b' ' | b'\n'))
    {
        return None;
    }
    std::str::from_utf8(text).ok()
}

pub const DIALOGUE: usize = 1095;
pub const RECORDS: std::ops::Range<usize> = 934..1087;
pub const TILE: i32 = 4096;

pub fn records(scene: usize) -> Option<[usize; 3]> {
    (scene < COUNT).then(|| [934 + scene, 985 + scene, 1036 + scene])
}

pub fn check(id: usize, data: &[u8]) -> Result<()> {
    let p = parts(data);
    match id {
        934..=984 => ensure!(
            p.len() == 4 && p[3].len() >= 4,
            "bad Quest texture bank {id}"
        ),
        985..=1035 => ensure!(
            p.len() == 2 && !parts(p[0]).is_empty(),
            "bad Quest geometry bank {id}"
        ),
        1036..=1086 => {
            Scene::read(data)?;
        }
        DIALOGUE => ensure!(p.len() == 54, "bad Quest text banks"),
        _ => anyhow::bail!("Unknown Quest resource"),
    }
    Ok(())
}

pub fn tile_meshes(data: &[u8], layer: usize) -> Result<Vec<Geometry<'_>>> {
    let p = parts(data);
    let objects = parts(p.get(layer).context("missing Quest object list")?);
    ensure!(!objects.is_empty(), "empty Quest object list");
    objects
        .into_iter()
        .enumerate()
        .map(|(i, b)| Geometry::room(b).with_context(|| format!("invalid Quest object {i}")))
        .collect()
}

#[derive(Debug)]
pub struct Scene<'a> {
    pub header: &'a [u8],
    pub floors: Vec<Floor<'a>>,
}
#[derive(Debug)]
pub struct Floor<'a> {
    pub width: usize,
    pub height: usize,
    pub cells: &'a [u8],
    pub events: &'a [u8],
}
impl<'a> Scene<'a> {
    pub fn read(data: &'a [u8]) -> Result<Self> {
        let p = parts(data);
        ensure!(p.len() == 2 && p[0].len() >= 128, "short Quest map");
        let pages = p[1];
        let count = dword(pages, 0).context("no floors")?;
        ensure!(
            (1..=8).contains(&count)
                && dword(p[0], 0) == Some(count)
                && dword(pages, 4) == Some(count * 4 + 4),
            "invalid floor count"
        );
        let mut floors = Vec::with_capacity(count);
        for i in 0..count {
            let at = dword(pages, 4 + 4 * i).context("missing floor offset")?;
            let end = if i + 1 == count {
                pages.len()
            } else {
                dword(pages, 8 + 4 * i).context("short floor table")?
            };
            let b = pages.get(at..end).context("invalid floor offset")?;
            let width = dword(b, 0).context("missing width")?;
            let height = dword(b, 4).context("missing height")?;
            ensure!(
                (1..=64).contains(&width) && (1..=64).contains(&height),
                "invalid Quest map size"
            );
            let (cells, events) = b
                .get(128..)
                .and_then(|s| s.split_at_checked(17 * width * height))
                .context("truncated Quest tiles")?;
            floors.push(Floor {
                width,
                height,
                cells,
                events,
            });
        }
        Ok(Self {
            header: p[0],
            floors,
        })
    }
    /// Map numbers from 180 select the room's tile substitution table.
    pub fn resolve(&self, id: u8) -> Option<usize> {
        if id < 180 {
            return Some(id as usize);
        }
        Some(*self.header.get(128 + usize::from(id - 180))? as usize)
    }
}
impl Floor<'_> {
    pub fn tiles(&self) -> impl Iterator<Item = (usize, usize, u8, u8)> + '_ {
        self.cells
            .as_chunks::<17>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, c)| c[0] != 0)
            .map(|(i, c)| (i % self.width, i / self.width, c[0], c[15]))
    }
}

/// The patched version uses printable ASCII, embedded line breaks and
/// two-byte font/control codes. Leave other scripts available as raw data.
pub fn message(data: &[u8], group: usize, index: usize) -> Option<String> {
    let banks = parts(data);
    let lines = parts(banks.get(group)?);
    let mut bytes = lines.get(index)?.iter().copied();
    let mut text = String::new();
    while let Some(c) = bytes.next() {
        match c {
            0 => break,
            32..=126 | 10 => text.push(char::from(c)),
            128..=255 => {
                bytes.next();
            }
            _ => {}
        }
    }
    let s = text.trim();
    (!s.is_empty()).then(|| s.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_points_and_short_directory() {
        let mut object = Vec::new();
        for word in [
            0x80000003u32,
            8,
            52,
            40,
            52,
            60,
            (-6i32) as u32,
            0,
            3,
            26,
            1,
            0,
            0xc0380000,
            0x40300001,
            0xfff,
            0x00020100,
            0,
            0x00ffffff,
        ] {
            object.extend(word.to_le_bytes());
        }
        let mesh = Geometry::room(&object).unwrap();
        assert_eq!(mesh.vertices[0].position, [-1024, 0, -2048]);
        assert_eq!(mesh.vertices[1].position, [-2048, 8, 2048]);
        assert_eq!(mesh.vertices[2].position, [0, -8, 0]);
        assert_eq!(mesh.faces[0].indices(), &[0, 1, 2]);
        assert!(Geometry::room(&object[..62]).is_none());
        let mut scene = vec![0; 16 + 128 + 8 + 128 + 17];
        let size = scene.len() as u32;
        for (i, w) in [
            (0, 2u32),
            (4, 16),
            (8, 144),
            (12, size),
            (16, 1),
            (144, 1),
            (148, 8),
            (152, 1),
            (156, 1),
        ] {
            scene[i..i + 4].copy_from_slice(&w.to_le_bytes());
        }
        scene[280] = 5;
        let s = Scene::read(&scene).unwrap();
        assert_eq!(s.floors[0].tiles().next(), Some((0, 0, 5, 0)));
        scene[152] = 2;
        assert!(Scene::read(&scene).is_err());
    }
    #[test]
    fn invalid() {
        assert!(prologue(b"PS-X EXE").is_none());
        for n in [0, 3, 127, 512] {
            let data = vec![0; n];
            assert!(Scene::read(&data).is_err());
            assert!(tile_meshes(&data, 0).is_err());
            assert!(message(&data, 3, 0).is_none());
        }
        assert!(records(usize::MAX).is_none());
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn read_rooms() -> Result<()> {
        let root = std::path::PathBuf::from(std::env::var("OK_TOBAL2_EXPORT")?);
        let mut count = [0usize; 4];
        for id in 0..COUNT {
            let [tex, geo, map] = records(id)
                .unwrap()
                .map(|r| std::fs::read(root.join(format!("raw/{r:04}.bin"))).unwrap());
            let room = Scene::read(&map)?;
            let mut ram = crate::vram::Vram::default();
            let textures = parts(&tex)[3];
            if dword(textures, 0) != Some(0) {
                ram.upload(textures)
                    .with_context(|| format!("scene {id}"))?;
            }
            for layer in 0..2 {
                let models = tile_meshes(&geo, layer)
                    .with_context(|| format!("scene {id} layer {layer}"))?;
                count[0] += models.len();
                count[1] += models.iter().map(|g| g.faces.len()).sum::<usize>();
                if layer == 0 {
                    count[2] += room.floors.len();
                    for floor in &room.floors {
                        for (_, _, tile, _) in floor.tiles() {
                            ensure!(
                                room.resolve(tile).is_some_and(|i| i < models.len()),
                                "bad tile {id}/{tile}"
                            );
                            count[3] += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(count, [1313, 37764, 88, 3028]);
        Ok(())
    }
}
