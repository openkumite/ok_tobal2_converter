//! The music the console plays itself, note by note: the sequences of record 933 with the instruments of the common
//! sound bank, next to the menu's own effects.
use crate::{
    blocks::word,
    echo::Echo,
    media,
    sound::{Bank, Envelope, weights},
};
use anyhow::{Context, Result, bail, ensure};

/// The record with all of them, one behind the other.
pub const RECORD: usize = 933;
pub const PIECES: usize = 6;
/// Of character selection, of the question whether to go on, of the end of a game, of a winner, of the title and of
/// a loser (0x80061b40 of SLPM-86033).
pub const SELECT: usize = 0;
pub const CONTINUE: usize = 1;
pub const GAME_OVER: usize = 2;
pub const WIN: usize = 3;
pub const TITLE: usize = 4;
pub const LOSE: usize = 5;

/// Of what [`Player`] makes.
pub const RATE: u32 = 44_100;
/// What has begun before a piece goes back to its beginning sounds on behind that. So much of the beginning is
/// played a second time with it.
const TAIL: usize = 2 * RATE as usize;
/// The voices of the SPU.
const VOICES: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    /// Volume 0 lets go.
    Note {
        note: u8,
        velocity: u8,
    },
    Program(u8),
    Volume(u8),
    Pan(u8),
    Bend(u8),
}
#[derive(Clone, Copy, Debug)]
struct Event {
    /// In samples from the beginning.
    at: usize,
    channel: usize,
    what: What,
}
struct Piece {
    events: Vec<Event>,
    end: usize,
    /// From where it goes on after the end.
    again: Option<usize>,
}

fn half(data: &[u8], at: usize) -> Option<usize> {
    let b = data.get(at..at + 2)?;
    Some(usize::from(u16::from_be_bytes([b[0], b[1]])))
}
fn length(data: &[u8], at: &mut usize) -> Result<usize> {
    let mut n = 0;
    for _ in 0..4 {
        let b = *data.get(*at).context("short sequence")?;
        *at += 1;
        n = n << 7 | usize::from(b & 127);
        if b < 128 {
            return Ok(n);
        }
    }
    bail!("bad time in a sequence");
}
/// One piece of a SEP file. All but the ones with loops of their own are played once or for ever, as `forever` says.
fn read(data: &[u8], piece: usize, forever: bool) -> Result<Piece> {
    ensure!(data.starts_with(b"pQES"), "not a sequence");
    let mut from = 6;
    let (head, body) = loop {
        let head = data.get(from..from + 13).context("no such sequence")?;
        let size = half(head, 9).unwrap_or(0) << 16 | half(head, 11).unwrap_or(0);
        let body = data[from + 13..].get(..size).context("short sequence")?;
        if half(head, 0) == Some(piece) {
            break (head, body);
        }
        from += 13 + size;
    };
    let beat = half(head, 2).filter(|&n| n > 0).context("no beat")? as f64;
    let speed = |us: &[u8]| us.iter().fold(0., |n, &b| n * 256. + f64::from(b)) / 1e6;
    let mut tempo = speed(&head[4..7]);
    let (mut at, mut time, mut status) = (0, 0., 0);
    let (mut events, mut begins, mut again) = (vec![], None, None);
    loop {
        time += length(body, &mut at)? as f64 / beat * tempo * f64::from(RATE);
        ensure!(time < f64::from(RATE) * 600., "too long a sequence");
        let now = time.round() as usize;
        let byte = |i: usize| body.get(i).copied().context("short sequence");
        if byte(at)? & 128 != 0 {
            status = byte(at)?;
            at += 1;
        }
        let a = byte(at)?;
        if status == 0xff {
            match a {
                0x2f => {
                    let end = now.max(1);
                    let again = again.or(forever.then_some(0)).filter(|&n| n < end);
                    if let Some(again) = again {
                        // (behind the end comes a part of the beginning)
                        let first = events.partition_point(|e: &Event| e.at < again);
                        let more = events[first..].iter().filter(|e| e.at < again + TAIL);
                        let more: Vec<_> = more
                            .map(|e| Event {
                                at: e.at + end - again,
                                ..*e
                            })
                            .collect();
                        events.extend(more);
                    }
                    return Ok(Piece { events, end, again });
                }
                0x51 => {
                    tempo = speed(body.get(at + 1..at + 4).context("short sequence")?);
                    at += 4;
                }
                _ => bail!("unknown event in a sequence"),
            }
            continue;
        }
        let two = matches!(status >> 4, 9 | 11 | 14);
        let b = if two { byte(at + 1)? } else { 0 };
        at += 1 + usize::from(two);
        let what = match (status >> 4, a) {
            (9, _) => What::Note {
                note: a & 127,
                velocity: b & 127,
            },
            (12, _) => What::Program(a),
            (14, _) => What::Bend(b & 127),
            (11, 7) => What::Volume(b & 127),
            (11, 10) => What::Pan(b & 127),
            (11, 99) => {
                match b {
                    20 => begins = Some(now),
                    30 => again = begins,
                    _ => {}
                }
                continue;
            }
            (11, _) => continue,
            _ => bail!("unknown event in a sequence"),
        };
        events.push(Event {
            at: now,
            channel: usize::from(status & 15),
            what,
        });
    }
}

/// All pieces can be read.
pub fn check(data: &[u8]) -> Result<()> {
    for piece in 0..PIECES {
        read(data, piece, false).with_context(|| format!("piece {piece}"))?;
    }
    Ok(())
}

/// What a tone sounds with, ready to be repeated. One sample is before it and some are behind it, so that there are
/// neighbors for each.
struct Sample {
    pcm: Vec<f32>,
    /// How long what is repeated is.
    round: Option<usize>,
}
impl Sample {
    fn new(data: &[u8]) -> Self {
        let mut pcm = media::spu(data);
        let blocks = data.as_chunks::<16>().0;
        let last = (pcm.len() / 28).min(blocks.len());
        let repeats = last > 0 && blocks[last - 1][1] & 3 == 3;
        let start = blocks[..last]
            .iter()
            .rposition(|b| b[1] & 4 != 0)
            .filter(|_| repeats);
        let round = start.map(|b| pcm.len() - 28 * b);
        match round {
            Some(n) => pcm.extend_from_within(pcm.len() - n..pcm.len() - n + 4),
            None => pcm.extend([0; 4]),
        }
        let pcm = std::iter::once(0).chain(pcm).map(f32::from).collect();
        Self { pcm, round }
    }
}
struct Tone {
    sample: usize,
    notes: [u8; 2],
    /// In sixteenths of a semitone.
    center: i32,
    /// Semitones, down and up.
    bend: [u8; 2],
    volume: f32,
    pans: [u8; 2],
    rates: [u16; 2],
    echoes: bool,
}
struct Voice {
    channel: usize,
    note: u8,
    program: usize,
    tone: usize,
    /// In 4096ths of a sample.
    at: usize,
    sides: [f32; 2],
    envelope: Envelope,
}
#[derive(Clone, Copy)]
struct Channel {
    program: usize,
    volume: u8,
    pan: u8,
    bend: u8,
}

/// Plays a piece into memory, a part at a time.
pub struct Player {
    piece: Piece,
    tones: Vec<Vec<Tone>>,
    samples: Vec<Sample>,
    channels: [Channel; 16],
    voices: Vec<Voice>,
    weights: Vec<[f32; 4]>,
    next: usize,
    echo: Option<(Echo, f32)>,
    /// Interleaved stereo at [`RATE`].
    pub pcm: Vec<i16>,
}
impl Player {
    /// `echo`: how loud that is.
    pub fn new(sequences: &[u8], piece: usize, bank: &Bank, echo: f32) -> Result<Self> {
        let forever = matches!(piece, SELECT | TITLE);
        let mut samples = vec![];
        let mut known = std::collections::BTreeMap::new();
        let mut tones: Vec<Vec<Tone>> = vec![];
        for program in 0..128 {
            tones.push(vec![]);
            for (attributes, tone) in bank.tones(program) {
                let Some((id, data)) = bank.sample(tone) else {
                    continue;
                };
                let sample = *known.entry(id).or_insert_with(|| {
                    samples.push(Sample::new(data));
                    samples.len() - 1
                });
                let volume = [bank.volume(), attributes[1], tone[2]];
                tones[usize::from(program)].push(Tone {
                    sample,
                    notes: [tone[6], tone[7]],
                    center: 16 * i32::from(tone[4]) - i32::from(tone[5] >> 3),
                    bend: [tone[12], tone[13]],
                    volume: volume.iter().fold(1., |v, &x| v * f32::from(x) / 127.),
                    pans: [tone[3], attributes[4]],
                    rates: [16, 18].map(|at| word(tone, at).unwrap_or(0) as u16),
                    echoes: tone[1] & 4 != 0,
                });
            }
        }
        Ok(Self {
            piece: read(sequences, piece, forever)?,
            tones,
            samples,
            channels: [Channel {
                program: 0,
                volume: 127,
                pan: 64,
                bend: 64,
            }; 16],
            voices: vec![],
            weights: (0..256).map(|i| weights(i as f32 / 256.)).collect(),
            next: 0,
            echo: (echo > 0.).then(|| (Echo::default(), echo)),
            pcm: vec![],
        })
    }
    /// How many samples of each side there will be.
    fn whole(&self) -> usize {
        self.piece.end + TAIL
    }
    /// Where to go on after all of it.
    pub fn again(&self) -> Option<usize> {
        self.piece.again.map(|at| at + TAIL)
    }
    fn hear(&mut self, e: Event) {
        let c = &mut self.channels[e.channel];
        match e.what {
            What::Program(p) => c.program = usize::from(p & 127),
            What::Volume(v) => c.volume = v,
            What::Pan(p) => c.pan = p,
            What::Bend(b) => c.bend = b,
            What::Note { note, velocity: 0 } => {
                for v in &mut self.voices {
                    if v.channel == e.channel && v.note == note {
                        v.envelope.let_go();
                    }
                }
            }
            What::Note { note, velocity } => {
                let c = *c;
                for (i, tone) in self.tones[c.program].iter().enumerate() {
                    if !(tone.notes[0]..=tone.notes[1]).contains(&note) {
                        continue;
                    }
                    let volume = tone.volume * f32::from(velocity) * f32::from(c.volume) / 16129.;
                    let mut sides = [volume; 2];
                    for pan in tone.pans.into_iter().chain([c.pan]) {
                        crate::sound::pan(&mut sides, pan);
                    }
                    if self.voices.len() == VOICES {
                        self.voices.remove(0);
                    }
                    self.voices.push(Voice {
                        channel: e.channel,
                        note,
                        program: c.program,
                        tone: i,
                        at: 0,
                        sides: sides.map(|v| v * v),
                        envelope: Envelope::new(tone.rates[0], tone.rates[1]),
                    });
                }
            }
        }
    }
    /// Go on for so many samples. Whether all of it is there.
    pub fn play(&mut self, samples: usize) -> bool {
        let from = self.pcm.len() / 2;
        let to = (from + samples).min(self.whole());
        let mut now = from;
        while now < to {
            while let Some(&e) = self.piece.events.get(self.next).filter(|e| e.at <= now) {
                self.hear(e);
                self.next += 1;
            }
            let until = self
                .piece
                .events
                .get(self.next)
                .map_or(to, |e| e.at.min(to));
            self.mix(until - now);
            now = until;
        }
        to == self.whole()
    }
    fn mix(&mut self, samples: usize) {
        let mut out = vec![[0f32; 2]; samples];
        let mut wet = vec![[0f32; 2]; samples];
        let Self {
            tones,
            samples,
            channels,
            voices,
            weights,
            ..
        } = self;
        voices.retain_mut(|v| {
            let tone = &tones[v.program][v.tone];
            let sample = &samples[tone.sample];
            let bend = f64::from(channels[v.channel].bend) - 64.;
            let range = f64::from(tone.bend[usize::from(bend > 0.)]);
            let sixteenths = f64::from(16 * i32::from(v.note) - tone.center) + bend * range / 4.;
            let pitch = (sixteenths / 192. * std::f64::consts::LN_2).exp();
            // (the SPU's own steps)
            let pitch = (pitch * 4096.).round().min(16383.) as usize;
            let end = (sample.pcm.len() - 5) << 12;
            for (mix, wet) in out.iter_mut().zip(&mut wet) {
                if v.at >= end + 4096 {
                    // (its first samples are there once more behind the end)
                    let Some(round) = sample.round else {
                        return false;
                    };
                    while v.at >= end + 4096 {
                        v.at -= round << 12;
                    }
                }
                let level = f32::from(v.envelope.tick()) / 32767.;
                if v.envelope.silent() {
                    return false;
                }
                let near = &sample.pcm[v.at >> 12..][..4];
                let by = &weights[(v.at & 4095) >> 4];
                let s =
                    (near[0] * by[0] + near[1] * by[1] + near[2] * by[2] + near[3] * by[3]) * level;
                let sides = v.sides.map(|v| s * v);
                mix[0] += sides[0];
                mix[1] += sides[1];
                if tone.echoes {
                    wet[0] += sides[0];
                    wet[1] += sides[1];
                }
                v.at += pitch;
            }
            true
        });
        if let Some((echo, loud)) = &mut self.echo {
            for (mix, wet) in out.iter_mut().zip(wet) {
                let back = echo.step(wet.map(|v| v / 32768.));
                mix[0] += back[0] * *loud * 32768.;
                mix[1] += back[1] * *loud * 32768.;
            }
        }
        let sides = out.iter().flatten();
        self.pcm
            .extend(sides.map(|v| v.round().clamp(-32768., 32767.) as i16));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file with one piece of a quarter note, a program change and a repeated half.
    fn file() -> Vec<u8> {
        let mut body = vec![0, 0xc1, 0, 0, 0xb1, 99, 20, 0, 0x91, 60, 127];
        body.extend([0x83, 0x60, 60, 0, 0, 0xb1, 99, 30, 0, 0xff, 0x2f, 0]);
        let mut data = b"pQES\0\0".to_vec();
        for id in 0..2u8 {
            data.extend([0, id, 1, 0xe0, 7, 0xa1, 0x20, 4, 2, 0, 0, 0]);
            data.push(body.len() as u8);
            data.extend(&body);
        }
        data
    }
    /// A bank with one tone and a sample of three blocks, whose last two are repeated.
    fn bank() -> (Vec<u8>, Vec<u8>) {
        let mut header = vec![0; 32 + 128 * 16 + 512 + 512];
        header[..4].copy_from_slice(b"pBAV");
        (header[18], header[22], header[24]) = (1, 1, 127);
        header[32..37].copy_from_slice(&[1, 127, 0, 0, 64]);
        let tone = 32 + 128 * 16;
        header[tone..tone + 8].copy_from_slice(&[0, 0, 127, 64, 60, 0, 48, 72]);
        header[tone + 16..tone + 24].copy_from_slice(&[0xff, 0x80, 0xc0, 0x5f, 0, 0, 1, 0]);
        header[tone + 512 + 2] = 6;
        let mut body = vec![0x11; 48];
        for (block, flags) in body.as_chunks_mut::<16>().0.iter_mut().zip([0, 4, 3]) {
            (block[0], block[1]) = (0, flags);
        }
        (header, body)
    }

    #[test]
    fn a_piece_is_played_and_repeated() -> Result<()> {
        let (header, body) = bank();
        let bank = Bank::read(&header, &body)?;
        let mut p = Player::new(&file(), 1, &bank, 0.)?;
        while !p.play(1000) {}
        let half = RATE as usize / 2;
        assert_eq!(p.pcm.len(), 2 * (half + TAIL));
        assert_eq!(p.again(), Some(TAIL));
        // The note goes on for as long as the key is held, though its sample is over after 84.
        let (l, r) = (p.pcm[2 * (half - 100)], p.pcm[2 * (half - 100) + 1]);
        assert!((3900..=4200).contains(&l) && l == r, "{l} {r}");
        // It is played again at the end, and then only fades.
        assert!(p.pcm[2 * (half + 500)] > 3900);
        assert!(p.pcm[p.pcm.len() - 1] < 50);
        assert!(Player::new(&file(), 2, &bank, 0.).is_err() && check(&file()).is_err());
        let data = file();
        for n in 0..data.len() {
            let _ = Player::new(&data[..n], 1, &bank, 0.);
        }
        Ok(())
    }

    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT"]
    fn all_pieces_of_the_disc_can_be_played() -> Result<()> {
        let root = std::env::var_os("OK_TOBAL2_EXPORT").context("OK_TOBAL2_EXPORT")?;
        let raw =
            |id: usize| std::fs::read(std::path::Path::new(&root).join(format!("raw/{id:04}.bin")));
        let [header, body] = crate::sound::Source::Common.records().map(raw);
        let (header, body, data) = (header?, body?, raw(RECORD)?);
        let bank = Bank::read(&header, &body)?;
        let mut long = vec![];
        for piece in 0..PIECES {
            let mut p = Player::new(&data, piece, &bank, 0.)?;
            let begin = std::time::Instant::now();
            while !p.play(22_050) {}
            let took = begin.elapsed().as_secs_f32();
            let peak = p.pcm.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0);
            let clipped = p.pcm.iter().filter(|v| v.unsigned_abs() >= 32767).count();
            let seconds = p.pcm.len() as f32 / 2. / RATE as f32;
            println!(
                "{piece}: {seconds:.2} s, peak {peak}, clipped {clipped}, again {:?}, {took:.2} s",
                p.again()
            );
            assert!(peak > 3000 && clipped * 100 < p.pcm.len(), "piece {piece}");
            long.push((seconds * 10.).round());
            if let Some(to) = std::env::var_os("SCORES") {
                let mono: Vec<i16> = p
                    .pcm
                    .chunks(2)
                    .map(|v| ((i32::from(v[0]) + i32::from(v[1])) / 2) as i16)
                    .collect();
                std::fs::write(
                    std::path::Path::new(&to).join(format!("{piece}.wav")),
                    media::wav(&mono, RATE),
                )?;
            }
        }
        assert_eq!(long, [404., 126., 51., 70., 308., 91.]);
        Ok(())
    }
}
