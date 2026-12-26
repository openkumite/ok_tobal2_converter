//! The faces of the winners, who move their lips to what they say: all vertices of the head, 30 times a second.
use crate::{blocks::dword, geometry::Talk};
use anyhow::{Context, Result, ensure};
use miniz_oxide::{deflate::compress_to_vec, inflate::decompress_to_vec_with_limit};

/// How many ticks one frame is seen.
pub const TICKS: usize = 2;
/// The bytes of a frame on the disc, five sectors.
const FRAME: usize = 10240;
const LEVEL: u8 = 9;
/// More than any has once unpacked.
const LIMIT: usize = 8 * 1024 * 1024;

/// Which record has the face of a fighter in one of two costumes, for one of the four poses of a winner (0x800d1010 of
/// SLPM-86033). Only the ten talk so.
pub fn record(slot: usize, costume: usize, pose: usize) -> Option<usize> {
    const FIRST: [usize; 10] = [512, 520, 536, 528, 544, 552, 560, 592, 576, 584];
    let first = FIRST.get(crate::roster::disc_id(slot))?;
    (costume < 2 && pose < 4).then_some(first + costume * 4 + pose)
}
pub fn file(record: usize) -> String {
    format!("faces/{record:04}.bin")
}
/// The files it may be in: that of the second costume is left out where it is the same as that of the first.
pub fn files(record: usize) -> impl Iterator<Item = String> {
    let first = (record % 8 >= 4).then(|| file(record - 4));
    std::iter::once(file(record)).chain(first)
}

/// All records with a face.
pub(crate) fn records() -> impl Iterator<Item = usize> {
    (512..568).chain(576..600)
}

/// A face as it is kept: how many words a frame has, and then each frame as what it changes in the one before.
pub(crate) fn pack(data: &[u8]) -> Result<Vec<u8>> {
    ensure!(
        !data.is_empty() && data.len().is_multiple_of(FRAME),
        "a face without frames"
    );
    let frames = data.chunks(FRAME).map(|f| {
        // (a frame with something else in its first word would not be shown)
        ensure!(dword(f, 0) == Some(0), "an unknown face");
        Ok(f[4..].as_chunks::<4>().0)
    });
    let frames = frames.collect::<Result<Vec<_>>>()?;
    let used = |f: &&[[u8; 4]]| f.iter().rposition(|w| *w != [0; 4]).map_or(0, |i| i + 1);
    let words = frames.iter().map(used).max().unwrap_or(0);
    let mut last = vec![[0; 4]; words];
    let mut all = Vec::with_capacity(frames.len() * words * 4);
    for frame in frames {
        for (old, new) in last.iter_mut().zip(frame) {
            all.extend((0..4).map(|i| old[i] ^ new[i]));
            *old = *new;
        }
    }
    let mut out = (words as u32).to_le_bytes().to_vec();
    out.extend(compress_to_vec(&all, LEVEL));
    Ok(out)
}

/// The face of one who has won.
pub struct Film {
    words: usize,
    all: Vec<[u8; 4]>,
}
impl Film {
    pub fn read(data: &[u8]) -> Result<Self> {
        let words = dword(data, 0).context("short face")?;
        let all = decompress_to_vec_with_limit(&data[4..], LIMIT)
            .ok()
            .context("broken face")?;
        ensure!(
            (1..FRAME / 4).contains(&words)
                && !all.is_empty()
                && all.len().is_multiple_of(words * 4),
            "a face without frames"
        );
        let mut all = all.as_chunks::<4>().0.to_vec();
        for i in words..all.len() {
            let old = all[i - words];
            all[i]
                .iter_mut()
                .zip(old)
                .for_each(|(new, old)| *new ^= old);
        }
        Ok(Self { words, all })
    }
    pub fn len(&self) -> usize {
        self.all.len() / self.words
    }
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
    /// Whether it is one of this head.
    pub fn fits(&self, head: &Talk) -> bool {
        // (the last normals of one are missing)
        (head.points.len()..=head.points.len() + head.normals.len()).contains(&self.words)
    }
    /// Where the vertices of the head are in a frame, and their normals. The last frame stays.
    pub fn frame(
        &self,
        i: usize,
        head: &Talk,
    ) -> (
        impl Iterator<Item = [i32; 3]> + '_,
        impl Iterator<Item = [i32; 3]> + '_,
    ) {
        let at = i.min(self.len() - 1) * self.words;
        let (points, normals) =
            self.all[at..at + self.words].split_at(head.points.len().min(self.words));
        // (11 bits for y, 10 for x and 11 for z: 0x80052be8 and 0x80052c30)
        let split = |w: &[u8; 4]| {
            let w = i32::from_le_bytes(*w);
            [w << 11 >> 22, w << 21 >> 21, w >> 21]
        };
        let by = |[x, y, z]: [i32; 3]| [x * 8, y * 4, z * 4];
        (points.iter().map(split), normals.iter().map(split).map(by))
    }
}

/// Where a vertex is that is there in the mesh. Two at the back of one head do not fit in the 10 bits they have for x.
pub fn whole(p: [i32; 3], mesh: [i32; 3]) -> [i32; 3] {
    let turns = (p[0] - mesh[0] + 512).div_euclid(1024);
    [p[0] - turns * 1024, p[1], p[2]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_packed_comes_back() {
        let mut data = vec![0; 3 * FRAME];
        let word = |x: i32, y: i32, z: i32| (z << 21 | (x & 1023) << 11 | y & 2047).to_le_bytes();
        for f in 0..3 {
            let at = f * FRAME + 4;
            data[at..at + 4].copy_from_slice(&word(-512, 1023, f as i32 - 1));
            data[at + 4..at + 8].copy_from_slice(&word(511, -1024, 5));
        }
        let film = Film::read(&pack(&data).unwrap()).unwrap();
        assert_eq!((film.len(), film.is_empty()), (3, false));
        let head = Talk {
            points: 7..8,
            normals: 0..1,
        };
        assert!(
            film.fits(&head)
                && !film.fits(&Talk {
                    points: 0..3,
                    normals: 0..1
                })
        );
        for (i, z) in [(0, -1), (1, 0), (2, 1), (9, 1)] {
            let (points, normals) = film.frame(i, &head);
            assert_eq!(points.collect::<Vec<_>>(), [[-512, 1023, z]]);
            assert_eq!(normals.collect::<Vec<_>>(), [[4088, -4096, 20]]);
        }
        assert_eq!(whole([489, 52, -133], [-535, 52, -133]), [-535, 52, -133]);
        assert_eq!(whole([-500, 1, 2], [400, 0, 0]), [524, 1, 2]);
        assert_eq!(whole([300, 1, 2], [-100, 0, 0]), [300, 1, 2]);
        assert!(pack(&data[1..]).is_err() && pack(&[]).is_err());
        assert!(Film::read(&[1, 0, 0, 0, 9]).is_err() && Film::read(&[]).is_err());
    }

    #[test]
    #[ignore = "requires OK_TOBAL2_EXPORT"]
    fn faces_begin_as_the_mesh_and_last_as_long_as_the_voice() {
        use crate::{
            geometry::{Geometry, talk},
            roster, sound,
        };
        let root = std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").unwrap());
        let read = |name: String| std::fs::read(root.join(name)).unwrap();
        let mut size = 0;
        for slot in 0..10 {
            for (costume, model) in roster::STARTERS[slot].models.into_iter().enumerate() {
                let model = read(format!(
                    "parts/{:04}_000.bin",
                    roster::finer(model).unwrap()
                ));
                let (_, mesh) = Geometry::fighter(&model).unwrap();
                let head = talk(&model).unwrap();
                for (pose, voice) in sound::boasts(slot).unwrap().into_iter().enumerate() {
                    let id = record(slot, costume, pose).unwrap();
                    let packed = pack(&read(format!("raw/{id:04}.bin"))).unwrap();
                    size += packed.len();
                    let film = Film::read(&packed).unwrap();
                    assert!(film.fits(&head), "{id}");
                    let far = |i: usize| {
                        let far = |a: [i32; 3], b| {
                            (0..3).map(|k| (whole(a, b)[k] - b[k]).abs()).max().unwrap()
                        };
                        film.frame(i, &head)
                            .0
                            .zip(&mesh.vertices[head.points.clone()])
                            .map(|(a, b)| far(a, b.position))
                            .max()
                            .unwrap()
                    };
                    assert!(far(0) <= 12, "{id}: {}", far(0));
                    let most = (0..film.len()).map(far).max().unwrap();
                    assert!((1..150).contains(&most), "{id}: {most}");
                    let voice = sound::boast(&read(format!("raw/{voice:04}.bin")), 6000)
                        .unwrap()
                        .len() as f32
                        / 12000.;
                    let long = film.len() as f32 / 30.;
                    assert!((long - voice).abs() < 0.25, "{id}: {long} {voice}");
                }
            }
        }
        assert!(size < 10_000_000, "{size}");
        println!("faces: {size} bytes");
    }
}
