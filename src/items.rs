//! What the things of Quest look like: the models of an archive record, in the colors that the executable names, and the
//! gems, which are in the executable itself.
use crate::{
    blocks::dword,
    geometry::{Face, Geometry, Vertex},
};
use anyhow::{Context, Result, ensure};

pub const FILE: &str = "parts/items.bin";
/// The archive record with the models.
pub const RECORD: usize = 1103;
const KINDS: usize = 0x800d_5864;
const KIND: usize = 36;
pub const COUNT: usize = 85;
/// The names of the colors, as pointers.
const NAMES: usize = 0x800d_4974;

/// A triangle or a quadrangle, whose corners are in the order of the disc.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    /// In 4096ths. A side without one is drawn in its own colors, whatever the light.
    pub normal: Option<[i16; 3]>,
    pub corners: Vec<(u16, [u8; 3])>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Model {
    pub vertices: Vec<[i16; 3]>,
    pub sides: Vec<Side>,
}

/// How the models name a color (0x8001fc14): its letters added up in turns of four bytes.
fn hash(name: &[u8]) -> u32 {
    name.iter().enumerate().fold(0, |sum, (i, &b)| {
        sum.wrapping_add(u32::from(b) << (i % 4 * 8))
    })
}
struct Exe<'a> {
    data: &'a [u8],
    base: usize,
}
impl<'a> Exe<'a> {
    fn at(&self, address: usize) -> Result<&'a [u8]> {
        let from = address.checked_sub(self.base);
        from.and_then(|n| self.data.get(n..))
            .context("bad address of a Quest model")
    }
    fn word(&self, address: usize) -> Result<usize> {
        dword(self.at(address)?, 0).context("short Quest model")
    }
    /// A gem is one list of triangles with a color for all of them, by addresses.
    fn gem(&self, at: usize) -> Result<Model> {
        let [sides, points, normals, color] =
            [0, 4, 8, 12].map(|i| self.word(at + i).and_then(|p| self.at(p)));
        let (sides, points, normals, color) = (sides?, points?, normals?, color?);
        let commands = self.at(at + 16)?;
        let command = |i: usize| dword(commands, i * 4);
        let (Some(1), Some(0), Some(n @ 1..=64), Some(24), Some(m @ 1..=64), Some(0)) = (
            command(0),
            command(1),
            command(2),
            command(3),
            command(4),
            command(5),
        ) else {
            anyhow::bail!("unknown model of a Quest gem");
        };
        let color = *color.first_chunk::<3>().context("short Quest gem")?;
        let sides = (0..m).map(|i| {
            let side = sides.get(i * 8..i * 8 + 8).context("short Quest gem")?;
            Ok(Side {
                normal: Some(triple(normals, usize::from(side[4]))?),
                corners: side[..3].iter().map(|&k| (k.into(), color)).collect(),
            })
        });
        Ok(Model {
            sides: sides.collect::<Result<_>>()?,
            vertices: (0..n).map(|i| triple(points, i)).collect::<Result<_>>()?,
        })
    }
}
fn triple(b: &[u8], i: usize) -> Result<[i16; 3]> {
    let b = b.get(i * 8..i * 8 + 6).context("short Quest gem")?;
    Ok([0, 2, 4].map(|k| i16::from_le_bytes([b[k], b[k + 1]])))
}
impl Model {
    fn new(g: &Geometry) -> Result<Self> {
        let side = |f: &Face| {
            let corners = f.indices().iter().map(|&i| {
                let color = f.color.or(g.vertices[i].color);
                let color = color.context("Quest model without a color")?;
                Ok((u16::try_from(i)?, color))
            });
            Ok(Side {
                normal: None,
                corners: corners.collect::<Result<_>>()?,
            })
        };
        let point = |v: &Vertex| {
            let [x, y, z] = v.position.map(i16::try_from);
            Ok([x?, y?, z?])
        };
        Ok(Self {
            vertices: g.vertices.iter().map(point).collect::<Result<_>>()?,
            sides: g.faces.iter().map(side).collect::<Result<_>>()?,
        })
    }
    /// A model of the record, in the color with this name.
    fn colored(b: &[u8], name: Option<u32>) -> Result<Self> {
        let word = |i| dword(b, i).context("short Quest model");
        ensure!(word(0)? == 0x9000_0000, "unknown Quest model");
        let at = word(4)?;
        let colors = match name {
            None => None,
            Some(name) => {
                ensure!(word(8)? == 0x8000_0001, "Quest model in one color");
                let mut all = (0..word(12)?.min(64)).map(|i| 16 + i * 8);
                let row = all
                    .find(|&i| dword(b, i) == Some(name as usize))
                    .context("missing color of a Quest model")?;
                // This list has its own colors and goes back to the common commands.
                let list = word(row + 4)?;
                let from = |i: usize| -> Result<usize> {
                    let by = word(list + i)? as u32 as i32;
                    Ok(usize::try_from(list as i64 + i64::from(by))?)
                };
                let back = word(list + 20)? as u32 as i32;
                ensure!(
                    word(list + 16)? as u32 as i32 == -12
                        && list as i64 + i64::from(back) == at as i64
                        && from(0)? == at + word(at)?,
                    "unknown colors of a Quest model"
                );
                Some(from(12)? - at)
            }
        };
        let model = b.get(at..).context("short Quest model")?;
        Self::new(&Geometry::thing(model, colors).context("bad Quest model")?)
    }
}

/// All models, in the order of the kinds of the items.
pub fn extract(exe: &[u8], record: &[u8]) -> Result<Vec<u8>> {
    let exe = Exe {
        data: exe.get(2048..).context("short executable")?,
        base: dword(exe, 24).context("short executable")?,
    };
    let mut models = Vec::new();
    for i in 0..COUNT {
        let row = exe.at(KINDS + i * KIND)?;
        let look = *row.get(8).context("short Quest model")?;
        let first = dword(row, 0).context("short Quest model")?;
        models.push(match look >> 6 {
            0 => exe.gem(first)?,
            way => {
                ensure!(way < 3 && first < 64, "unknown kind of a Quest model");
                let at = dword(record, 4 + first * 4).context("short Quest models")?;
                let name = if way == 2 {
                    let text = exe.at(exe.word(NAMES + usize::from(look & 63) * 4)?)?;
                    let end = text.iter().take(32).position(|&b| b == 0);
                    Some(hash(&text[..end.context("endless name of a color")?]))
                } else {
                    None
                };
                let model = record.get(at..).context("short Quest models")?;
                Model::colored(model, name).with_context(|| format!("Quest model {i}"))?
            }
        });
    }
    let data = write(&models)?;
    ensure!(read(&data)? == models, "Quest models do not read back");
    Ok(data)
}
fn write(models: &[Model]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for model in models {
        for n in [model.vertices.len(), model.sides.len()] {
            out.extend(u16::try_from(n)?.to_le_bytes());
        }
        out.extend(
            model
                .vertices
                .iter()
                .flatten()
                .flat_map(|n| n.to_le_bytes()),
        );
        for side in &model.sides {
            let normal = side.normal.unwrap_or_default();
            out.extend(normal.iter().flat_map(|n| n.to_le_bytes()));
            out.push(side.corners.len() as u8);
            for (i, color) in &side.corners {
                out.extend(i.to_le_bytes());
                out.extend(color);
            }
        }
    }
    Ok(out)
}
pub fn read(mut data: &[u8]) -> Result<Vec<Model>> {
    fn take<'a>(data: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
        let (a, b) = data.split_at_checked(n).context("short Quest models")?;
        *data = b;
        Ok(a)
    }
    fn triple(data: &mut &[u8]) -> Result<[i16; 3]> {
        let b = take(data, 6)?;
        Ok([0, 2, 4].map(|i| i16::from_le_bytes([b[i], b[i + 1]])))
    }
    let half = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]);
    let mut models = Vec::new();
    for _ in 0..COUNT {
        let [points, sides] = [half(take(&mut data, 2)?), half(take(&mut data, 2)?)];
        let vertices = (0..points).map(|_| triple(&mut data));
        let vertices = vertices.collect::<Result<_>>()?;
        let mut all = Vec::new();
        for _ in 0..sides {
            let normal = Some(triple(&mut data)?).filter(|n| *n != [0; 3]);
            let n = take(&mut data, 1)?[0];
            ensure!(matches!(n, 3 | 4), "bad side of a Quest model");
            let mut corners = Vec::new();
            for _ in 0..n {
                let b = take(&mut data, 5)?;
                ensure!(half(b) < points, "bad corner of a Quest model");
                corners.push((half(b), [b[2], b[3], b[4]]));
            }
            all.push(Side { normal, corners });
        }
        models.push(Model {
            vertices,
            sides: all,
        });
    }
    ensure!(data.is_empty(), "Quest models are too long");
    Ok(models)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colors_are_named_by_their_letters() {
        assert_eq!(hash(b"AO"), 0x4f41);
        assert_eq!(hash(b"BLACK"), 0x4341_4c42 + 0x4b);
    }
    #[test]
    fn damaged_models_are_refused() {
        assert!(extract(b"PS-X EXE", &[]).is_err());
        assert!(read(&[]).is_err());
        assert!(read(&[1; 40]).is_err());
        assert!(Model::colored(&[0; 32], None).is_err());
        let empty = vec![Model::default(); COUNT];
        let mut data = write(&empty).unwrap();
        assert_eq!(read(&data).unwrap(), empty);
        data.push(0);
        assert!(read(&data).is_err());
    }
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn models_of_the_disc() -> Result<()> {
        let root =
            std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("export")?);
        let models = read(&std::fs::read(root.join(FILE))?)?;
        assert!(models.iter().all(|m| !m.sides.is_empty()));
        // The potions have one shape and different colors.
        assert!(
            models[..30]
                .iter()
                .all(|m| m.vertices == models[0].vertices)
        );
        for i in 1..30 {
            assert!(models[..i].iter().all(|m| *m != models[i]), "potion {i}");
        }
        // The gems have eight sides.
        assert!(models[30..36].iter().all(|m| m.sides.len() == 8));
        assert!(models[30].sides.iter().all(|s| s.normal.is_some()));
        assert!(models[36].sides.iter().all(|s| s.normal.is_none()));
        Ok(())
    }
}
