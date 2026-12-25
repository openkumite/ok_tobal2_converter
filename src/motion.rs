//! Third block in SLPM-86033 archive groups 2, 6 and 7. Offsets index
//! individual clips. The last clip ends at the end of the block, possibly
//! with one zero halfword of disc alignment. Do not treat the first clip's
//! header as a sentinel offset.
use anyhow::{Context, Result, ensure};

fn word(bytes: &[u8], offset: usize) -> Result<usize> {
    let raw = bytes
        .get(offset..offset + 4)
        .context("short motion directory")?;
    Ok(u32::from_le_bytes(raw.try_into()?) as usize)
}

/// Borrow a bank without expanding all the poses or allocating per frame.
pub struct Bank<'a> {
    data: &'a [u8],
    count: usize,
}
impl<'a> Bank<'a> {
    pub fn read(data: &'a [u8]) -> Result<Self> {
        let count = word(data, 0)?;
        // Records 704–706 are four-byte, zero-count banks.
        if count == 0 && data.len() == 4 {
            return Ok(Self { data, count });
        }
        ensure!((1..=65535).contains(&count), "invalid motion count");
        let first = 4 + 4 * count;
        ensure!(
            first <= data.len() && word(data, 4)? == first,
            "wrong motion directory size"
        );
        let mut end = data.len();
        for i in (0..count).rev() {
            let start = word(data, 4 + 4 * i)?;
            ensure!(
                start.is_multiple_of(2) && start < end,
                "motion {i} outside bank or out of order"
            );
            end = start;
        }
        Ok(Self { data, count })
    }
    pub fn count(&self) -> usize {
        self.count
    }
    pub fn clip(&self, index: usize) -> Result<Clip<'a>> {
        ensure!(index < self.count, "motion index out of range");
        let start = word(self.data, 4 + index * 4)?;
        let last = index + 1 == self.count;
        let end = if last {
            self.data.len()
        } else {
            word(self.data, 8 + index * 4)?
        };
        Clip::read(&self.data[start..end], last).with_context(|| format!("motion {index}"))
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Track<'a> {
    /// Preserve the disc's three-bit channel mode. Modes 0..3 have implicit
    /// values, 4 has a single value and 5..7 contain timed keys.
    mode: u8,
    times: &'a [u8],
    values: &'a [u8],
    end: u8,
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub struct Key {
    pub tick: u8,
    pub value: i16,
    /// Only mode 7 stores a second signed coefficient at each key.
    pub coefficient: Option<i16>,
}
impl Track<'_> {
    pub fn mode(&self) -> u8 {
        self.mode
    }
    pub fn key_count(&self) -> usize {
        match self.mode {
            0..=3 => 0,
            4 => 1,
            _ => self.times.len() + 2,
        }
    }
    pub fn key(&self, index: usize) -> Option<Key> {
        if index >= self.key_count() {
            return None;
        }
        let tick = if index == 0 {
            0
        } else {
            self.times.get(index - 1).copied().unwrap_or(self.end)
        };
        let width = if self.mode == 7 { 4 } else { 2 };
        let at = index * width;
        let signed = |i: usize| i16::from_le_bytes([self.values[i], self.values[i + 1]]);
        Some(Key {
            tick,
            value: signed(at),
            coefficient: (self.mode == 7).then(|| signed(at + 2)),
        })
    }
}

#[derive(Debug)]
pub struct Clip<'a> {
    /// Inclusive, zero-based final tick. The header stores the number of frames.
    pub end_tick: u8,
    pub flags: u8,
    pub tracks: Vec<Track<'a>>,
    /// Uninterpreted auxiliary words. Their ordering is part of the format.
    pub extra: &'a [u8],
}
fn take<'a>(stream: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (head, rest) = stream
        .split_at_checked(n)
        .context("truncated motion stream")?;
    *stream = rest;
    Ok(head)
}
/// The channels a stream describes: the three bits of each, how many keys it has, when they are, and their values.
pub(crate) fn channels<'a>(
    modes: &[u8],
    n: usize,
    end: u8,
    counts: &mut &'a [u8],
    times: &mut &'a [u8],
    values: &mut &'a [u8],
) -> Result<Vec<Track<'a>>> {
    let mut tracks = Vec::with_capacity(n);
    for i in 0..n {
        let bit = i * 3;
        let pair =
            u16::from_le_bytes([modes[bit / 8], modes.get(bit / 8 + 1).copied().unwrap_or(0)]);
        let mode = ((pair >> (bit % 8)) & 7) as u8;
        let ticks = if mode >= 5 {
            let count = take(counts, 1)?[0];
            take(times, count as usize)?
        } else {
            &[][..]
        };
        ensure!(
            ticks.first() != Some(&0)
                && ticks.last().is_none_or(|&t| t < end)
                && ticks.windows(2).all(|w| w[0] < w[1]),
            "nonmonotonic times in channel {i}"
        );
        let mut track = Track {
            mode,
            times: ticks,
            values: &[],
            end,
        };
        let width = if mode == 7 { 4 } else { 2 };
        track.values = take(values, width * track.key_count())?;
        tracks.push(track);
    }
    Ok(tracks)
}
impl<'a> Clip<'a> {
    fn read(bytes: &'a [u8], last: bool) -> Result<Self> {
        let &[frame_count, counts_end, lo, hi, flags, ..] = bytes else {
            anyhow::bail!("short clip header")
        };
        let end_tick = frame_count.checked_sub(1).context("zero length motion")?;
        let values_start = u16::from_le_bytes([lo, hi]) as usize;
        let counts_end = counts_end as usize;
        // SLPM-86033 reads 63 base components, optional triplets and
        // optionally four more channels. The last descriptor byte contains
        // padding, so counting complete groups of three bits overstates n.
        let extra_triplets = match flags & 15 {
            n @ 0..=2 => n as usize,
            _ => anyhow::bail!("unknown motion extension"),
        };
        let extended = flags & 16 != 0;
        let descriptor_bytes = 24 + extra_triplets + if extended { 2 } else { 0 };
        let n = 63 + 3 * extra_triplets + if extended { 4 } else { 0 };
        let mut stream = bytes;
        take(&mut stream, 5)?;
        let modes = take(&mut stream, descriptor_bytes)?;
        ensure!(
            5 + descriptor_bytes <= counts_end
                && counts_end <= values_start
                && values_start.is_multiple_of(2),
            "invalid motion streams"
        );
        let mut counts = take(&mut stream, counts_end - 5 - descriptor_bytes)?;
        let mut times = take(&mut stream, values_start - counts_end)?;
        let tracks = channels(modes, n, end_tick, &mut counts, &mut times, &mut stream)?;
        ensure!(times.len() <= 1, "unused keyframe times");
        let mut extra_words = ((flags >> 5) & 3).count_ones() as usize;
        if flags & 0x80 != 0 {
            extra_words += take(&mut counts, 1)?[0] as usize;
        }
        let extra = take(&mut stream, 2 * extra_words)?;
        ensure!(
            counts.is_empty() && (stream.is_empty() || (last && stream == [0, 0])),
            "unconsumed motion data"
        );
        Ok(Self {
            end_tick,
            flags,
            tracks,
            extra,
        })
    }
}

pub const MAX_CHANNELS: usize = 73;

/// Evaluate the pose for a game tick. No allocation or dependency on the
/// previous pose, so forward playback, seeking and replay agree.
pub fn sample<'a>(clip: &Clip<'_>, tick: u8, dst: &'a mut [i16]) -> Result<&'a [i16]> {
    ensure!(tick <= clip.end_tick, "tick outside motion");
    let dst = dst
        .get_mut(..clip.tracks.len())
        .context("short pose buffer")?;
    for (out, track) in dst.iter_mut().zip(&clip.tracks) {
        *out = channel(track, tick)?;
    }
    Ok(dst)
}

pub(crate) fn channel(track: &Track<'_>, tick: u8) -> Result<i16> {
    // The implicit values come from the motion constant table.
    if let Some(&v) = [0, 1024, -1024, 2048].get(track.mode() as usize) {
        return Ok(v);
    }
    let mut a = track.key(0).context("missing first key")?;
    if tick == 0 || track.mode() == 4 {
        return Ok(a.value);
    }
    for i in 1..track.key_count() {
        let b = track.key(i).context("missing motion key")?;
        // Only the explicitly timed inner keys bypass interpolation. At
        // the endpoint a long arc can differ from its stored key by one unit.
        if tick == b.tick && i + 1 < track.key_count() {
            return Ok(b.value);
        }
        if tick <= b.tick {
            return between(track.mode(), a, b, tick);
        }
        a = b;
    }
    anyhow::bail!("missing final key")
}

// The PS1 evaluator reduces precision before multiplying long spans, and
// truncates divisions towards zero. A floating-point spline differs even
// on short clips. Keep the tangent contribution separately rounded.
fn between(mode: u8, a: Key, b: Key, tick: u8) -> Result<i16> {
    let span = i32::from(b.tick) - i32::from(a.tick);
    let t = i32::from(tick) - i32::from(a.tick);
    let start = i32::from(a.value);
    let delta = start - i32::from(b.value);
    if mode == 5 {
        return Ok((start - delta * t / span) as i16);
    }
    let shift = (span >> 6) + (t >> 6);
    let scale = if mode == 7 { delta.abs() >> 12 } else { 0 };
    let numerator = (t * t * (2 * t - 3 * span)) >> shift;
    let denominator = (span * span * span) >> (shift + scale);
    ensure!(denominator != 0, "invalid motion scale");
    let curve = numerator.wrapping_mul(delta >> scale) / denominator;
    let tangent = if mode == 7 {
        let m = i32::from(a.coefficient.context("missing initial tangent")?);
        let n = i32::from(b.coefficient.context("missing final tangent")?);
        let v = (t * (m + n) - span * m).wrapping_mul(t) >> shift;
        v.wrapping_mul(t - span) / ((span * span) >> shift)
    } else {
        0
    };
    Ok(start.wrapping_add(curve).wrapping_add(tangent) as i16)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn bank() -> Vec<u8> {
        // One static channel followed by a two-word channel with an
        // intermediate key. Intentional unaligned count and time sections.
        let mut b = vec![1, 0, 0, 0, 8, 0, 0, 0, 10, 30, 32, 0, 0, 4 | (7 << 3)];
        b.resize(8 + 29, 0);
        b[8 + 28] = 0xe0; // reserved bits, not a mode-7 channel
        b.extend([1, 4, 0]);
        for word in [17i16, -25, 3, 71, 0, 109, -1] {
            b.extend(word.to_le_bytes());
        }
        b
    }
    #[test]
    fn unpack_constant_and_paired_keys() -> Result<()> {
        let data = bank();
        let group = Bank::read(&data)?;
        assert_eq!(group.count(), 1);
        assert!(group.clip(1).is_err());
        let clip = group.clip(0)?;
        assert_eq!(clip.end_tick, 9);
        assert_eq!(clip.tracks.len(), 63);
        assert_eq!(clip.tracks[0].key_count(), 1);
        assert_eq!(
            clip.tracks[0].key(0),
            Some(Key {
                tick: 0,
                value: 17,
                coefficient: None
            })
        );
        let track = clip.tracks[1];
        assert_eq!(
            track.key(0),
            Some(Key {
                tick: 0,
                value: -25,
                coefficient: Some(3)
            })
        );
        assert_eq!(
            track.key(1),
            Some(Key {
                tick: 4,
                value: 71,
                coefficient: Some(0)
            })
        );
        assert_eq!(
            track.key(2),
            Some(Key {
                tick: 9,
                value: 109,
                coefficient: Some(-1)
            })
        );
        assert_eq!(track.key(3), None);
        assert!(clip.tracks[2].key(0).is_none());
        Ok(())
    }
    #[test]
    fn bad_directory_bad_time_and_truncation_are_errors() {
        let data = bank();
        let check = |b: &[u8]| Bank::read(b).and_then(|g| g.clip(0)).is_err();
        for stop in 0..data.len() {
            assert!(check(&data[..stop]), "{stop}");
        }
        for (index, x) in [
            (0, 0),
            (4, 12),
            (12, 3),
            (9, 28),
            (10, 31),
            (8 + 30, 0),
            (8 + 30, 9),
            (8 + 30, 10),
            (8 + 29, 200),
        ] {
            let mut broken = data.clone();
            broken[index] = x;
            assert!(check(&broken), "accepted byte {index} = {x}");
        }
    }
    #[test]
    fn empty_bank_has_no_directory_or_clips() -> Result<()> {
        let bank = Bank::read(&[0; 4])?;
        assert_eq!(bank.count(), 0);
        assert!(bank.clip(0).is_err());
        assert!(Bank::read(&[0; 8]).is_err());
        Ok(())
    }
    #[test]
    fn extended_layout_and_trailing_words() -> Result<()> {
        let mut b = vec![1, 0, 0, 0, 8, 0, 0, 0, 20, 33, 34, 0, 0xb1];
        b.resize(8 + 32, 0);
        b.extend([1, 0, 0, 2, 3, 4]);
        let clip = Bank::read(&b)?.clip(0)?;
        assert_eq!(clip.tracks.len(), 70);
        assert_eq!(clip.extra, [0, 2, 3, 4]);
        Ok(())
    }
    #[test]
    fn signed_curves_and_linear_segments_round_per_term() -> Result<()> {
        let a = Key {
            tick: 2,
            value: 100,
            coefficient: Some(-4),
        };
        let b = Key {
            tick: 10,
            value: 50,
            coefficient: Some(8),
        };
        assert_eq!(between(5, a, b, 4)?, 88);
        assert_eq!(between(6, a, b, 4)?, 93);
        assert_eq!(between(7, a, b, 4)?, 86);
        assert_eq!(between(7, a, b, 6)?, 63);
        Ok(())
    }
    #[test]
    fn last_tick_uses_fixed_point_curve_rounding() -> Result<()> {
        let mut data = vec![1, 0, 0, 0, 8, 0, 0, 0, 21, 30, 30, 0, 0, 7];
        data.resize(38, 0);
        for word in [-1000i16, 0, 3101, 0] {
            data.extend(word.to_le_bytes());
        }
        let clip = Bank::read(&data)?.clip(0)?;
        assert_eq!(channel(&clip.tracks[0], 20)?, 3102);
        Ok(())
    }
    #[test]
    fn implicit_channels_keep_their_sign_and_ignore_padding() -> Result<()> {
        let mut bytes = vec![1, 0, 0, 0, 8, 0, 0, 0, 60, 29, 30, 0, 0, 0x88, 6];
        bytes.resize(38, 0);
        let clip = Bank::read(&bytes)?.clip(0)?;
        let mut dst = [-1; MAX_CHANNELS];
        let pose = sample(&clip, 18, &mut dst)?;
        assert_eq!(pose.len(), 63);
        assert_eq!(pose[..4], [0, 1024, -1024, 2048]);
        assert!(sample(&clip, 59, &mut dst).is_ok());
        assert!(sample(&clip, 60, &mut dst).is_err());
        assert!(sample(&clip, 1, &mut dst[..12]).is_err());
        Ok(())
    }
}
