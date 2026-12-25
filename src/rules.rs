//! What Quest is made of beside its rooms, from the SLPM-86033 executable: the items with their names, prices and
//! amounts, the opponents with their life, levels and what they leave behind, and who is on which floor.
use crate::blocks::dword;
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;

pub const FILE: &str = "parts/quest.bin";
const ITEMS: usize = 0x800d_4d54;
const ITEM: usize = 24;
/// Items are numbered from 1.
pub const COUNT: usize = 117;
const KINDS: usize = 0x800d_5864;
const KIND: usize = 36;
/// The kinds that are colors of potions. The last one is always that of the White potion.
pub const COLORS: usize = 30;
const RGB: usize = 0x800d_6458;
const PLUS: usize = 0x800d_64b4;
const STOCK: usize = 0x800d_64d4;
const ENEMIES: usize = 0x800d_9ac0;
/// The doors of each map: a list of rows of eleven words, up to a negative one.
const DOORS: usize = 0x800d_7758;
const DOOR: usize = 44;
const ROOMS: usize = 51;
/// The lists of floors of the dungeons that are made anew for every visit, in the order of the story.
const FLOORS: [usize; 7] = [
    0x800d_f2a4,
    0x800d_f344,
    0x800d_f41c,
    0x800d_f4c0,
    0x800d_f594,
    0x800d_f66c,
    0x800d_f780,
];
/// Levels of an opponent: seven of its attacks and six of its defence.
pub const LEVELS: usize = 13;

/// What an item does when it is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Nothing,
    /// The number of the item says which.
    Potion,
    Food,
    Rotten,
    /// Leaves a bone.
    Chicken,
    BadChicken,
    BlueJelly,
    GreenJelly,
    YellowJelly,
    RedJelly,
    BlackJelly,
    Dynamite,
    /// Only of use when it is thrown.
    Throw,
}
const USES: [(usize, Use); 11] = [
    (0, Use::Nothing),
    (0x8009_19c0, Use::Food),
    (0x8009_1a14, Use::Rotten),
    (0x8009_1ba4, Use::Chicken),
    (0x8009_1acc, Use::BadChicken),
    (0x8009_1bd4, Use::BlueJelly),
    (0x8009_1c54, Use::GreenJelly),
    (0x8009_1cb4, Use::YellowJelly),
    (0x8009_1d24, Use::RedJelly),
    (0x8009_1d98, Use::BlackJelly),
    (0x8009_1afc, Use::Dynamite),
];
const THROWN: usize = 0x8009_3138;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    /// What it does, with `%d` for the amount.
    pub note: String,
    pub kind: u8,
    /// How much life it takes when it is thrown at somebody.
    pub damage: u8,
    /// See the constants of [`Item`].
    pub flags: u8,
    pub action: Use,
    pub amount: i16,
    pub price: u16,
}
impl Item {
    pub const GEM: u8 = 0x04;
    pub const MONEY: u8 = 0x10;
    pub const KEY: u8 = 0x20;
    pub const POTION: u8 = 0x40;
}
/// A fighter of a Quest floor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Enemy {
    pub life: u16,
    /// How far it walks on the map in a tick. A tile is 4096 long.
    pub speed: u8,
    pub levels: [u8; LEVELS],
    /// How often it leaves which item. 252 to 255 stand for a random number of capture stones, a random gem, a random
    /// amount of money and a random potion.
    pub drops: Vec<(u8, u8)>,
    /// What it wears in its five slots, with the same numbers for random ones. It leaves that too.
    pub worn: Vec<u8>,
}
impl Enemy {
    pub const SLOTS: usize = 5;
}
/// How an opponent behaves on a generated floor until its fight begins (0x8008c7f4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gait {
    /// It waits for the hero to come into its room.
    #[default]
    Stands = 1,
    /// Straight on, and anywhere from a wall.
    Wanders = 5,
    /// To the hero.
    Chases = 6,
    /// To the hero too, with another choice where two ways are as good.
    Hunts = 7,
    Flees = 13,
}
impl Gait {
    fn of(line: u8) -> Option<Self> {
        let all = [
            Self::Stands,
            Self::Wanders,
            Self::Chases,
            Self::Hunts,
            Self::Flees,
        ];
        all.into_iter().find(|&gait| gait as u8 == line)
    }
}
/// What stands in the middle of a cell of a generated floor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thing {
    /// A slot of the roster.
    Opponent(u8, Gait),
    /// The way to the next generated floor.
    Shaft,
    /// The way to a floor of the map of the dungeon.
    Landing(u8),
}
impl Thing {
    fn write(self) -> [u8; 2] {
        match self {
            Self::Opponent(slot, gait) => [gait as u8, slot],
            Self::Shaft => [3, 0],
            Self::Landing(floor) => [4, floor],
        }
    }
    fn read([kind, value]: [u8; 2]) -> Result<Self> {
        if let Some(gait) = Gait::of(kind) {
            return Ok(Self::Opponent(value, gait));
        }
        Ok(match kind {
            3 => Self::Shaft,
            4 => Self::Landing(value),
            _ => anyhow::bail!("unknown thing on a Quest floor"),
        })
    }
}
/// When more things come to a floor (0x800a9c30).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wave {
    #[default]
    Never,
    /// Once, when all opponents are beaten.
    Cleared,
    /// Every time that so many opponents are beaten.
    Every(u8),
}
/// The script of a generated floor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Level {
    pub things: Vec<Thing>,
    pub wave: Wave,
    /// How many of `later` come in a wave.
    pub more: u8,
    pub later: Vec<Thing>,
    /// The most opponents that can come to the floor.
    pub most: u8,
}
impl Level {
    pub fn opponents(&self) -> impl Iterator<Item = u8> + '_ {
        let all = self.things.iter().chain(&self.later);
        all.filter_map(|thing| match thing {
            Thing::Opponent(slot, _) => Some(*slot),
            _ => None,
        })
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dungeon {
    /// The items that can be found here.
    pub items: Vec<u8>,
    /// The generated floors, between the entrance and the last floor.
    pub floors: Vec<Level>,
}
/// A way from one map to another. Points are in the units of the tiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Door {
    pub room: u8,
    /// Of the maps of this room.
    pub floor: u8,
    pub at: [i32; 2],
    pub height: i32,
    /// The edge of a map, and not a narrow door.
    pub wide: bool,
    pub to: u8,
    pub to_floor: u8,
    /// Where one comes out, and how high.
    pub out: [i32; 2],
    pub rise: i32,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    items: Vec<Item>,
    pub colors: Vec<(String, [u8; 3])>,
    /// The levels that a random gem can have.
    pub plus: Vec<i8>,
    pub stock: Vec<u8>,
    pub enemies: BTreeMap<u8, Enemy>,
    pub dungeons: Vec<Dungeon>,
    pub doors: Vec<Door>,
}

struct Exe<'a> {
    data: &'a [u8],
    base: usize,
}
impl<'a> Exe<'a> {
    fn bytes(&self, address: usize, n: usize) -> Result<&'a [u8]> {
        let from = address.checked_sub(self.base).context("bad Quest table")?;
        self.data
            .get(from..)
            .and_then(|d| d.get(..n))
            .context("short Quest table")
    }
    fn word(&self, address: usize) -> Result<usize> {
        dword(self.bytes(address, 4)?, 0).context("short Quest table")
    }
    fn text(&self, address: usize) -> Result<String> {
        let from = address.checked_sub(self.base).context("bad Quest text")?;
        let rest = self.data.get(from..).context("bad Quest text")?;
        let end = rest.iter().take(64).position(|&b| b == 0);
        let text = &rest[..end.context("endless Quest text")?];
        ensure!(
            text.iter().all(|b| (32..127).contains(b)),
            "unreadable Quest text"
        );
        Ok(String::from_utf8_lossy(text).into_owned())
    }
}

/// The slot of a fighter in the roster, by the model that the scripts of Quest name.
pub(crate) fn slot(model: usize) -> Option<u8> {
    let n = model.checked_sub(92)?;
    let slot = crate::roster::QUEST_START + n / 3;
    (n % 3 == 0 && slot < crate::roster::PLAYABLE).then_some(slot as u8)
}
fn items(exe: &Exe) -> Result<Vec<Item>> {
    let read = |id: usize| {
        let row = exe.bytes(ITEMS + id * ITEM, ITEM)?;
        let half = |i| u16::from_le_bytes([row[i], row[i + 1]]);
        let pointer = |i| dword(row, i).unwrap_or(0);
        let flags = half(6) as u8;
        let action = match pointer(8) {
            0 if pointer(12) == THROWN && flags & Item::MONEY == 0 => Use::Throw,
            _ if flags & Item::POTION != 0 => Use::Potion,
            at => USES
                .iter()
                .find(|(address, _)| *address == at)
                .map(|(_, action)| *action)
                .with_context(|| format!("unknown use of item {id}"))?,
        };
        Ok(Item {
            // (money has only a description)
            name: exe.text(match pointer(16) {
                0 => pointer(20),
                name => name,
            })?,
            note: exe.text(pointer(20))?.replace("%%", "%"),
            kind: row[0],
            damage: row[1],
            flags,
            action,
            amount: half(2) as i16,
            price: half(4),
        })
    };
    (1..=COUNT).map(read).collect()
}
fn enemies(exe: &Exe) -> Result<BTreeMap<u8, Enemy>> {
    let mut all = BTreeMap::new();
    let mut at = ENEMIES;
    let mut open: Option<(Option<u8>, Enemy)> = None;
    for _ in 0..16_384 {
        let line = exe.word(at)?;
        at += 4;
        let (value, kind, chance) = (line & 0xffff, line >> 16 & 255, line >> 24);
        match kind {
            1 if open.is_none() => {
                let blank = Enemy {
                    life: 128,
                    speed: 128,
                    levels: [1; LEVELS],
                    drops: Vec::new(),
                    worn: Vec::new(),
                };
                open = Some((slot(value), blank));
            }
            0 | 255 => {
                if let Some((Some(slot), enemy)) = open.take() {
                    all.insert(slot, enemy);
                }
                if kind == 255 {
                    return Ok(all);
                }
            }
            _ => {
                let Some((_, enemy)) = &mut open else {
                    continue;
                };
                match kind {
                    14 => enemy.life = value as u16,
                    23 => enemy.speed = u8::try_from(value).context("bad Quest speed")?,
                    15 => enemy.drops.push((chance as u8, value as u8)),
                    20 => enemy.worn.push(value as u8),
                    17 => {
                        let level = value as u8;
                        match value >> 8 {
                            255 => enemy.levels = [level; LEVELS],
                            // (one line for the whole defence)
                            7 => enemy.levels[7..].fill(level),
                            i => *enemy.levels.get_mut(i).context("bad Quest level")? = level,
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    anyhow::bail!("endless list of Quest opponents")
}
/// The lines of a generated floor (0x800a9410, 0x800a9898).
fn level(exe: &Exe, mut from: usize) -> Result<Level> {
    let mut level = Level {
        most: 15,
        ..Level::default()
    };
    let mut later = false;
    for _ in 0..256 {
        let line = exe.word(from)?;
        from += 4;
        let value = line & 0xff_ffff;
        let thing = match line >> 24 {
            kind @ (1 | 5 | 6 | 7 | 13) => {
                let gait = Gait::of(kind as u8).unwrap_or_default();
                let slot = slot(value & 0xffff).context("unknown Quest opponent")?;
                Thing::Opponent(slot, gait)
            }
            3 => Thing::Shaft,
            4 => Thing::Landing(value as u8),
            8 => {
                level.more = value as u8;
                level.wave = match (value >> 8 & 255, value >> 16) {
                    (1, _) => Wave::Cleared,
                    (_, 0) => Wave::Never,
                    (_, n) => Wave::Every(n as u8),
                };
                later = true;
                continue;
            }
            9 => {
                later = false;
                continue;
            }
            12 => {
                level.most = value as u8;
                continue;
            }
            255 => return Ok(level),
            // (14 is the music)
            _ => continue,
        };
        if later {
            level.later.push(thing);
        } else {
            level.things.push(thing);
        }
    }
    anyhow::bail!("endless Quest floor")
}
fn dungeon(exe: &Exe, mut at: usize) -> Result<Dungeon> {
    let mut dungeon = Dungeon::default();
    for _ in 0..512 {
        let line = exe.word(at)?;
        if line == 0 {
            return Ok(dungeon);
        }
        match line >> 24 {
            1 => dungeon.floors.push(level(exe, exe.word(at + 4)?)?),
            2 => dungeon.items.push((line >> 8) as u8),
            _ => {}
        }
        let n = line & 255;
        ensure!(n > 0, "bad Quest floor list");
        at += n * 4;
    }
    anyhow::bail!("endless Quest floor list")
}

/// The doors that the original puts in its maps (0x8009cd08).
fn doors(exe: &Exe) -> Result<Vec<Door>> {
    let mut all = Vec::new();
    for room in 0..ROOMS {
        let mut at = exe.word(DOORS + room * 4)?;
        if at == 0 {
            continue;
        }
        for n in 0.. {
            ensure!(n < 16, "endless list of Quest doors");
            let row = exe.bytes(at, DOOR)?;
            let word = |i: usize| i32::from_le_bytes([0, 1, 2, 3].map(|b| row[i * 4 + b]));
            at += DOOR;
            if word(0) < 0 {
                break;
            }
            // (the original skips those of the third kind, and some lead nowhere)
            let kind = word(0) >> 8;
            if kind == 2 || [word(3), word(5)] == [0; 2] {
                continue;
            }
            let point = |x: i32, z: i32| [x, z].map(|v| v.saturating_add(16 * crate::quest::TILE));
            let byte = |n: i32| u8::try_from(n).context("bad Quest door");
            all.push(Door {
                room: room as u8,
                floor: word(0) as u8,
                at: point(word(7), word(9)),
                height: word(8),
                wide: kind == 1,
                to: byte(word(1))?,
                to_floor: byte(word(2))?,
                out: point(word(3), word(5)),
                rise: word(4),
            });
        }
    }
    Ok(all)
}

pub fn extract(exe: &[u8]) -> Result<Vec<u8>> {
    ensure!(exe.starts_with(b"PS-X EXE"), "expected SLPM-86033");
    let base = dword(exe, 0x18)
        .and_then(|n| n.checked_sub(2048))
        .context("bad EXE load address")?;
    let exe = Exe { data: exe, base };
    let colors = (0..COLORS).map(|i| {
        let rgb = exe.bytes(RGB + i * 3, 3)?;
        let name = exe.text(exe.word(KINDS + i * KIND + 24)?)?;
        Ok((name, [rgb[0], rgb[1], rgb[2]]))
    });
    let stock = exe.bytes(STOCK, 64)?;
    let rules = Rules {
        items: items(&exe)?,
        colors: colors.collect::<Result<_>>()?,
        plus: exe.bytes(PLUS, 32)?.iter().map(|&b| b as i8).collect(),
        stock: stock.iter().copied().take_while(|&id| id != 0).collect(),
        enemies: enemies(&exe)?,
        dungeons: FLOORS
            .iter()
            .map(|&at| dungeon(&exe, at))
            .collect::<Result<_>>()?,
        doors: doors(&exe)?,
    };
    let data = rules.write()?;
    ensure!(Rules::read(&data)? == rules, "Quest rules do not read back");
    Ok(data)
}

/// Bytes with their number in front.
fn put(out: &mut Vec<u8>, bytes: &[u8]) -> Result<()> {
    out.push(u8::try_from(bytes.len()).context("too many Quest entries")?);
    out.extend_from_slice(bytes);
    Ok(())
}
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn things(&mut self) -> Result<Vec<Thing>> {
        let list = self.list()?.as_chunks::<2>().0;
        list.iter().map(|&thing| Thing::read(thing)).collect()
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n).context("short Quest rules")?;
        self.0 = b;
        Ok(a)
    }
    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn half(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }
    fn list(&mut self) -> Result<&'a [u8]> {
        let n = self.byte()?;
        self.take(n.into())
    }
    fn text(&mut self) -> Result<String> {
        Ok(std::str::from_utf8(self.list()?)?.to_owned())
    }
}
impl Rules {
    fn write(&self) -> Result<Vec<u8>> {
        let mut out = vec![self.items.len() as u8];
        for item in &self.items {
            out.extend([item.kind, item.damage, item.flags, item.action as u8]);
            out.extend(item.amount.to_le_bytes());
            out.extend(item.price.to_le_bytes());
            put(&mut out, item.name.as_bytes())?;
            put(&mut out, item.note.as_bytes())?;
        }
        out.push(self.colors.len() as u8);
        for (name, rgb) in &self.colors {
            out.extend(rgb);
            put(&mut out, name.as_bytes())?;
        }
        put(
            &mut out,
            &self.plus.iter().map(|&n| n as u8).collect::<Vec<_>>(),
        )?;
        put(&mut out, &self.stock)?;
        out.push(self.enemies.len() as u8);
        for (slot, enemy) in &self.enemies {
            out.push(*slot);
            out.extend(enemy.life.to_le_bytes());
            out.push(enemy.speed);
            out.extend(enemy.levels);
            let drops: Vec<_> = enemy.drops.iter().flat_map(|&(n, id)| [n, id]).collect();
            put(&mut out, &drops)?;
            put(&mut out, &enemy.worn)?;
        }
        out.push(self.dungeons.len() as u8);
        for dungeon in &self.dungeons {
            put(&mut out, &dungeon.items)?;
            out.push(dungeon.floors.len() as u8);
            for floor in &dungeon.floors {
                for list in [&floor.things, &floor.later] {
                    let list: Vec<_> = list.iter().flat_map(|thing| thing.write()).collect();
                    put(&mut out, &list)?;
                }
                let wave = match floor.wave {
                    Wave::Never => 0,
                    Wave::Every(n) => n,
                    Wave::Cleared => 255,
                };
                out.extend([wave, floor.more, floor.most]);
            }
        }
        out.push(u8::try_from(self.doors.len()).context("too many Quest doors")?);
        for d in &self.doors {
            out.extend([d.room, d.floor, d.wide.into(), d.to, d.to_floor]);
            for n in [d.at[0], d.height, d.at[1], d.out[0], d.rise, d.out[1]] {
                out.extend(n.to_le_bytes());
            }
        }
        Ok(out)
    }
    pub fn read(data: &[u8]) -> Result<Self> {
        let mut r = Reader(data);
        let mut rules = Self::default();
        for _ in 0..r.byte()? {
            let head = r.take(4)?;
            let action = USES.iter().map(|(_, action)| *action);
            rules.items.push(Item {
                kind: head[0],
                damage: head[1],
                flags: head[2],
                action: action
                    .chain([Use::Potion, Use::Throw])
                    .find(|&action| action as u8 == head[3])
                    .context("unknown use of a Quest item")?,
                amount: r.half()? as i16,
                price: r.half()?,
                name: r.text()?,
                note: r.text()?,
            });
        }
        for _ in 0..r.byte()? {
            let rgb = r.take(3)?.try_into()?;
            rules.colors.push((r.text()?, rgb));
        }
        rules.plus = r.list()?.iter().map(|&b| b as i8).collect();
        rules.stock = r.list()?.to_vec();
        for _ in 0..r.byte()? {
            let slot = r.byte()?;
            let enemy = Enemy {
                life: r.half()?,
                speed: r.byte()?,
                levels: r.take(LEVELS)?.try_into()?,
                drops: r
                    .list()?
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|d| (d[0], d[1]))
                    .collect(),
                worn: r.list()?.to_vec(),
            };
            rules.enemies.insert(slot, enemy);
        }
        for _ in 0..r.byte()? {
            let items = r.list()?.to_vec();
            let n = r.byte()?;
            let mut floors = Vec::new();
            for _ in 0..n {
                let (first, later) = (r.things()?, r.things()?);
                let [wave, more, most] = r.take(3)?.try_into()?;
                floors.push(Level {
                    things: first,
                    wave: match wave {
                        0 => Wave::Never,
                        255 => Wave::Cleared,
                        n => Wave::Every(n),
                    },
                    more,
                    later,
                    most,
                });
            }
            rules.dungeons.push(Dungeon { items, floors });
        }
        for _ in 0..r.byte()? {
            let [room, floor, wide, to, to_floor] = r.take(5)?.try_into()?;
            let mut n = [0; 6];
            for n in &mut n {
                *n = i32::from_le_bytes(r.take(4)?.try_into()?);
            }
            let [x, height, z, out_x, rise, out_z] = n;
            rules.doors.push(Door {
                room,
                floor,
                at: [x, z],
                height,
                wide: wide != 0,
                to,
                to_floor,
                out: [out_x, out_z],
                rise,
            });
        }
        ensure!(r.0.is_empty(), "Quest rules are too long");
        ensure!(
            rules.items.len() == COUNT
                && rules.colors.len() == COLORS
                && !rules.plus.is_empty()
                && rules.dungeons.len() == FLOORS.len(),
            "incomplete Quest rules"
        );
        ensure!(
            rules
                .doors
                .iter()
                .all(|d| usize::from(d.room.max(d.to)) < ROOMS),
            "unknown Quest map"
        );
        let known = |id: &u8| rules.item(*id).is_some();
        ensure!(
            rules.stock.iter().all(known)
                && rules.dungeons.iter().all(|d| d.items.iter().all(known)),
            "unknown Quest item"
        );
        ensure!(
            rules.enemies.values().all(|e| e.life > 0
                && e.speed > 0
                && e.worn.len() <= Enemy::SLOTS
                && e.drops
                    .iter()
                    .map(|(_, id)| id)
                    .chain(&e.worn)
                    .all(|id| *id >= 252 || known(id)))
                && rules
                    .dungeons
                    .iter()
                    .flat_map(|d| &d.floors)
                    .all(|f| f.opponents().count() > 0
                        && f.opponents().all(|s| rules.enemies.contains_key(&s))),
            "bad Quest opponents"
        );
        Ok(rules)
    }
    /// An item by its number, from 1.
    pub fn item(&self, id: u8) -> Option<&Item> {
        self.items.get(usize::from(id).checked_sub(1)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn models_of_scripts_are_roster_slots() {
        assert_eq!(slot(92), Some(15));
        assert_eq!(slot(197), Some(50));
        assert_eq!(slot(196), None);
        assert_eq!(slot(91), None);
        assert_eq!(slot(92 + 3 * 185), None);
    }
    #[test]
    fn damaged_rules_are_refused() {
        assert!(extract(b"PS-X EXE").is_err());
        assert!(Rules::read(&[]).is_err());
        assert!(Rules::read(&[0; 6]).is_err());
        assert!(Rules::read(&[1, 0, 0, 99, 0, 0, 0, 0, 0, 0]).is_err());
    }
    #[test]
    #[cfg(feature = "cli")]
    #[ignore = "needs OK_TOBAL2_CUE"]
    fn rules_of_the_disc() -> Result<()> {
        use ok_converter_common::disc::{Disc, Iso};
        let disc = Disc::open_path(std::path::Path::new(
            &std::env::var_os("OK_TOBAL2_CUE").context("cue")?,
        ))?;
        let mut iso = Iso::open(disc.data()?)?;
        let (l, n) = iso.find("SLPM_860.33").context("exe")?;
        let exe = iso.read_file(l, n)?;
        let rules = Rules::read(&extract(&exe)?)?;
        let item = |id| rules.item(id).unwrap();
        assert_eq!((item(1).name.as_str(), item(1).price), ("Life+", 160));
        assert_eq!(item(1).action, Use::Potion);
        assert_eq!(item(31).note, "Max Life +%d%");
        assert_eq!(item(52).action, Use::BlueJelly);
        assert_eq!(item(59).action, Use::Throw);
        assert_eq!([41, 51, 58, 61].map(|id| item(id).damage), [0, 1, 100, 70]);
        assert_eq!(item(74).action, Use::BadChicken);
        assert_eq!(item(117).name, "Wise Rock");
        assert_eq!(rules.colors[29].0, "White");
        assert_eq!(rules.stock.len(), 36);
        let floors = rules.dungeons.iter().map(|d| d.floors.len());
        assert_eq!(floors.collect::<Vec<_>>(), [4, 7, 4, 4, 6, 11, 36]);
        // The first floor: a jelly with 50 life at level 1 that leaves a jelly to eat.
        let floor = &rules.dungeons[0].floors[0];
        let first = &rules.enemies[&floor.opponents().next().unwrap()];
        assert_eq!((first.life, first.levels), (50, [1; LEVELS]));
        assert_eq!(first.speed, 128);
        assert!(rules.enemies.values().any(|e| e.speed == 64));
        assert_eq!(
            (&first.drops[..], &first.worn[..]),
            (&[(10, 52)][..], &[][..])
        );
        // Who wears something has a random gem, and one has the gem that is full of life.
        let worn: Vec<_> = rules.enemies.values().flat_map(|e| &e.worn).collect();
        let count = |id| worn.iter().filter(|&&&n| n == id).count();
        assert_eq!((worn.len(), count(253), count(40)), (22, 21, 1));
        assert_eq!((floor.things[0], floor.wave), (Thing::Shaft, Wave::Never));
        // Every floor has one way on. In the ship it comes when all opponents are beaten.
        for (i, dungeon) in rules.dungeons.iter().enumerate() {
            for (n, floor) in dungeon.floors.iter().enumerate() {
                let way = if n + 1 == dungeon.floors.len() {
                    Thing::Landing(3)
                } else {
                    Thing::Shaft
                };
                let ways = |list: &[Thing]| list.iter().filter(|&&t| t == way).count();
                let later = ways(&floor.later);
                assert_eq!(ways(&floor.things) + later, 1, "{i} {n}");
                assert!(i != 2 || later == 1);
                assert!(floor.things.len() < 16);
                // Who is there from the start waits, who comes later walks.
                let stands = |t: &Thing| match t {
                    Thing::Opponent(_, gait) => Some(*gait == Gait::Stands),
                    _ => None,
                };
                assert!(floor.things.iter().filter_map(stands).all(|s| s));
                assert!(!floor.later.iter().filter_map(stands).any(|s| s));
                if later == 1 {
                    assert_eq!(floor.wave, Wave::Cleared);
                    assert_eq!(usize::from(floor.more), floor.later.len());
                }
            }
        }
        // The shop has one door, to Tagaro, and Tagaro one to the shop.
        let ways = |room, to| {
            rules
                .doors
                .iter()
                .filter(move |d| (d.room, d.to) == (room, to))
        };
        let [out, back] = [ways(11, 26), ways(26, 11)].map(|mut w| *w.next().unwrap());
        assert_eq!(rules.doors.iter().filter(|d| d.room == 11).count(), 1);
        assert!(!out.wide && out.height == 0 && back.height == 512);
        let tile = |p: [i32; 2]| p.map(|v| (v + 2048) / 4096);
        assert_eq!((tile(out.out), tile(back.out)), ([14, 7], [2, 1]));
        assert!(ways(26, 29).all(|d| d.wide));
        assert_eq!(ways(23, 20).map(|d| d.floor).collect::<Vec<_>>(), [3]);
        let pyramid = &rules.dungeons[1].floors[3];
        assert_eq!(
            (pyramid.wave, pyramid.more, pyramid.most),
            (Wave::Every(4), 2, 18)
        );
        Ok(())
    }
}
