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
    pub levels: [u8; LEVELS],
    /// How often it leaves which item. 252 to 255 stand for a random number of capture stones, a random gem, a random
    /// amount of money and a random potion.
    pub drops: Vec<(u8, u8)>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dungeon {
    /// The items that can be found here.
    pub items: Vec<u8>,
    /// The opponents of each floor, as slots of the roster. Many are in the list more than once.
    pub floors: Vec<Vec<u8>>,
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
fn slot(model: usize) -> Option<u8> {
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
                    levels: [1; LEVELS],
                    drops: Vec::new(),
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
                    15 => enemy.drops.push((chance as u8, value as u8)),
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
fn dungeon(exe: &Exe, mut at: usize) -> Result<Dungeon> {
    let mut dungeon = Dungeon::default();
    for _ in 0..512 {
        let line = exe.word(at)?;
        if line == 0 {
            return Ok(dungeon);
        }
        match line >> 24 {
            1 => {
                let mut floor = Vec::new();
                let mut from = exe.word(at + 4)?;
                for step in 0.. {
                    ensure!(step < 256, "endless Quest floor");
                    let line = exe.word(from)?;
                    from += 4;
                    match line >> 24 {
                        1 => floor.push(slot(line & 0xffff).context("unknown Quest opponent")?),
                        255 => break,
                        _ => {}
                    }
                }
                dungeon.floors.push(floor);
            }
            2 => dungeon.items.push((line >> 8) as u8),
            _ => {}
        }
        let n = line & 255;
        ensure!(n > 0, "bad Quest floor list");
        at += n * 4;
    }
    anyhow::bail!("endless Quest floor list")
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
            out.extend([item.kind, item.flags, item.action as u8]);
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
            out.extend(enemy.levels);
            let drops: Vec<_> = enemy.drops.iter().flat_map(|&(n, id)| [n, id]).collect();
            put(&mut out, &drops)?;
        }
        out.push(self.dungeons.len() as u8);
        for dungeon in &self.dungeons {
            put(&mut out, &dungeon.items)?;
            out.push(dungeon.floors.len() as u8);
            for floor in &dungeon.floors {
                put(&mut out, floor)?;
            }
        }
        Ok(out)
    }
    pub fn read(data: &[u8]) -> Result<Self> {
        let mut r = Reader(data);
        let mut rules = Self::default();
        for _ in 0..r.byte()? {
            let head = r.take(3)?;
            let action = USES.iter().map(|(_, action)| *action);
            rules.items.push(Item {
                kind: head[0],
                flags: head[1],
                action: action
                    .chain([Use::Potion, Use::Throw])
                    .find(|&action| action as u8 == head[2])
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
                levels: r.take(LEVELS)?.try_into()?,
                drops: r
                    .list()?
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|d| (d[0], d[1]))
                    .collect(),
            };
            rules.enemies.insert(slot, enemy);
        }
        for _ in 0..r.byte()? {
            let items = r.list()?.to_vec();
            let n = r.byte()?;
            let floors = (0..n)
                .map(|_| Ok(r.list()?.to_vec()))
                .collect::<Result<_>>()?;
            rules.dungeons.push(Dungeon { items, floors });
        }
        ensure!(r.0.is_empty(), "Quest rules are too long");
        ensure!(
            rules.items.len() == COUNT
                && rules.colors.len() == COLORS
                && !rules.plus.is_empty()
                && rules.dungeons.len() == FLOORS.len(),
            "incomplete Quest rules"
        );
        let known = |id: &u8| rules.item(*id).is_some();
        ensure!(
            rules.stock.iter().all(known)
                && rules.dungeons.iter().all(|d| d.items.iter().all(known)),
            "unknown Quest item"
        );
        ensure!(
            rules
                .enemies
                .values()
                .all(|e| e.life > 0 && e.drops.iter().all(|(_, id)| *id >= 252 || known(id)))
                && rules
                    .dungeons
                    .iter()
                    .flat_map(|d| &d.floors)
                    .all(|f| !f.is_empty() && f.iter().all(|s| rules.enemies.contains_key(s))),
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
        assert_eq!(item(74).action, Use::BadChicken);
        assert_eq!(item(117).name, "Wise Rock");
        assert_eq!(rules.colors[29].0, "White");
        assert_eq!(rules.stock.len(), 36);
        let floors = rules.dungeons.iter().map(|d| d.floors.len());
        assert_eq!(floors.collect::<Vec<_>>(), [4, 7, 4, 4, 6, 11, 36]);
        // The first floor: a jelly with 50 life at level 1 that leaves a jelly to eat.
        let first = &rules.enemies[&rules.dungeons[0].floors[0][0]];
        assert_eq!((first.life, first.levels), (50, [1; LEVELS]));
        assert_eq!(first.drops, [(10, 52)]);
        Ok(())
    }
}
