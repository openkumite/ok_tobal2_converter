//! Tobal 2 SLPM-86033, in fresh-save versus selection order. The disc
//! model index, the displayed order and the move bank order all differ.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Starter {
    pub name: &'static str,
    pub models: [usize; 2],
    pub bank: u16,
    /// Top left in the 8-bit page at (832, 0). Portraits are 56 by 70.
    pub portrait: [u8; 2],
    pub palette_row: u16,
}
const fn actor(
    name: &'static str,
    model: usize,
    bank: u16,
    portrait: [u8; 2],
    palette_row: u16,
) -> Starter {
    Starter {
        name,
        models: [model, model + 3],
        bank,
        portrait,
        palette_row,
    }
}
pub const STARTERS: [Starter; 10] = [
    actor("CHUJI", 13, 616, [112, 70], 501),
    actor("EPON", 19, 618, [112, 0], 510),
    actor("OLIEMS", 25, 617, [0, 70], 506),
    actor("HOM", 31, 619, [0, 140], 504),
    actor("FEI", 37, 620, [168, 70], 503),
    actor("MARY", 43, 621, [56, 70], 505),
    actor("ILL", 49, 622, [56, 0], 507),
    actor("GREN", 85, 627, [56, 140], 502),
    actor("DOCTOR V", 73, 623, [168, 0], 500),
    actor("CHACO", 79, 624, [0, 0], 508),
];
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn model_and_bank_ids_are_unique() {
        use std::collections::BTreeSet;
        let mut models = BTreeSet::new();
        let mut banks = BTreeSet::new();
        for starter in STARTERS {
            assert!(banks.insert(starter.bank));
            assert!(starter.models.into_iter().all(|id| models.insert(id)));
            assert!(starter.portrait[0] <= 200 && starter.portrait[1] <= 186);
        }
    }
}

// The normal fighters have two costumes with three detail slots each.
// DMX has one entry. Quest fighters use one triplet and may reuse IDs.
// Chocobo and Dog have an additional costume in a separate table range.
pub fn model_slots(i: usize) -> Vec<usize> {
    let mut slots: Vec<_> = match i {
        0..=14 => (6 * i..6 * i + 6).collect(),
        15 => vec![90],
        _ => (91 + 3 * (i - 16)..94 + 3 * (i - 16)).collect(),
    };
    match i {
        25 => slots.extend(0x1f0..0x1f3),
        16 => slots.extend(0x1f3..0x1f6),
        _ => {}
    }
    slots
}

use crate::blocks::{dword, word};
use anyhow::{Context, Result, ensure};

pub const PLAYABLE: usize = 200;
pub const QUEST_START: usize = 15;
pub const CATALOG_FILE: &str = "parts/roster.bin";
/// Slot order follows the ten portraits, then the five bosses and the
/// original numbered Quest list. Slot 15 in the executable is DMX, an empty
/// model using Nork's bank. It is not the first Quest fighter.
pub const fn disc_id(slot: usize) -> usize {
    match slot {
        2 => 3,
        3 => 2,
        0..=14 => slot,
        _ => slot + 1,
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Character {
    pub name: String,
    pub models: [usize; 2],
    pub bank: u16,
}
/// What a fighter's model file says about its body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    /// How high its pelvis is, of what its moves say.
    pub scale: f32,
    /// How it sounds when it is hit or lands: 0, 1 or 2, the last one for machines and the heaviest.
    pub build: u8,
    pub weight: u16,
    /// Which of the builds of [`crate::bodies`] it hits and is hit with.
    pub body: u8,
}
/// The record of how a fighter stands who has won a match, actions of its own from 0x9000 on (0x800d3a98 of
/// SLPM-86033). The last two bosses have these in their banks, and all creatures share [`crate::play::POSES`].
pub const fn victory(slot: usize) -> Option<usize> {
    const RECORDS: [usize; 13] = [
        909, 910, 912, 911, 913, 914, 915, 918, 916, 917, 919, 920, 921,
    ];
    let id = disc_id(slot);
    if id < RECORDS.len() {
        Some(RECORDS[id])
    } else {
        None
    }
}
/// A mesh of the same body with more faces, for when the camera is near: the ten and three of the bosses have one.
pub const fn finer(model: usize) -> Option<usize> {
    match model {
        13..=53 | 73..=88 | 91..=100 if model % 3 == 1 => Some(model + 1),
        _ => None,
    }
}
pub fn stats_file(model: usize) -> String {
    format!("parts/{model:04}_004.bin")
}
impl Stats {
    /// The stats block, and the model it belongs to.
    pub fn read(data: &[u8], model: &[u8]) -> Result<Self> {
        ensure!(data.len() == 108, "wrong stats size");
        let half = |i| word(data, i).unwrap_or(0) as u16;
        // (what the model says counts, and the stats of many creatures are of another one: 0x8002bffc)
        let own = crate::geometry::height(model).unwrap_or(half(8).into());
        let scale = match (own, half(12)) {
            (0, _) | (_, 0) => 1.,
            (own, of) => own as f32 / f32::from(of),
        };
        ensure!(
            (0.1..=4.).contains(&scale)
                && data[84] < 3
                && usize::from(data[60]) < crate::bodies::BUILDS,
            "invalid stats"
        );
        Ok(Self {
            scale,
            build: data[84],
            weight: half(24),
            body: data[60],
        })
    }
}

/// Extract names and identifiers from the player's executable. Do not
/// include executable code or file-system paths in the portable catalog.
pub fn catalog(exe: &[u8]) -> Result<Vec<u8>> {
    let dir = crate::play::directory(exe)?;
    let offset = dir.as_ptr() as usize - exe.as_ptr() as usize;
    let base = dword(exe, 0x18)
        .and_then(|n| n.checked_sub(2048))
        .context("bad load address")?;
    let mut bytes = Vec::with_capacity(PLAYABLE * 22);
    for slot in 0..PLAYABLE {
        let id = disc_id(slot);
        let ptr = dword(exe, offset + 0x3138 + 4 * id)
            .and_then(|p| p.checked_sub(base))
            .context("invalid name pointer")?;
        let data = exe.get(ptr..).context("name outside executable")?;
        let end = data
            .iter()
            .take(64)
            .position(|&c| c == 0)
            .context("unterminated fighter name")?;
        let name = std::str::from_utf8(&data[..end])?.trim();
        ensure!(
            !name.is_empty() && name.len() <= 16 && name.is_ascii(),
            "invalid name for fighter {id}"
        );
        let slots = model_slots(id);
        // Separate Quest entries for White Dog and Black Chocobo must
        // not be available through a costume toggle before they are earned.
        for j in [slots[1], if id < QUEST_START { slots[4] } else { slots[1] }] {
            let model = word(exe, offset + 0x2b1c + 2 * j).context("missing model index")? & 0x3fff;
            bytes.extend_from_slice(&(model as u16).to_le_bytes());
        }
        let bank = word(exe, offset + 0x6024 + id * 2).context("missing move index")?;
        bytes.extend_from_slice(&(bank as u16).to_le_bytes());
        bytes.extend_from_slice(name.as_bytes());
        bytes.resize(bytes.len() + 16 - name.len(), 0);
    }
    parse(&bytes)?;
    Ok(bytes)
}
pub fn parse(bytes: &[u8]) -> Result<Vec<Character>> {
    ensure!(bytes.len() == PLAYABLE * 22, "incomplete Tobal 2 catalog");
    let mut actors = Vec::with_capacity(PLAYABLE);
    for (slot, row) in bytes.as_chunks::<22>().0.iter().enumerate() {
        let get = |i| u16::from_le_bytes([row[i], row[i + 1]]);
        let models = [usize::from(get(0)), usize::from(get(2))];
        let bank = get(4);
        let name = std::str::from_utf8(&row[6..])?.trim_end_matches('\0');
        ensure!(
            !name.is_empty() && name.bytes().all(|b| b == b' ' || b.is_ascii_graphic()),
            "invalid character name"
        );
        ensure!(
            models.iter().all(|id| (12..616).contains(id)),
            "invalid battle mesh"
        );
        if slot < QUEST_START {
            ensure!(
                (616..632).contains(&bank) && models[1] == models[0] + 3,
                "invalid costume pair"
            );
        } else {
            ensure!(
                bank as usize == 677 + slot - QUEST_START && models[0] == models[1],
                "invalid Quest entry"
            );
        }
        if let Some(starter) = STARTERS.get(slot) {
            ensure!(
                bank == starter.bank && models == starter.models,
                "wrong starter order"
            );
        }
        actors.push(Character {
            name: name.to_owned(),
            models,
            bank,
        });
    }
    Ok(actors)
}

#[test]
fn a_finer_mesh_follows_that_of_a_fighter() {
    for starter in STARTERS {
        assert_eq!(
            starter.models.map(finer),
            starter.models.map(|m| Some(m + 1))
        );
    }
    assert_eq!(
        [12, 14, 55, 67, 91, 102, 166].map(finer),
        [None, None, None, None, Some(92), None, None]
    );
}

#[test]
fn fighters_win_in_their_own_way() {
    assert_eq!(
        [0, 1, 2, 3, 12, 13, 15].map(victory),
        [
            Some(909),
            Some(910),
            Some(911),
            Some(912),
            Some(921),
            None,
            None
        ]
    );
}

#[test]
fn catalog_skips_the_reserved_character() {
    assert_eq!(
        [
            disc_id(2),
            disc_id(3),
            disc_id(14),
            disc_id(15),
            disc_id(199)
        ],
        [3, 2, 14, 16, 200]
    );
    assert!(parse(&[]).is_err());
    assert!(parse(&[0; PLAYABLE * 22]).is_err());
}

#[test]
fn stats_give_the_size_of_the_body() -> Result<()> {
    let mut data = [0; 108];
    data[12..14].copy_from_slice(&11776_u16.to_le_bytes());
    data[24] = 70;
    let of = |scale, build| Stats {
        scale,
        build,
        weight: 70,
        body: 0,
    };
    assert_eq!(Stats::read(&data, &[])?, of(1., 0));
    data[8..10].copy_from_slice(&5888_u16.to_le_bytes());
    data[84] = 2;
    assert_eq!(Stats::read(&data, &[])?, of(0.5, 2));
    // The mesh starts at byte 8, and its records 24 bytes further.
    let mut model = [0; 64];
    model[4] = 8;
    for (at, n) in [(32, 6), (36, 12), (44, 2), (48, 12), (52, 23552_u32)] {
        model[at..at + 4].copy_from_slice(&n.to_le_bytes());
    }
    assert_eq!(Stats::read(&data, &model)?, of(2., 2));
    assert_eq!(Stats::read(&data, &model[..50])?, of(0.5, 2));
    data[84] = 3;
    assert!(Stats::read(&data, &[]).is_err());
    assert!(Stats::read(&data[1..], &[]).is_err());
    Ok(())
}
