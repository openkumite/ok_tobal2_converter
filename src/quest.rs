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

/// What stops or carries a body on a tile. The coordinates are those of the
/// mesh: about the middle of its tile, with y up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Solid {
    /// The whole tile is this high.
    Level(i32),
    /// A triangle or a quadrangle.
    Face {
        corners: Vec<[i32; 3]>,
        /// In 4096ths.
        normal: [i32; 3],
        /// What to add to `point * normal` to have the distance.
        offset: i32,
        /// From its lowest corner to the highest.
        rise: i32,
    },
    /// A rectangle to stand on, from its corner with the least x and z.
    Slab {
        corner: [i32; 3],
        size: [i32; 2],
        normal: [i32; 3],
        offset: i32,
    },
    /// An upright rectangle across an axis (0 is x, 2 is z), which faces up
    /// or down this axis.
    Side {
        axis: usize,
        middle: [i32; 3],
        up: bool,
        /// Half its height and half its width.
        half: [i32; 2],
    },
}
/// The solids of a mesh list, by mesh. They lie in front of the drawing
/// commands (read at 0x80088660 and 0x80087890).
pub fn solids(data: &[u8], layer: usize) -> Result<Vec<Vec<Solid>>> {
    let p = parts(data);
    parts(p.get(layer).context("missing Quest object list")?)
        .into_iter()
        .enumerate()
        .map(|(i, b)| tile_solids(b).with_context(|| format!("invalid Quest solids {i}")))
        .collect()
}
fn tile_solids(b: &[u8]) -> Option<Vec<Solid>> {
    let mut found = Vec::new();
    let start = dword(b, 4)?;
    if start == 0 {
        return Some(found);
    }
    let b = b.get(start..)?;
    if dword(b, 16)? as i32 != -4 {
        return Some(found);
    }
    let end = 16usize.checked_add(dword(b, 20)?)?;
    let b = b.get(24..end)?;
    let mut at = 12;
    loop {
        // (the bits above name the kind of surface)
        let op = dword(b, at)? & 255;
        at += 4;
        let size = match op {
            0 | 9 => return Some(found),
            2 => 36,
            3 => 44,
            4 => 28,
            6 | 7 => 12,
            5 => 4,
            _ => return None,
        };
        let row = b.get(at..at.checked_add(size)?)?;
        at += size;
        let half = |i: usize| i32::from(i16::from_le_bytes([row[i], row[i + 1]]));
        let point = |i| [half(i), half(i + 2), half(i + 4)];
        found.push(match op {
            2 | 3 => {
                let n = op + 1;
                Solid::Face {
                    corners: (0..n).map(|i| point(8 * i)).collect(),
                    normal: point(8 * n),
                    offset: half(8 * n + 8),
                    rise: half(8 * n + 10),
                }
            }
            4 => Solid::Slab {
                corner: point(0),
                size: [half(14), half(22)],
                normal: point(8),
                offset: half(24),
            },
            5 => Solid::Level(dword(row, 0)? as i32),
            _ => Solid::Side {
                axis: if op == 6 { 2 } else { 0 },
                middle: point(0),
                up: half(6) >= 0,
                half: [half(8), half(10)],
            },
        });
    }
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
    /// The tile where one who comes from another map begins (0x8009f2a8).
    pub entry: [usize; 2],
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
            let entry = [16, 20].map(|at| dword(b, at).unwrap_or(0));
            let (cells, events) = b
                .get(128..)
                .and_then(|s| s.split_at_checked(17 * width * height))
                .context("truncated Quest tiles")?;
            floors.push(Floor {
                width,
                height,
                entry,
                cells,
                events,
            });
        }
        Ok(Self {
            header: p[0],
            floors,
        })
    }
    /// The mesh of a map number in the first (floors) or second (walls)
    /// list. Numbers from 180 select a row of the room's tables
    /// (0x8008b38c), which has the mesh at three levels of detail, the
    /// coarsest first. The table of the walls follows that of the floors.
    pub fn resolve(&self, layer: usize, id: u8, detail: usize) -> Option<usize> {
        if id < 180 {
            return Some(id.into());
        }
        let row = usize::from(id - 180);
        let floors = dword(self.header, 20)?;
        let (first, rows) = match layer {
            0 => (0, floors),
            _ => (floors, dword(self.header, 24)?),
        };
        if row >= rows {
            return None;
        }
        let at = first.checked_add(row)?.checked_mul(3)?.checked_add(128)?;
        Some((*self.header.get(at.checked_add(detail.min(2))?)?).into())
    }
    /// The meshes of a swinging door, near and far, in the list of the floors (0x80069c94).
    pub fn door(&self) -> Option<[usize; 2]> {
        let near = usize::from(*self.header.get(100)?);
        let far = usize::from(*self.header.get(104)?);
        (near != 0).then_some([near, if far == 0 { near } else { far }])
    }
}

/// One cell of a floor (0x80089134).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tile {
    pub x: usize,
    pub y: usize,
    pub floor: u8,
    /// Walls at -z, -x, +z and +x, zero for none.
    pub walls: [u8; 4],
    /// Quarter turns of the floor mesh.
    pub turn: u8,
    /// Rooms count from two, corridors are one.
    pub area: u8,
    /// How much higher all of it is, its walls too (0x80087614).
    pub rise: i32,
}
/// A point of a tile mesh after quarter turns about the middle of the tile
/// (0x8008b3c8). A wall mesh stands at -z, so wall `i` is turned `i` times.
pub fn turned([x, y, z]: [i32; 3], turns: u8) -> [i32; 3] {
    match turns & 3 {
        0 => [x, y, z],
        1 => [z, y, -x],
        2 => [-x, y, -z],
        _ => [-z, y, x],
    }
}
/// What a map has on a floor of its own. Points are in the units of the tiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// `slot` is none for those who are not in Quest's list of monsters. The rules of the map know it by `number`.
    Opponent {
        slot: Option<u8>,
        at: [i32; 2],
        number: u8,
    },
    /// A passage to another map, or to elsewhere on this one if `to` is 0.
    Door {
        at: [i32; 2],
        height: i32,
        /// How far it goes to the sides.
        size: [i32; 2],
        to: u8,
        out: [i32; 2],
        rise: i32,
    },
    /// A door that swings on its left edge (0x8008e8c4). `turn` counts 4096 to a round, from +x to +z.
    Swing {
        at: [i32; 2],
        height: i32,
        turn: i32,
    },
    /// A flame, `size` wide, or a ring of sparks that go up, which has no size of its own. `sprite` counts on the sheet
    /// of the effects.
    Light {
        at: [i32; 2],
        height: i32,
        size: Option<i32>,
        sprite: u8,
    },
}
/// What a map does in each tick, for its opponents and gates (0x800911c0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// While the opponent lives, the area closes around the hero, and their fight begins.
    Fight { opponent: u8, area: u8 },
    /// The gate is shut while the area is closed.
    WithArea { gate: u8, area: u8 },
    /// The gate is shut while the opponent lives.
    WithOpponent { gate: u8, opponent: u8 },
}
impl Floor<'_> {
    /// The list of commands behind the tiles. Each begins with 1 and its kind; fields with a number of values follow up
    /// to a zero.
    pub fn events(&self) -> Vec<Event> {
        self.commands().0
    }
    /// The rules behind the commands: an operation, and what it is about. Then two things that it asks for.
    pub fn rules(&self) -> Vec<Rule> {
        let all = self.commands().1.as_flattened().as_chunks::<8>().0;
        let rule = |r: &[u8; 8]| match *r {
            // (both, and the first of them alone)
            [6, _, 0x24, area, 3, opponent, 4, there] if there == area => {
                Some(Rule::Fight { opponent, area })
            }
            [9, _, 0x22, gate, 0x24, area, 0, 0] => Some(Rule::WithArea { gate, area }),
            [9, _, 0x22, gate, 3, opponent, 0, 0] => Some(Rule::WithOpponent { gate, opponent }),
            _ => None,
        };
        all.iter()
            .take_while(|r| r[0] != 0)
            .filter_map(rule)
            .collect()
    }
    /// The side of a tile where a gate hangs, counted like its walls.
    pub fn gate(&self, number: u8) -> Option<([usize; 2], u8)> {
        let cells = self.cells.as_chunks::<17>().0.iter().enumerate();
        cells
            .filter(|(_, c)| c[0] != 0 && number != 0)
            .find_map(|(i, c)| {
                let side = c[6..10].iter().position(|&n| n == number)?;
                Some(([i % self.width, i / self.width], side as u8))
            })
    }
    /// The events, and what comes after them.
    fn commands(&self) -> (Vec<Event>, &[[u8; 4]]) {
        let mut left = self.events.as_chunks::<4>().0.iter();
        let mut events = Vec::new();
        let mut words = left.by_ref().map(|b| i32::from_le_bytes(*b));
        while words.next() == Some(1) {
            let kind = words.next();
            let (mut at, mut value, mut height, mut sprite, mut turn) = (None, 0, 0, 0, 0);
            let mut number = 0;
            let (mut size, mut out, mut rise) = ([0; 2], [0; 2], 0);
            loop {
                let Some(field) = words.next() else {
                    return (events, &[]);
                };
                let count = match field {
                    0 => break,
                    2 | 11 => 3,
                    3 | 9 => 2,
                    4..=7 | 12 => 1,
                    _ => return (events, &[]),
                };
                let mut values = [0; 3];
                for value in &mut values[..count] {
                    let Some(word) = words.next() else {
                        return (events, &[]);
                    };
                    *value = word;
                }
                if field == 2 {
                    height = values[1];
                }
                match field {
                    // (the middle of the first tile is at -16 tiles, 0x800862e8)
                    2 | 3 => {
                        at = Some(
                            [values[0], values[count - 1]].map(|v| v.saturating_add(16 * TILE)),
                        )
                    }
                    4 => number = values[0] as u8,
                    5 => turn = values[0],
                    6 => value = values[0],
                    9 => size = [values[0], values[1]],
                    11 => {
                        out = [values[0], values[2]].map(|v| v.saturating_add(16 * TILE));
                        rise = values[1];
                    }
                    12 => sprite = values[0],
                    _ => {}
                }
            }
            match (kind, at) {
                (Some(1), Some(at)) => events.push(Event::Opponent {
                    slot: crate::rules::slot((value & 0xffff) as usize),
                    at,
                    number,
                }),
                (Some(8), Some(at)) => events.push(Event::Door {
                    at,
                    height,
                    size,
                    to: value as u8,
                    out,
                    rise,
                }),
                (Some(6), Some(at)) => events.push(Event::Swing { at, height, turn }),
                // (0x8008f4b8 and 0x8008f618)
                (Some(11), Some(at)) => events.push(Event::Light {
                    at,
                    height,
                    size: Some(value),
                    sprite: sprite as u8,
                }),
                (Some(12), Some(at)) => events.push(Event::Light {
                    at,
                    height,
                    size: None,
                    sprite: value as u8,
                }),
                _ => {}
            }
        }
        (events, left.as_slice())
    }
    pub fn tiles(&self) -> impl Iterator<Item = Tile> + '_ {
        self.cells
            .as_chunks::<17>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, c)| c[0] != 0)
            .map(|(i, c)| Tile {
                x: i % self.width,
                y: i / self.width,
                floor: c[0],
                walls: [c[1], c[2], c[3], c[4]],
                turn: c[15] >> 6,
                area: c[15] & 63,
                rise: i32::from(c[16].cast_signed()) * 1024,
            })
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
    fn rules_of_a_map() {
        let opponent = [
            1i32, 1, 3, -61440, -45056, 6, 0x200_006e, 4, 5, 0, // and no more
            0,
        ];
        // (as on the first floor of Practice)
        let rules: [u32; 11] = [
            0x0224_0006,
            0x0204_0503,
            0x0523_0006,
            0x0224_0503,
            0x0422_0009,
            0x0000_0224,
            0x0322_0009,
            0x0000_0503,
            0,
            0x0922_0009,
            0x0000_0503,
        ];
        let mut events: Vec<u8> = opponent.iter().flat_map(|w| w.to_le_bytes()).collect();
        events.extend(rules.iter().flat_map(|w| w.to_le_bytes()));
        let mut cells = [0; 34];
        (cells[17], cells[17 + 8]) = (1, 4);
        let mut floor = Floor {
            width: 1,
            height: 2,
            entry: [0; 2],
            cells: &cells,
            events: &events,
        };
        let expected = [
            Rule::Fight {
                opponent: 5,
                area: 2,
            },
            Rule::WithArea { gate: 4, area: 2 },
            Rule::WithOpponent {
                gate: 3,
                opponent: 5,
            },
        ];
        assert_eq!(floor.rules(), expected);
        assert_eq!(floor.gate(4), Some(([0, 1], 2)));
        assert_eq!((floor.gate(3), floor.gate(0)), (None, None));
        floor.events = &events[..20];
        assert_eq!(floor.rules(), []);
    }
    #[test]
    fn events_of_a_map() {
        let floor = |words: &[i32]| -> Vec<Event> {
            let events: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
            Floor {
                width: 0,
                height: 0,
                entry: [0; 2],
                cells: &[],
                events: &events,
            }
            .events()
        };
        let opponent = [1, 1, 3, -61440, -45056, 6, 0x200_006e, 4, 3, 0];
        let door = [
            1, 8, 2, -6144, 0, -28672, 9, 1024, 1024, 6, 20, 11, 0, 0, 0, 5, 0, 12, 0, 0,
        ];
        let mut words = opponent.to_vec();
        words.extend(door);
        words.extend([1, 6, 2, -4096, 512, 2048, 5, 3072, 6, 0, 0]);
        words.extend([1, 11, 2, 4096, 1500, 0, 6, 307, 12, 58, 0]);
        words.extend([1, 12, 2, 0, 0, 4096, 6, 54, 0]);
        words.extend([0, 0x0224_0006]);
        let expected = [
            Event::Opponent {
                slot: Some(21),
                at: [TILE, 5 * TILE],
                number: 3,
            },
            Event::Door {
                at: [59392, 9 * TILE],
                height: 0,
                size: [1024; 2],
                to: 20,
                out: [16 * TILE; 2],
                rise: 0,
            },
            Event::Swing {
                at: [15 * TILE, 16 * TILE + 2048],
                height: 512,
                turn: 3072,
            },
            Event::Light {
                at: [17 * TILE, 16 * TILE],
                height: 1500,
                size: Some(307),
                sprite: 58,
            },
            Event::Light {
                at: [16 * TILE, 17 * TILE],
                height: 0,
                size: None,
                sprite: 54,
            },
        ];
        assert_eq!(floor(&words), expected);
        assert_eq!(floor(&words[..15]), expected[..1]);
        assert_eq!(floor(&[1, 1, 99, 0]), []);
    }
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
        scene[280..285].copy_from_slice(&[5, 0, 180, 0, 7]);
        (scene[295], scene[296]) = (0x82, 254);
        let s = Scene::read(&scene).unwrap();
        let tile = Tile {
            x: 0,
            y: 0,
            floor: 5,
            walls: [0, 180, 0, 7],
            turn: 2,
            area: 2,
            rise: -2048,
        };
        assert_eq!(s.floors[0].tiles().collect::<Vec<_>>(), [tile]);
        scene[152] = 2;
        assert!(Scene::read(&scene).is_err());
    }
    #[test]
    fn detail_tables() {
        let mut header = vec![0; 128 + 9];
        header[20] = 2;
        header[24] = 1;
        header[100] = 1;
        for (i, b) in header[128..].iter_mut().enumerate() {
            *b = 10 + i as u8;
        }
        let s = Scene {
            header: &header,
            floors: Vec::new(),
        };
        assert_eq!(s.resolve(0, 9, 2), Some(9));
        assert_eq!(s.resolve(0, 180, 0), Some(10));
        assert_eq!(s.resolve(0, 181, 2), Some(15));
        assert_eq!(s.resolve(0, 182, 0), None);
        assert_eq!(s.resolve(1, 180, 1), Some(17));
        assert_eq!(s.resolve(1, 181, 1), None);
        assert_eq!(s.door(), Some([1, 1]));
    }
    #[test]
    fn solids_in_front_of_a_mesh() {
        let mut b = Vec::new();
        for word in [
            0x8000_0003u32,
            8,
            0,
            0,
            0,
            0,
            -4i32 as u32,
            48,
            4,
            40,
            3,
            0x106,
            0x0666_0000,
            0x1000_f800,
            0x0800_0666,
            5,
            512,
            9,
            0,
        ] {
            b.extend(word.to_le_bytes());
        }
        let wall = Solid::Side {
            axis: 2,
            middle: [0, 0x666, -2048],
            up: true,
            half: [0x666, 2048],
        };
        assert_eq!(tile_solids(&b), Some(vec![wall, Solid::Level(512)]));
        b[44] = 77;
        assert_eq!(tile_solids(&b), None);
        assert_eq!(tile_solids(&b[..40]), None);
    }
    #[test]
    fn a_wall_turns_to_its_side() {
        let middle = [0, 100, -2048];
        let sides = [0, 1, 2, 3].map(|i| turned(middle, i));
        assert_eq!(
            sides,
            [
                [0, 100, -2048],
                [-2048, 100, 0],
                [0, 100, 2048],
                [2048, 100, 0]
            ]
        );
        assert_eq!(turned(turned([5, 6, 7], 1), 3), [5, 6, 7]);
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
        let mut count = [0usize; 6];
        let mut raised = vec![];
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
            if room
                .floors
                .iter()
                .flat_map(Floor::tiles)
                .any(|t| t.rise != 0)
            {
                raised.push(id);
            }
            for layer in 0..2 {
                let models = tile_meshes(&geo, layer)
                    .with_context(|| format!("scene {id} layer {layer}"))?;
                let solids = solids(&geo, layer).with_context(|| format!("scene {id}"))?;
                ensure!(solids.len() == models.len(), "solids of scene {id}");
                count[5] += solids.iter().map(Vec::len).sum::<usize>();
                count[0] += models.len();
                count[1] += models.iter().map(|g| g.faces.len()).sum::<usize>();
                if layer == 0 {
                    count[2] += room.floors.len();
                }
                for tile in room.floors.iter().flat_map(Floor::tiles) {
                    let ids = if layer == 0 {
                        vec![tile.floor]
                    } else {
                        tile.walls.into_iter().filter(|&w| w != 0).collect()
                    };
                    count[3 + layer] += ids.len();
                    for id in ids {
                        for detail in 0..3 {
                            ensure!(
                                room.resolve(layer, id, detail)
                                    .is_some_and(|i| i < models.len()),
                                "bad mesh {id}"
                            );
                        }
                    }
                }
            }
        }
        assert_eq!(count, [1313, 37764, 88, 3028, 1933, 7376]);
        assert_eq!(raised, [3, 7, 24, 34, 36, 39]);
        Ok(())
    }
}
