//! What an arena has behind its mesh: a base color, up to four bands of color and a ring of texture tiles, whose list
//! follows the textures. A turn of the camera moves the tiles by 2048 pixels.
use crate::{blocks::word, texture::Texture};
use anyhow::{Context, Result, ensure};

/// Pixels for a whole turn.
pub const TURN: i32 = 2048;

/// A band over the whole width of the screen, shaded from its top to its bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Band {
    pub y: usize,
    pub height: usize,
    pub colors: [[u8; 3]; 2],
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    /// On the screen while the camera looks along the arena's z axis.
    pub x: i32,
    pub y: i32,
    /// Its place in the arena's textures.
    pub texture: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backdrop {
    pub base: [u8; 3],
    pub bands: Vec<Band>,
    pub rings: Vec<Ring>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ring {
    /// After how many pixels the tiles come again.
    pub period: i32,
    pub tiles: Vec<Tile>,
}
impl Backdrop {
    /// Blocks 0 and 3 of an arena.
    pub fn read(header: &[u8], textures: &[u8]) -> Result<Self> {
        ensure!(header.len() >= 60, "short backdrop header");
        let color = |k: usize| [header[k], header[k + 1], header[k + 2]];
        let bands = [(0, 12), (16, 28), (32, 40), (44, 52)]
            .into_iter()
            .filter_map(|(k, bottom)| {
                let [y, width, height] = [2, 4, 6].map(|i| word(header, k + i).unwrap_or(0) as i16);
                let used = y >= 0 && width > 0 && height > 0;
                used.then(|| Band {
                    y: y as usize,
                    height: height as usize,
                    colors: [color(k + 8), color(bottom)],
                })
            })
            .collect();
        let half = |at: usize| word(textures, at).context("short backdrop");
        let count = half(0)?;
        let mut at = 4;
        for _ in 0..count {
            let rest = textures.get(at..).context("short backdrop")?;
            at += Texture::parse(rest).context("bad backdrop texture")?.size;
        }
        // Where each texture goes in the video memory, then the layers that cover the whole turn, the parts that move,
        // and the tiles that come again within a turn.
        ensure!(half(at)? == count, "bad backdrop texture list");
        at += 8 + 22 * count;
        let mut rings = vec![];
        for _ in 0..6 {
            let tiles = half(at)?;
            rings.push(ring(textures, at + 2, tiles, TURN as usize, count)?);
            at += 2 + 6 * tiles;
        }
        let parts = half(at)?;
        at += 2;
        for _ in 0..parts {
            at += 2;
            for _ in 0..11 {
                at += 2 + 20 * half(at)?;
            }
        }
        rings.push(ring(textures, at + 4, half(at)?, half(at + 2)?, count)?);
        rings.retain(|r| !r.tiles.is_empty());
        Ok(Self {
            base: color(56),
            bands,
            rings,
        })
    }
}
fn ring(data: &[u8], at: usize, tiles: usize, period: usize, textures: usize) -> Result<Ring> {
    ensure!(
        tiles <= 96 && (tiles == 0 || (64..=TURN as usize).contains(&period)),
        "bad backdrop size"
    );
    let tiles = (0..tiles)
        .map(|i| {
            let half = |k| word(data, at + 6 * i + k).context("short backdrop");
            let texture = half(4)?;
            ensure!(texture < textures, "bad backdrop tile");
            Ok(Tile {
                x: i32::from(half(0)? as i16),
                y: i32::from(half(2)? as i16),
                texture,
            })
        })
        .collect::<Result<_>>()?;
    Ok(Ring {
        period: period as i32,
        tiles,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One 4-bit texture of 4 by 1, and what follows it.
    fn textures(tail: &[u16]) -> Vec<u8> {
        let mut b = vec![1, 0, 0, 0, 16, 0, 0, 0, 8, 0, 0, 0, 44, 0, 0, 0];
        b.extend([0, 0, 0, 0, 16, 0, 1, 0]);
        b.extend([0; 32]);
        b.extend([14, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0]);
        b.extend([1, 0, 0, 0]);
        b.extend([0; 22]);
        b.extend(tail.iter().flat_map(|v| v.to_le_bytes()));
        b
    }

    #[test]
    fn both_kinds_of_tile_lists_are_read() -> Result<()> {
        let mut header = vec![0; 60];
        header[34..39].copy_from_slice(&[10, 1, 0, 2, 40]);
        header[39..43].copy_from_slice(&[0, 7, 8, 9]);
        header[56..59].copy_from_slice(&[1, 2, 3]);
        let ring = |period, x| Ring {
            period,
            tiles: vec![Tile {
                x,
                y: 92,
                texture: 0,
            }],
        };
        // Five empty layers, and one moving part with a step in its second list.
        let parts = [vec![0; 5], vec![1, 0, 0, 1], vec![0; 10 + 9]].concat();
        let list = |head: &[u16], tail: &[u16]| textures(&[head, &parts, tail].concat());
        let new = Backdrop::read(&header, &list(&[0, 0, 0], &[1, 1024, 128, 92, 0]))?;
        assert_eq!(new.rings, [ring(1024, 128)]);
        let band = Band {
            y: 266,
            height: 40,
            colors: [[7, 8, 9]; 2],
        };
        assert_eq!((new.base, &new.bands[..]), ([1, 2, 3], &[band][..]));
        let old = Backdrop::read(&header, &list(&[0, 0, 1, 65472, 92, 0], &[0, 0]))?;
        assert_eq!(old.rings, [ring(2048, -64)]);
        for tail in [
            &[1, 1024, 128, 92, 1][..],
            &[1, 1024, 128],
            &[1, 0, 128, 92, 0],
        ] {
            assert!(Backdrop::read(&header, &list(&[0, 0, 0], tail)).is_err());
        }
        assert!(Backdrop::read(&header[1..], &list(&[0, 0, 0], &[0, 0])).is_err());
        Ok(())
    }

    #[cfg(feature = "cli")]
    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn every_battle_arena_has_its_tiles() -> Result<()> {
        let root =
            std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("export")?);
        for id in crate::replay::BATTLE_ARENAS {
            let data = std::fs::read(root.join(format!("raw/{id:04}.bin")))?;
            let blocks = crate::blocks::parts(&data);
            let sky =
                Backdrop::read(blocks[0], blocks[3]).with_context(|| format!("arena {id}"))?;
            let tiles: usize = sky.rings.iter().map(|r| r.tiles.len()).sum();
            println!(
                "{id} {:?} {:?}",
                sky.rings
                    .iter()
                    .map(|r| (r.period, r.tiles.len()))
                    .collect::<Vec<_>>(),
                sky.bands
            );
            assert!(tiles >= 8, "arena {id}");
        }
        Ok(())
    }
}
