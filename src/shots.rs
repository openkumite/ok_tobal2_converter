//! Where the camera goes while nobody fights: record 922 has three groups of shots, one after the other in turn
//! (0x8005b430 of SLPM-86033).
use crate::{
    blocks::{dword, word},
    motion,
};
use anyhow::{Context, Result, ensure};

pub const RECORD: usize = 922;
pub const FILE: &str = "raw/0922.bin";

/// The camera in a tick of a shot, and what it looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stand {
    pub eye: [i16; 3],
    pub target: [i16; 3],
}
pub type Shot = Vec<Stand>;
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shots {
    /// Around the ring before a fight.
    pub opening: Vec<Shot>,
    /// From the middle between two fighters: throws, and how a round ended once more.
    pub pair: Vec<Shot>,
    /// Around the winner.
    pub winner: Vec<Shot>,
}
impl Shots {
    pub fn read(data: &[u8]) -> Result<Self> {
        let group = |i: usize| {
            let table = dword(data, 4 * i)
                .and_then(|at| data.get(at..))
                .context("short camera record")?;
            let count = usize::from(*table.first().context("empty camera group")?);
            ensure!(count > 0, "camera group without a shot");
            let shot = |j| {
                let at = dword(table, 4 + 4 * j).context("short camera group")?;
                shot(table.get(at..).context("camera shot outside its group")?)
            };
            (0..count)
                .map(|j| shot(j).with_context(|| format!("camera shot {i}:{j}")))
                .collect::<Result<_>>()
        };
        Ok(Self {
            opening: group(0)?,
            pair: group(1)?,
            winner: group(2)?,
        })
    }
}
/// How long it is, where the times and the values are, and what kind of channel each of the six is.
fn shot(b: &[u8]) -> Result<Shot> {
    let head = b.get(..9).context("short camera shot")?;
    let (frames, times, values) = (head[0], usize::from(head[2]), word(b, 4).unwrap());
    ensure!(
        9 <= times && times <= values && values <= b.len(),
        "invalid camera streams"
    );
    let (mut counts, mut ticks, mut rest) = (&b[9..times], &b[times..values], &b[values..]);
    let tracks = motion::channels(&head[6..9], 6, frames, &mut counts, &mut ticks, &mut rest)?;
    (0..frames)
        .map(|tick| {
            let mut all = [0; 6];
            for (v, track) in all.iter_mut().zip(&tracks) {
                *v = motion::channel(track, tick)?;
            }
            let [a, b, c, x, y, z] = all;
            Ok(Stand {
                eye: [a, b, c],
                target: [x, y, z],
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Three groups with one shot: it goes from 0 to 40 in 4 ticks, and looks at (7, 0, 1024).
    fn record() -> Vec<u8> {
        let mut shot = vec![4, 0, 10, 0, 10, 0];
        shot.extend(&(5u32 | 4 << 9 | 1 << 15).to_le_bytes()[..3]);
        shot.extend([0, 0, 0, 40, 0, 7, 0]);
        let mut group = vec![1, 0, 0, 0, 8, 0, 0, 0];
        group.extend(shot);
        let mut data: Vec<u8> = (0..3u32)
            .flat_map(|i| (12 + i * group.len() as u32).to_le_bytes())
            .collect();
        (0..3).for_each(|_| data.extend(&group));
        data
    }
    #[test]
    fn a_shot_ends_after_its_last_tick() -> Result<()> {
        let shots = Shots::read(&record())?;
        assert_eq!(shots.opening.len(), 1);
        let shot = &shots.winner[0];
        assert_eq!(
            shot.iter().map(|s| s.eye[0]).collect::<Vec<_>>(),
            [0, 10, 20, 30]
        );
        assert_eq!(
            shot[2],
            Stand {
                eye: [20, 0, 0],
                target: [7, 0, 1024]
            }
        );
        Ok(())
    }
    #[test]
    fn short_records_are_errors() {
        let data = record();
        for n in 0..data.len() {
            assert!(Shots::read(&data[..n]).is_err(), "{n}");
        }
    }
    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn the_disc_has_26_shots() -> Result<()> {
        let root = std::env::var_os("OK_TOBAL2_EXPORT").context("set OK_TOBAL2_EXPORT")?;
        let shots = Shots::read(&std::fs::read(std::path::Path::new(&root).join(FILE))?)?;
        let lengths = |all: &[Shot]| all.iter().map(Vec::len).collect::<Vec<_>>();
        assert_eq!(lengths(&shots.opening), [120; 10]);
        assert_eq!(lengths(&shots.pair), [255; 7]);
        assert_eq!(lengths(&shots.winner), [240; 9]);
        // Before a fight they all come to where it is seen from (0x8005db94).
        for shot in &shots.opening {
            let last = shot[119];
            let near = |a: i16, b: i16| a.abs_diff(b) < 80;
            assert!(near(last.eye[0], 0) && near(last.eye[1], 1331) && near(last.eye[2], 4096));
        }
        Ok(())
    }
}
