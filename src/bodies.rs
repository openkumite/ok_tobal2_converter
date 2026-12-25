//! The volumes a fighter hits, is hit and is pushed with. SLPM-86033 lays up to 23 spheres
//! along the joints of a body, in one of 40 builds, and each kind of strike hits with some of them.
use crate::blocks::dword;
use anyhow::{Context, Result, ensure};

pub const FILE: &str = "parts/bodies.bin";
pub const BUILDS: usize = 40;
pub const SPHERES: usize = 23;
pub const KINDS: usize = 70;
/// The joints a sphere can be at: the pelvis, two legs, the neck, two arms, a tail (20..25) and a head on a long neck (28).
pub const JOINTS: usize = 30;
/// How many numbers a fighter can have on the disc.
const FIGHTERS: usize = 256;
const SPHERE: usize = 12;
const BODY: usize = SPHERES * SPHERE;
const SIZE: usize = BUILDS * BODY + KINDS * 4 + FIGHTERS;

/// The builds and the strikes, in one file.
pub fn extract(exe: &[u8]) -> Result<Vec<u8>> {
    ensure!(exe.starts_with(b"PS-X EXE"), "expected SLPM-86033");
    let base = dword(exe, 0x18)
        .and_then(|x| x.checked_sub(2048))
        .context("bad EXE load address")?;
    let get = |address: usize, size: usize| {
        let at = address.checked_sub(base).context("invalid body address")?;
        exe.get(at..at + size).context("truncated body table")
    };
    let mut data = Vec::with_capacity(SIZE);
    for pointer in get(0x800d39f8, BUILDS * 4)?.as_chunks::<4>().0 {
        data.extend_from_slice(get(u32::from_le_bytes(*pointer) as usize, BODY)?);
    }
    data.extend_from_slice(get(0x800c989c, KINDS * 4)?);
    let mut frames = [0; FIGHTERS];
    // (the later of two lists counts, as in 0x8002ae30)
    for (address, size, clear, set) in [
        (0x800c576c, 40, 0, TAIL),
        (0x800c5794, 11, KIND, 1),
        (0x800c57a0, 76, KIND, 2),
        (0x800c587c, 31, 0, TURNED),
        (0x800c589c, 31, 0, STARES),
    ] {
        for &id in get(address, size)? {
            let frame = &mut frames[usize::from(id)];
            *frame = *frame & !clear | set;
        }
    }
    data.extend_from_slice(&frames);
    Bodies::read(&data)?;
    Ok(data)
}

const KIND: u8 = 3;
const TAIL: u8 = 4;
const TURNED: u8 = 8;
const STARES: u8 = 16;

/// What a body is made like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Neck {
    #[default]
    Short,
    /// A beast on four legs, with a second joint in the neck.
    Beast,
    /// Long, with angles of its own for the head.
    Long,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub neck: Neck,
    /// A tail that hangs and sways by itself.
    pub tail: bool,
    /// The legs are mounted the other way round.
    pub turned: bool,
    /// The head does not look at the opponent.
    pub stares: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// Beside a joint and turned with it.
    Beside(usize, [f32; 3]),
    /// On the line through two joints: so much of each.
    Between([(usize, f32); 2]),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sphere {
    pub place: Place,
    pub radius: f32,
}

pub struct Bodies(Vec<u8>);
impl Bodies {
    pub fn read(data: &[u8]) -> Result<Self> {
        ensure!(data.len() == SIZE, "invalid body table length");
        Ok(Self(data.to_vec()))
    }
    /// The spheres of a build. None: it has not this one.
    pub fn spheres(&self, build: usize) -> Option<[Option<Sphere>; SPHERES]> {
        let body = self
            .0
            .get(build.checked_mul(BODY)?..)
            .filter(|_| build < BUILDS)?;
        Some(std::array::from_fn(|i| {
            let b = &body[i * SPHERE..][..SPHERE];
            let half = |at| f32::from(i16::from_le_bytes([b[at], b[at + 1]]));
            let part =
                |at| i32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as f32 / 4096.;
            let joint = |n: u8| {
                (1..JOINTS)
                    .contains(&usize::from(n))
                    .then_some(usize::from(n))
            };
            let radius = half(10);
            let a = joint(b[8]).filter(|_| radius > 0.)?;
            let place = match b[9] {
                0 => Place::Beside(a, [0.; 3]),
                0xff => Place::Beside(a, [half(0), half(2), half(4)]),
                b => Place::Between([(a, part(0)), (joint(b)?, part(4))]),
            };
            Some(Sphere { place, radius })
        }))
    }
    /// What the body of a fighter is made like, by its number on the disc.
    pub fn frame(&self, id: usize) -> Frame {
        let b = self
            .0
            .get(SIZE - FIGHTERS..)
            .and_then(|t| t.get(id))
            .map_or(0, |b| *b);
        Frame {
            neck: match b & KIND {
                1 => Neck::Beast,
                2 => Neck::Long,
                _ => Neck::Short,
            },
            tail: b & TAIL != 0,
            turned: b & TURNED != 0,
            stares: b & STARES != 0,
        }
    }
    /// The spheres a kind of strike hits with, one bit for each.
    pub fn strike(&self, kind: u8) -> u32 {
        dword(&self.0, BUILDS * BODY + usize::from(kind) * 4).unwrap_or(0) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn spheres_are_at_their_joints_and_unknown_ones_are_left_out() -> Result<()> {
        let mut data = vec![0; SIZE];
        let mut put = |build: usize, i: usize, b: [u8; SPHERE]| {
            data[build * BODY + i * SPHERE..][..SPHERE].copy_from_slice(&b)
        };
        put(1, 0, [51, 0, 0, 0, 184, 0, 0, 0, 11, 0xff, 133, 0]);
        put(1, 2, [0x66, 6, 0, 0, 0x99, 9, 0, 0, 1, 11, 184, 0]);
        put(1, 3, [0, 16, 0, 0, 0, 0, 0, 0, 3, 0, 122, 0]);
        put(1, 20, [0, 16, 0, 0, 0, 0, 0, 0, 24, 0, 122, 0]);
        put(1, 21, [0, 16, 0, 0, 0, 0, 0, 0, 30, 0, 122, 0]);
        data[SIZE - FIGHTERS + 16] = 1 | TAIL;
        data[BUILDS * BODY + 4..][..4].copy_from_slice(&0xc000_u32.to_le_bytes());
        let t = Bodies::read(&data)?;
        let s = t.spheres(1).context("a build")?;
        assert_eq!(s[0].unwrap().place, Place::Beside(11, [51., 0., 184.]));
        assert_eq!(s[1], None);
        let Place::Between([(1, a), (11, b)]) = s[2].unwrap().place else {
            panic!("{:?}", s[2])
        };
        assert!((a + b - 1.).abs() < 0.001 && a < b);
        assert_eq!((s[3].unwrap().radius, s[21]), (122., None));
        assert_eq!(s[20].unwrap().place, Place::Beside(24, [0.; 3]));
        assert_eq!(
            t.frame(16),
            Frame {
                neck: Neck::Beast,
                tail: true,
                ..Frame::default()
            }
        );
        assert_eq!([0, 300].map(|i| t.frame(i)), [Frame::default(); 2]);
        assert_eq!(
            [0, 1, 69, 70, 255].map(|k| t.strike(k)),
            [0, 0xc000, 0, 0, 0]
        );
        assert_eq!(t.spheres(BUILDS), None);
        assert!(Bodies::read(&data[1..]).is_err());
        assert!(extract(b"PS-X EXE").is_err());
        Ok(())
    }
}
