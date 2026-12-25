//! CD-XA ADPCM as the packs store it: the 18 sound groups of every sector of one stereo channel, without the
//! sector headers. It is the disc's own data, so nothing is lost and a song takes 43 KB a second.
use crate::blocks::word;

pub const RATE: u32 = 37_800;
/// The sound groups of a sector.
pub const SECTOR: usize = 18 * 128;
/// Frames in a stereo sector.
pub const FRAMES: usize = 18 * 4 * 28;
const FILTER: [(i32, i32); 4] = [(0, 0), (60, 0), (115, -52), (98, -55)];

/// What the predictor keeps from one sector to the next.
#[derive(Clone, Copy, Debug, Default)]
pub struct Decoder([[i32; 2]; 2]);

impl Decoder {
    /// Add interleaved stereo. A cut off sound group at the end is left out.
    pub fn read(&mut self, groups: &[u8], out: &mut Vec<i16>) {
        for group in groups.as_chunks::<128>().0 {
            for pair in 0..4 {
                let start = out.len();
                out.resize(start + 2 * 28, 0);
                for side in 0..2 {
                    let unit = 2 * pair + side;
                    let p = group[4 + unit];
                    let range = if p & 15 > 12 { 9 } else { p & 15 };
                    let (a, b) = FILTER[usize::from(p >> 4 & 3)];
                    let last = &mut self.0[side];
                    for j in 0..28 {
                        let nibble = group[16 + 4 * j + pair] >> (4 * side) & 15;
                        let step = ((i32::from(nibble) << 28) >> 16) >> range;
                        let v =
                            (step + ((last[0] * a + last[1] * b + 32) >> 6)).clamp(-32768, 32767);
                        *last = [v, last[0]];
                        out[start + 2 * j + side] = v as i16;
                    }
                }
            }
        }
    }
}

/// The sound groups of a raw 2352-byte sector: `None` if it is no XA audio in 4-bit stereo at 37.8 kHz.
pub fn groups(sector: &[u8]) -> Option<&[u8]> {
    let audio = sector.get(18)? & 4 != 0 && sector.get(19)? & 0x3f == 1;
    // (both copies of the subheader)
    (audio && word(sector, 16) == word(sector, 20)).then_some(())?;
    sector.get(24..24 + SECTOR)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channels_do_not_share_their_predictors() {
        let mut group = [0; 128];
        // Left: filter 1 at range 12. Right: no filter at range 0.
        (group[4], group[5]) = (0x1c, 0);
        group[16] = 0x17;
        let mut out = vec![];
        let mut decoder = Decoder::default();
        decoder.read(&group, &mut out);
        assert_eq!(out.len(), 4 * 28 * 2);
        // (7 at range 12, then 60/64 of what was before)
        assert_eq!(out[..6], [7, 4096, 7, 0, 7, 0]);
        out.clear();
        decoder.read(&group[..127], &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn only_stereo_audio_sectors_are_taken() {
        let mut s = vec![0; 2352];
        assert!(groups(&s).is_none());
        for at in [16, 20] {
            s[at..at + 4].copy_from_slice(&[1, 2, 0x64, 1]);
        }
        assert_eq!(groups(&s).map(<[u8]>::len), Some(SECTOR));
        s[19] = 5;
        assert!(groups(&s).is_none());
        assert!(groups(&s[..19]).is_none());
    }

    #[cfg(feature = "cli")]
    #[test]
    #[ignore = "needs OK_TOBAL2_CUE"]
    fn a_song_decodes_as_the_shared_reader_does() -> anyhow::Result<()> {
        use anyhow::Context;
        use ok_converter_common::{
            disc::{Disc, Iso},
            psx,
        };
        let cue = std::env::var_os("OK_TOBAL2_CUE").context("cue")?;
        let disc = Disc::open_path(std::path::Path::new(&cue))?;
        let mut iso = Iso::open(disc.data()?)?;
        let (lba, _) = iso.find("BGM002.XA").context("song")?;
        let raw = iso.raw(lba.into(), 1600)?;
        let sectors: Vec<_> = raw
            .as_chunks::<2352>()
            .0
            .iter()
            .skip(5)
            .step_by(8)
            .collect();
        let theirs = psx::decode_xa(&sectors.iter().map(|s| s.to_vec()).collect::<Vec<_>>())?;
        let (mut ours, mut decoder) = (vec![], Decoder::default());
        for s in sectors {
            decoder.read(groups(s).context("sector")?, &mut ours);
        }
        assert_eq!((theirs.rate, theirs.channels), (RATE, 2));
        assert_eq!(ours.len(), 200 * 2 * FRAMES);
        assert!(ours == theirs.samples && ours.iter().any(|&v| v != 0));
        Ok(())
    }
}
