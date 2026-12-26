//! How the computer plays: its odds and the pads it presses, from the SLPM-86033 executable.
//!
//! A script is a list of pads, one per tick, as seen by the fighter. Every fighter has scripts of its own (above all
//! its combinations) beside the common ones, and picks one of a range of them.
use crate::blocks::dword;
use anyhow::{Context, Result, ensure};

pub const FILE: &str = "cpu/tables.bin";
/// Where the tables are in memory. Pointers in them are kept as they are.
const START: usize = 0x800c_5b78;
const END: usize = 0x800c_843c;
const COMMON: usize = 0x800c_6080;
/// Per fighter: its own scripts, the scripts it can use, and the ranges of these.
const OWN: usize = 0x800c_780c;
const USED: usize = 0x800c_7a60;
const RANGES: usize = 0x800c_7de4;
const LEVELS: usize = 0x800c_8328;
const REACH: usize = 0x800c_8344;
const QUEST: usize = 0x800c_8380;
const RULES: usize = 0x800c_83f4;
const MOODS: usize = 0x800c_8418;
const FAMILIES: usize = 94;
/// The family of every fighter, by its number on the disc. Stored behind the other tables.
const FAMILY: usize = 0x800d_3ac4;
const FIGHTERS: usize = crate::roster::PLAYABLE + 1;
const SIZE: usize = END - START + FIGHTERS;
/// The odds of one row, of 256.
pub const ODDS: usize = 11;
/// Opponents of a tournament.
pub const RUNGS: usize = 13;
pub const RANGE_COUNT: usize = 25;

pub fn extract(exe: &[u8]) -> Result<Vec<u8>> {
    let base = dword(exe, 0x18)
        .and_then(|n| n.checked_sub(2048))
        .context("bad EXE load address")?;
    let mut data = Vec::with_capacity(SIZE);
    for (address, n) in [(START, END - START), (FAMILY, FIGHTERS)] {
        let from = address.checked_sub(base).context("bad CPU table base")?;
        data.extend_from_slice(exe.get(from..from + n).context("short CPU tables")?);
    }
    Tables::read(&data)?;
    Ok(data)
}

/// One step of a script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    /// 1 up, 2 forward, 4 down, 8 back, 16 high, 32 middle, 64 low, 128 guard.
    pub keys: u8,
    /// Up and down are those of the pad, wherever the fighter looks.
    pub plain: bool,
    pub ticks: u8,
}

/// The mood the computer is in, which changes its odds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Even,
    /// It has much less health than the other one.
    Behind,
    /// It just lost much health.
    Hurt,
}

#[derive(Clone, Copy)]
pub struct Tables<'a>(&'a [u8]);
impl<'a> Tables<'a> {
    pub fn read(data: &'a [u8]) -> Result<Self> {
        ensure!(data.len() == SIZE, "wrong CPU table size");
        let t = Self(data);
        ensure!(
            data[END - START..]
                .iter()
                .all(|&f| usize::from(f) < FAMILIES),
            "bad CPU family"
        );
        for family in 0..FAMILIES {
            for range in 0..RANGE_COUNT {
                let [a, b] = t.range(family, range).context("bad CPU script range")?;
                ensure!(a <= b, "bad CPU script range");
                for id in a..=b {
                    ensure!(t.script(family, id).is_some(), "bad CPU script {id}");
                }
            }
        }
        for level in 0..3 {
            ensure!(
                t.odds(level, RUNGS - 1)
                    .and(t.training_odds(level))
                    .is_some(),
                "bad CPU odds"
            );
        }
        Ok(t)
    }
    fn bytes<const N: usize>(&self, address: usize) -> Option<[u8; N]> {
        let at = address.checked_sub(START)?;
        self.0[..END - START]
            .get(at..at.checked_add(N)?)?
            .try_into()
            .ok()
    }
    fn byte(&self, address: usize) -> Option<u8> {
        self.bytes::<1>(address).map(|b| b[0])
    }
    fn word(&self, address: usize) -> Option<usize> {
        self.bytes(address).map(|b| u32::from_le_bytes(b) as usize)
    }
    /// Which scripts the fighter of a roster slot uses.
    pub fn family(&self, slot: usize) -> usize {
        let id = END - START + crate::roster::disc_id(slot);
        self.0.get(id).copied().unwrap_or(0).into()
    }
    /// The first and the last script of a range.
    pub fn range(&self, family: usize, range: usize) -> Option<[u8; 2]> {
        let table = self.word(RANGES + 4 * family.min(FAMILIES - 1))?;
        self.bytes(table + 2 * range)
    }
    /// The presses of a script (0x8004278c).
    pub fn script(&self, family: usize, id: u8) -> Option<Vec<Press>> {
        let family = 4 * family.min(FAMILIES - 1);
        let entry = self.byte(self.word(USED + family)? + usize::from(id))?;
        let list = if entry & 0x80 != 0 {
            COMMON
        } else {
            self.word(OWN + family)?
        };
        let mut at = self.word(list + 4 * usize::from(entry & 0x7f))?;
        let mut presses = Vec::new();
        loop {
            let mut next = || {
                let b = self.byte(at);
                at += 1;
                b
            };
            let mut ticks = 1;
            let mut keys = next()?;
            if keys == 0xff {
                return Some(presses);
            }
            if keys == 0xef {
                ticks = next()?.max(1);
                keys = next()?;
            }
            let plain = keys == 0x0f;
            if plain {
                keys = next()?;
            }
            (presses.len() < 64).then_some(())?;
            presses.push(Press { keys, plain, ticks });
        }
    }
    /// The odds against the opponent of a round, on a level of difficulty.
    pub fn odds(&self, level: usize, rung: usize) -> Option<[u8; ODDS]> {
        let table = self.word(LEVELS + 4 * level.min(2))?;
        self.bytes(table + ODDS * rung.min(RUNGS - 1))
    }
    /// The odds in training. It counts as round 0 of a tournament, so the game reads what stands before the first
    /// round's (0x8003f13c).
    pub fn training_odds(&self, level: usize) -> Option<[u8; ODDS]> {
        let table = self.word(LEVELS + 4 * level.min(2))?;
        self.bytes(table.checked_sub(ODDS)?)
    }
    /// The odds of a quest's opponent, by a number of 10.
    pub fn quest_odds(&self, n: usize) -> Option<[u8; ODDS]> {
        self.bytes(QUEST + ODDS * (n % 10))
    }
    /// What a mood adds to the odds.
    pub fn mood(&self, mood: Mood) -> Option<[i8; ODDS]> {
        let row = match mood {
            Mood::Even => 0,
            Mood::Behind => 1,
            Mood::Hurt => 2,
        };
        self.bytes(MOODS + ODDS * row).map(|b| b.map(|v| v as i8))
    }
    /// What does not go by chance on a level. A quest has none.
    pub fn rules(&self, level: Option<usize>) -> Option<Rules> {
        let row: [u8; 12] = self.bytes(RULES + 12 * level.map_or(1, |n| n.min(2)))?;
        Some(Rules {
            patience: u16::from_le_bytes([row[0], row[1]]),
            notice: i16::from_le_bytes([row[4], row[5]]).into(),
            hops: level.is_some() && row[7] != 0,
        })
    }
    /// How much farther than others the fighter of a roster slot reaches.
    pub fn reach(&self, slot: usize) -> i32 {
        let id = crate::roster::disc_id(slot);
        match self.family(slot) {
            0x24 => 0xc00,
            _ if id < RUNGS => self.word(REACH + 4 * id).unwrap_or(0) as i32,
            _ => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// Ticks between two grabs.
    pub patience: u16,
    /// So many ticks before a strike lands it can still change its guard.
    pub notice: i32,
    /// It evades low strikes with an attack.
    pub hops: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(data: &mut [u8], address: usize, value: &[u8]) {
        data[address - START..][..value.len()].copy_from_slice(value);
    }
    /// Tables in which everything points to one script.
    fn blank(script: &[u8]) -> Vec<u8> {
        let mut data = vec![0; SIZE];
        put(&mut data, START, script);
        put(&mut data, COMMON, &(START as u32).to_le_bytes());
        for i in 0..FAMILIES {
            put(&mut data, USED + 4 * i, &0x800c_626cu32.to_le_bytes());
            put(&mut data, RANGES + 4 * i, &0x800c_62e4u32.to_le_bytes());
        }
        put(&mut data, 0x800c_626c, &[0x80]);
        for i in 0..3 {
            put(&mut data, LEVELS + 4 * i, &0x800c_814cu32.to_le_bytes());
        }
        data
    }

    #[test]
    fn scripts_wait_repeat_and_end() -> Result<()> {
        let data = blank(&[0xa4, 0xef, 27, 0, 0x0f, 2, 0xef, 12, 0x0f, 0x22, 0xff]);
        let press = |keys, plain, ticks| Press { keys, plain, ticks };
        let want = [
            press(0xa4, false, 1),
            press(0, false, 27),
            press(2, true, 1),
            press(0x22, true, 12),
        ];
        assert_eq!(
            Tables::read(&data)?.script(0, 0).as_deref(),
            Some(&want[..])
        );
        Ok(())
    }
    #[test]
    fn training_reads_what_stands_before_the_first_round() -> Result<()> {
        let mut data = blank(&[0xff]);
        let row = std::array::from_fn(|i| i as u8 + 1);
        put(&mut data, 0x800c_814c - ODDS, &row);
        let t = Tables::read(&data)?;
        assert_eq!(
            (t.training_odds(1), t.odds(1, 0)),
            (Some(row), Some([0; ODDS]))
        );
        Ok(())
    }
    #[test]
    fn broken_tables_are_refused() {
        assert!(Tables::read(&[]).is_err());
        // (a script without an end, and one that points out of the tables)
        assert!(Tables::read(&blank(&[1; 200])).is_err());
        let mut data = blank(&[0xff]);
        put(&mut data, COMMON, &u32::MAX.to_le_bytes());
        assert!(Tables::read(&data).is_err());
    }
}
