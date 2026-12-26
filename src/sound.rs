//! What the game plays and when: the tables of the SLPM-86033 executable and the sound banks of the archive.
//!
//! An effect names a bank, a program and a note. Move scripts, contacts, menus and the announcer all play effects by
//! their number. A bank is a VAB: its header (VH) and its SPU ADPCM body (VB) are two records of the archive.
use crate::{
    blocks::{dword, word},
    media,
    replay::ARENAS,
};
use anyhow::{Context, Result, ensure};

pub const FILE: &str = "sound/tables.bin";
pub const EFFECTS: usize = 440;
pub const EVENTS: usize = 27;
pub const SONGS: usize = 24;
const STRIKES: usize = 26;
const VOICES: usize = 8;
const VOICE_BANKS: usize = 48;
const STEPS: usize = 127;
const FIGHTERS: usize = crate::roster::PLAYABLE + 1;
const LOW: usize = 128;
const HIGH: usize = 63;
const HALLS: usize = 54;
/// The maps behind the arenas are those of the Quest.
pub const ROOMS: usize = 28;

// Address and size of every table, in the order they are stored.
const TABLES: [(usize, usize); 12] = [
    (0x800c_c138, EFFECTS * 6),
    (0x800c_bfbc, EVENTS * 12),
    (0x800c_99d4, STRIKES * 4),
    (0x800c_aebc, VOICES * VOICE_BANKS * 2),
    (0x800c_b1f0, STEPS * 16),
    (0x800c_595f, LOW),
    (0x800c_5990, HIGH),
    (0x800d_fbe8, ARENAS.len() * 4),
    (0x800d_fa68, SONGS * 16),
    (0x800d_f9f0, 3 * 40),
    (0x800d_3e74, FIGHTERS * 4),
    (0x800c_b9e0, HALLS * 12),
];
const fn start(table: usize) -> usize {
    let mut at = 0;
    let mut i = 0;
    while i < table {
        at += TABLES[i].1;
        i += 1;
    }
    at
}
const SIZE: usize = start(TABLES.len());

/// The tables of the executable, in one block.
pub fn tables(exe: &[u8]) -> Result<Vec<u8>> {
    let base = dword(exe, 0x18)
        .and_then(|n| n.checked_sub(2048))
        .context("bad EXE load address")?;
    let mut all = Vec::with_capacity(SIZE);
    for (address, n) in TABLES {
        let from = address.checked_sub(base).context("bad sound table base")?;
        all.extend_from_slice(exe.get(from..from + n).context("short sound table")?);
    }
    let read = Tables::read(&all)?;
    ensure!(
        read.effect(30).is_some()
            && read.song(0).is_some()
            && (0..crate::roster::PLAYABLE).all(|slot| read.voice_of(slot).is_some()),
        "unrecognized sound tables"
    );
    Ok(all)
}

/// Which bank an effect is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// Impacts, swings, steps, the menu and the announcer.
    Common,
    /// A fighter's own voice.
    Voice(u8),
}
impl Source {
    /// The records with its VH and VB.
    pub fn records(self) -> [usize; 2] {
        match self {
            Self::Common => [1109, 1110],
            // The voices of the monsters have their two records the other way round.
            Self::Voice(n @ 0..=14) => [1177 + 2 * usize::from(n), 1178 + 2 * usize::from(n)],
            Self::Voice(n) => [1178 + 2 * usize::from(n), 1177 + 2 * usize::from(n)],
        }
    }
}
/// Every bank an effect can name.
pub fn sources() -> impl Iterator<Item = Source> {
    std::iter::once(Source::Common).chain((0..43).map(Source::Voice))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Effect {
    pub source: Source,
    pub program: u8,
    pub note: u8,
}
/// Where a song is on the disc: every eighth sector of its file, until its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Song {
    pub file: usize,
    pub channel: usize,
    /// In sectors of the file.
    pub end: usize,
}

/// A sound of a move script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Effect(u16),
    /// [`Tables::event`]
    Event(u8),
    /// [`Tables::voice`]
    Voice(u8),
    /// An effect that goes on until [`Cue::Hush`], or until the one who makes it is struck or thrown.
    Cry(u16),
    Hush,
}

#[derive(Clone, Copy)]
pub struct Tables<'a>(&'a [u8]);
impl<'a> Tables<'a> {
    pub fn read(data: &'a [u8]) -> Result<Self> {
        ensure!(data.len() == SIZE, "wrong sound table size");
        Ok(Self(data))
    }
    fn half(&self, table: usize, at: usize) -> i16 {
        word(self.0, start(table) + at).map_or(-1, |v| v as i16)
    }
    fn int(&self, table: usize, at: usize) -> i32 {
        dword(self.0, start(table) + at).map_or(-1, |v| v as i32)
    }
    /// None: this number is silent, or only an arena has it.
    pub fn effect(&self, id: u16) -> Option<Effect> {
        let at = usize::from(id);
        (at < EFFECTS).then_some(())?;
        let [bank, program, note] = [0, 2, 4].map(|i| self.half(0, 6 * at + i));
        let source = match bank {
            0 => Source::Common,
            0x100..0x12b => Source::Voice(bank as u8),
            _ => return None,
        };
        Some(Effect {
            source,
            program: u8::try_from(program).ok()?,
            note: u8::try_from(note).ok()?,
        })
    }
    /// The effect of a named event: 2 a landing, 4 to 20 the contacts. `build`: 2 for the heaviest creatures.
    /// The footsteps are not among them ([`Tables::step`]).
    pub fn event(&self, event: u8, build: usize) -> Option<u16> {
        (usize::from(event) < EVENTS && build < 3).then_some(())?;
        u16::try_from(self.half(1, 12 * usize::from(event) + 4 * build))
            .ok()
            .filter(|&id| usize::from(id) < EFFECTS)
    }
    /// The event of a contact. `kind` is what the strike's script says it is, `damage` what it takes.
    pub fn contact(&self, kind: u8, damage: i32, guarded: bool) -> Option<u8> {
        (usize::from(kind) < STRIKES).then_some(())?;
        let weight = |first: i32| u8::from(damage >= first) + u8::from(damage >= first + 10);
        Some(match self.int(2, 4 * usize::from(kind)) {
            1 if guarded => 19,
            2 if guarded => 20,
            1 => 4 + weight(20),
            2 => 7 + weight(30),
            3 => 13 + weight(30),
            4 => 16 + weight(30),
            5 => 10 + weight(30),
            _ => return None,
        })
    }
    /// What a voice says at one of the eight cries that every move can call for.
    pub fn voice(&self, cry: u8, voice: u8) -> Option<u16> {
        let (cry, voice) = (usize::from(cry), usize::from(voice));
        (cry < VOICES && voice < VOICE_BANKS).then_some(())?;
        u16::try_from(self.half(3, 2 * (VOICE_BANKS * cry + voice))).ok()
    }
    /// Whose voice the fighter of a roster slot has: many creatures share one.
    pub fn voice_of(&self, slot: usize) -> Option<u8> {
        (slot < crate::roster::PLAYABLE).then_some(())?;
        let record = self.half(10, 4 * crate::roster::disc_id(slot));
        let voice = u8::try_from(record.checked_sub(1177)? / 2).ok()?;
        (voice < 43).then_some(voice)
    }
    /// The two footsteps on the ground of an arena, which take turns.
    pub fn step(&self, arena: usize, build: usize) -> [u16; 2] {
        let place = ARENAS.iter().position(|&a| a == arena);
        let row = (0..STEPS)
            .find(|i| {
                let [kind, at] = [0, 4].map(|k| self.int(4, 16 * i + k));
                kind < 0 || (kind as usize == build && Some(at as usize) == place)
            })
            .unwrap_or(STEPS - 1);
        [8, 12].map(|k| self.int(4, 16 * row + k) as u16)
    }
    /// How loud the echo is in a place, of 1: an arena by its place in [`ARENAS`], a map of the Quest from [`ROOMS`] on.
    pub fn echo(&self, place: usize) -> f32 {
        let hall = (0..HALLS).find(|i| self.half(11, 12 * i) as usize == place);
        hall.map_or(0., |i| f32::from(self.half(11, 12 * i + 8)) / 127.)
    }
    /// The song of an arena. The places of the quest have none of their own.
    pub fn arena_song(&self, arena: usize) -> Option<usize> {
        let place = ARENAS.iter().position(|&a| a == arena)?;
        usize::try_from(self.int(7, 4 * place))
            .ok()
            .filter(|&s| s < SONGS)
    }
    pub fn song(&self, song: usize) -> Option<Song> {
        (song < SONGS).then_some(())?;
        let [file, channel] =
            [4, 8].map(|k| usize::try_from(self.int(8, 16 * song + k)).unwrap_or(9));
        (file < 3 && channel < 8).then_some(())?;
        let end = usize::try_from(self.int(9, 40 * file + 8 + 4 * channel)).ok()?;
        Some(Song { file, channel, end })
    }
    /// The commands of a move's script, each with its operands.
    pub fn lines<'b>(&'b self, mut script: &'b [u8]) -> impl Iterator<Item = &'b [u8]> + 'b {
        std::iter::from_fn(move || {
            let size = 4 * match usize::from(*script.first().filter(|&&op| op != 0)?) {
                n if n < LOW => usize::from(self.0[start(5) + n]),
                n if n < LOW + HIGH => usize::from(self.0[start(6) + n - LOW]),
                _ => 0,
            };
            // (a script that is not one ends here)
            let (line, rest) = script.split_at_checked(size).filter(|_| size >= 4)?;
            script = rest;
            Some(line)
        })
    }
    /// The sounds of a move's script, each with its frame.
    pub fn cues(&self, script: &[u8]) -> Vec<(u8, Cue)> {
        self.lines(script)
            .filter_map(|line| {
                let value = word(line, 4).map_or(0, |v| v as u16);
                let cue = match line[0] {
                    0x80 => Cue::Effect(value),
                    0xbb => Cue::Cry(value),
                    0xba => Cue::Hush,
                    0x88 => Cue::Event(line[1]),
                    0xbc if value >= 1000 => Cue::Voice((value - 1000) as u8),
                    _ => return None,
                };
                Some((line[2], cue))
            })
            .collect()
    }
}

/// The song of a fight against Chocobo, in any arena.
pub const CHOCOBO: usize = 23;

/// The songs of the battles, the menus (0), the quest (14) and the end (18).
pub fn songs(tables: &Tables) -> Vec<usize> {
    let mut songs: Vec<_> = crate::replay::BATTLE_ARENAS
        .iter()
        .filter_map(|&a| tables.arena_song(a))
        .chain([0, 14, 18, crate::staff::SONG, CHOCOBO])
        .chain(DANCES.map(|d| d.1))
        .collect();
    songs.sort_unstable();
    songs.dedup();
    songs
}
/// The action one of the ten dances after a match if asked for, and its song (0x800c47e8 and 0x80013b44 of SLPM-86033).
const DANCES: [(u16, usize); 10] = [
    (0x9001, 21),
    (0x9401, 21),
    (0x9601, 21),
    (0x9201, 20),
    (0x9801, 22),
    (0x9a01, 20),
    (0x9c01, 20),
    (0xa601, 21),
    (0x9e01, 20),
    (0xa001, 22),
];
pub fn dance(slot: usize) -> Option<(u16, usize)> {
    DANCES.get(crate::roster::disc_id(slot)).copied()
}
pub fn song_file(song: usize) -> String {
    format!("music/{song:02}.xa")
}

/// The records of what a winner says, one for each pose (0x800ccc30 of SLPM-86033). Three bosses and all creatures
/// say nothing.
pub fn boasts(slot: usize) -> Option<[usize; 4]> {
    const FIRST: [usize; 15] = [
        1312, 1279, 1292, 1308, 1283, 1304, 1296, 1287, 1275, 1271, 0, 1316, 0, 1300, 0,
    ];
    let first = *FIRST.get(crate::roster::disc_id(slot))?;
    (first > 0).then(|| std::array::from_fn(|i| first + i))
}
/// One of them as the SPU plays it, the same on both sides.
pub fn boast(data: &[u8], rate: u32) -> Result<Vec<f32>> {
    ensure!(data.starts_with(b"VAGp"), "a voice without a header");
    let number = |at: usize| {
        data.get(at..at + 4)
            .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
            .context("short voice")
    };
    let (size, own) = (number(12)? as usize, number(16)?);
    ensure!((4_000..=48_000).contains(&own), "unexpected voice rate");
    let end = size.saturating_add(48).min(data.len());
    let pcm = media::spu(data.get(48..end).context("short voice")?);
    ensure!(!pcm.is_empty(), "an empty voice");
    let step = f64::from(own) / f64::from(rate);
    Ok((0..(pcm.len() as f64 / step) as usize)
        .flat_map(|i| [(smooth(&pcm, i as f64 * step) / 32768.).clamp(-1., 1.); 2])
        .collect())
}

pub struct Bank<'a> {
    header: &'a [u8],
    body: &'a [u8],
    samples: Vec<std::ops::Range<usize>>,
}
impl<'a> Bank<'a> {
    pub fn read(header: &'a [u8], body: &'a [u8]) -> Result<Self> {
        let samples = media::sample_ranges(header, body.len()).context("invalid VAB")?;
        Ok(Self {
            header,
            body,
            samples,
        })
    }
    /// How loud all of it is.
    pub(crate) fn volume(&self) -> u8 {
        self.header[24]
    }
    /// The tones of a program, each behind the attributes of that.
    pub(crate) fn tones(&self, program: u8) -> impl Iterator<Item = (&[u8], &[u8])> {
        let program = usize::from(program);
        let attributes = self
            .header
            .get(32 + 16 * program..48 + 16 * program)
            .filter(|_| program < 128);
        // (the tones of only the programs that have some are stored)
        let used = |p: &usize| self.header[32 + 16 * p] != 0;
        attributes.into_iter().flat_map(move |attributes| {
            let block = 32 + 128 * 16 + 512 * (0..program).filter(used).count();
            (0..usize::from(attributes[0]).min(16)).map_while(move |i| {
                let tone = self.header.get(block + 32 * i..block + 32 * i + 32)?;
                Some((attributes, tone))
            })
        })
    }
    /// The number of a tone's sample, and the sample.
    pub(crate) fn sample(&self, tone: &[u8]) -> Option<(usize, &[u8])> {
        let id = word(tone, 22)?.checked_sub(1)?;
        Some((id, &self.body[self.samples.get(id)?.clone()]))
    }
    /// A note as the SPU plays it at full velocity with nobody letting go of the key: interleaved stereo.
    pub fn play(&self, program: u8, note: u8, rate: u32) -> Vec<f32> {
        let mut out = self.mix(program, note, rate, false, 0);
        cut(&mut out);
        out
    }
    /// The same, but what repeats does so for so many seconds.
    pub fn hold(&self, program: u8, note: u8, rate: u32, seconds: u32) -> Vec<f32> {
        let mut out = self.mix(program, note, rate, false, seconds);
        cut(&mut out);
        out
    }
    /// What is heard of it afterwards.
    pub fn echo(&self, program: u8, note: u8) -> Echoing {
        Echoing {
            pcm: self.mix(program, note, 44_100, true, 0),
            at: 0,
            quiet: 0,
            hall: Default::default(),
        }
    }
    /// The same, not yet cut to what can be heard: all of its tones, or those that have an echo.
    fn mix(&self, program: u8, note: u8, rate: u32, echoes: bool, seconds: u32) -> Vec<f32> {
        let mut out = vec![];
        for (attributes, tone) in self.tones(program) {
            if !(tone[6]..=tone[7]).contains(&note) || echoes && tone[1] & 4 == 0 {
                continue;
            }
            let Some((_, data)) = self.sample(tone) else {
                continue;
            };
            let mut pcm = media::spu(data);
            let sixteenths = 16 * (i32::from(note) - i32::from(tone[4])) + i32::from(tone[5] >> 3);
            let pitch = (sixteenths as f64 / 192. * std::f64::consts::LN_2).exp();
            // (the SPU's own steps)
            let pitch = (pitch * 4096.).round().min(16383.) / 4096.;
            if let Some(from) = repeats(data).filter(|&from| from < pcm.len()) {
                let round = pcm[from..].to_vec();
                let long = (f64::from(seconds) * 44100. * pitch) as usize;
                let more = long.saturating_sub(pcm.len());
                pcm.extend(round.iter().cycle().take(more));
            }
            let volume = [self.header[24], attributes[1], tone[2]]
                .iter()
                .fold(1., |v, &x| v * f32::from(x) / 127.);
            let mut sides = [volume; 2];
            for by in [tone[3], attributes[4]] {
                pan(&mut sides, by);
            }
            let sides = sides.map(|v| v * v / 32768.);
            let mut envelope = Envelope::new(
                word(tone, 16).unwrap_or(0) as u16,
                word(tone, 18).unwrap_or(0) as u16,
            );
            let frames = (pcm.len() as f64 / pitch * f64::from(rate) / 44100.) as usize;
            if out.len() < 2 * frames {
                out.resize(2 * frames, 0.);
            }
            let (mut ticks, mut level) = (0, 0.);
            for (frame, mix) in out
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .enumerate()
                .take(frames)
            {
                let clock = (frame as f64 * 44100. / f64::from(rate)) as usize;
                while ticks <= clock {
                    level = f32::from(envelope.tick()) / 32767.;
                    ticks += 1;
                }
                let v = smooth(&pcm, frame as f64 * 44100. / f64::from(rate) * pitch) * level;
                mix[0] += v * sides[0];
                mix[1] += v * sides[1];
            }
        }
        out
    }
}
/// Where a sample goes on at its end, if it does. The others end in a block of their own that is silent.
fn repeats(data: &[u8]) -> Option<usize> {
    let blocks = data.as_chunks::<16>().0;
    let end = blocks.iter().position(|b| b[1] & 1 != 0)?;
    let from = blocks[..=end].iter().rposition(|b| b[1] & 4 != 0);
    (blocks[end][1] & 2 != 0).then_some(28 * from.unwrap_or(0))
}
fn cut(pcm: &mut [f32]) {
    pcm.iter_mut().for_each(|v| *v = v.clamp(-1., 1.));
}
/// The echo of an effect, which takes longer to work out than the effect.
pub struct Echoing {
    pcm: Vec<f32>,
    at: usize,
    quiet: usize,
    hall: crate::echo::Echo,
}
impl Echoing {
    /// Go on for so many samples. Whether all of it is there.
    pub fn go_on(&mut self, samples: usize) -> bool {
        if self.pcm.is_empty() {
            return true;
        }
        for _ in 0..samples {
            // It is over once a tenth of a second of it cannot be heard any more.
            if self.quiet > 4410 {
                return true;
            }
            let heard = self.pcm.get(self.at..self.at + 2);
            let sounds = heard.is_some();
            let back = self.hall.step(heard.map_or([0.; 2], |v| [v[0], v[1]]));
            if sounds {
                self.pcm[self.at..self.at + 2].copy_from_slice(&back);
            } else {
                self.pcm.extend(back);
                let silent = back.iter().all(|v| v.abs() < 1. / 1024.);
                self.quiet = if silent { self.quiet + 1 } else { 0 };
            }
            self.at += 2;
        }
        false
    }
    /// Add what is there to the effect at a rate, so loud.
    pub fn add(&self, effect: &mut Vec<f32>, rate: u32, loud: f32) {
        let step = 44_100. / f64::from(rate);
        let last = (self.at / 2).saturating_sub(self.quiet + 1);
        let frames = (last as f64 / step) as usize;
        effect.resize(effect.len().max(2 * frames), 0.);
        for (i, sides) in effect.as_chunks_mut::<2>().0[..frames]
            .iter_mut()
            .enumerate()
        {
            let (k, t) = ((i as f64 * step) as usize, (i as f64 * step).fract() as f32);
            for (side, v) in sides.iter_mut().enumerate() {
                let near = [0, 2].map(|n| self.pcm[2 * k + side + n]);
                *v += loud * (near[0] * (1. - t) + near[1] * t);
            }
        }
        cut(effect);
    }
}
/// Move a sound to a side.
pub(crate) fn pan(sides: &mut [f32; 2], pan: u8) {
    if pan < 64 {
        sides[1] *= f32::from(pan) / 63.;
    } else {
        sides[0] *= f32::from(127 - pan.min(127)) / 63.;
    }
}
/// The SPU's four-point Gaussian interpolation, by the cubic B-spline that it follows closely.
fn smooth(pcm: &[i16], at: f64) -> f32 {
    let (i, t) = (at as isize, at.fract() as f32);
    let p = |k: isize| {
        usize::try_from(i + k)
            .ok()
            .and_then(|k| pcm.get(k))
            .map_or(0., |&v| f32::from(v))
    };
    let by = weights(t);
    p(-1) * by[0] + p(0) * by[1] + p(1) * by[2] + p(2) * by[3]
}
/// How much of the sample before, of the one here and of the next two is heard between them.
pub(crate) fn weights(t: f32) -> [f32; 4] {
    let u = 1. - t;
    [
        u * u * u / 6.,
        (4. - 6. * t * t + 3. * t * t * t) / 6.,
        (4. - 6. * u * u + 3. * u * u * u) / 6.,
        t * t * t / 6.,
    ]
}

/// The SPU's volume envelope, one step a sample at 44.1 kHz.
pub(crate) struct Envelope {
    rates: [u16; 2],
    phase: u8,
    level: i32,
    wait: u32,
}
impl Envelope {
    pub(crate) fn new(low: u16, high: u16) -> Self {
        Self {
            rates: [low, high],
            phase: 0,
            level: 0,
            wait: 0,
        }
    }
    /// The key is let go.
    pub(crate) fn let_go(&mut self) {
        (self.phase, self.wait) = (3, 0);
    }
    pub(crate) fn silent(&self) -> bool {
        self.phase == 3 && self.level == 0
    }
    pub(crate) fn tick(&mut self) -> i16 {
        if self.wait > 0 {
            self.wait -= 1;
            return self.level as i16;
        }
        let [low, high] = self.rates.map(i32::from);
        let sustain = ((low & 15) + 1) * 0x800;
        let (shift, step, curved) = match self.phase {
            0 => (low >> 10 & 31, 7 - (low >> 8 & 3), low & 0x8000 != 0),
            1 => (low >> 4 & 15, -8, true),
            3 => (high & 31, -8, high & 0x20 != 0),
            _ if high & 0x4000 != 0 => (high >> 8 & 31, (high >> 6 & 3) - 8, high & 0x8000 != 0),
            _ => (high >> 8 & 31, 7 - (high >> 6 & 3), high & 0x8000 != 0),
        };
        let mut cycles = 1u32 << (shift - 11).max(0);
        let mut step = step << (11 - shift).max(0);
        if curved && step > 0 && self.level > 0x6000 {
            cycles *= 4;
        } else if curved && step < 0 {
            step = (step * self.level) >> 15;
        }
        self.wait = cycles - 1;
        self.level = (self.level + step).clamp(0, 0x7fff);
        if self.phase == 0 && self.level == 0x7fff {
            self.phase = 1;
        }
        if self.phase == 1 && self.level <= sustain {
            self.phase = 2;
        }
        self.level as i16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_winner_has_a_voice_for_each_pose() -> Result<()> {
        assert_eq!(boasts(0), Some([1312, 1313, 1314, 1315]));
        assert_eq!([10, 12, 14, 15, 199].map(boasts), [None; 5]);
        let mut data = b"VAGp".to_vec();
        data.resize(48 + 32, 0);
        data[12..16].copy_from_slice(&32_u32.to_be_bytes());
        data[16..20].copy_from_slice(&16_000_u32.to_be_bytes());
        data[50] = 0x21;
        let pcm = boast(&data, 48_000)?;
        assert_eq!(pcm.len(), 2 * 3 * 56);
        assert!(pcm[4..8].iter().all(|v| (0.05..0.25).contains(v)));
        assert!(boast(&data[..40], 48_000).is_err() && boast(&data[1..], 48_000).is_err());
        Ok(())
    }
    fn blank() -> Vec<u8> {
        vec![0; SIZE]
    }
    fn put(data: &mut [u8], table: usize, at: usize, value: &[u8]) {
        let at = start(table) + at;
        data[at..at + value.len()].copy_from_slice(value);
    }

    #[test]
    fn a_hall_echoes_and_a_marked_tone_with_it() -> Result<()> {
        let mut data = blank();
        put(&mut data, 11, 12, &[7, 0, 0, 0, 1, 0, 0, 0, 127, 0, 127, 0]);
        let tables = Tables::read(&data)?;
        assert_eq!([7, 8, ROOMS].map(|p| tables.echo(p)), [1., 0., 0.]);
        Ok(())
    }
    #[test]
    fn scripts_give_their_sounds_and_broken_ones_end() -> Result<()> {
        let mut data = blank();
        put(&mut data, 5, 4, &[2]);
        for (op, n) in [(0x80, 2), (0x88, 1), (0xbc, 2), (0xbb, 2), (0xba, 2)] {
            put(&mut data, 6, op - LOW, &[n]);
        }
        let tables = Tables::read(&data)?;
        let mut script = vec![4, 1, 20, 5, 0, 0, 0, 0];
        script.extend([0x80, 0, 9, 0xc0, 30, 0, 0, 0]);
        script.extend([0x88, 21, 11, 0x40]);
        script.extend([0xbc, 0, 12, 0xc0, 0xec, 3, 0, 0]);
        script.extend([0xbb, 0, 16, 0xc0, 180, 0, 0, 0]);
        script.extend([0xba, 0, 81, 0xc0, 180, 0, 0, 0]);
        let want = [
            (9, Cue::Effect(30)),
            (11, Cue::Event(21)),
            (12, Cue::Voice(4)),
            (16, Cue::Cry(180)),
            (81, Cue::Hush),
        ];
        assert_eq!(tables.cues(&script), want);
        script.extend([0, 0, 0, 0, 0x80, 0, 9, 0xc0, 30, 0, 0, 0]);
        assert_eq!(tables.cues(&script), want);
        assert_eq!(tables.cues(&script[..18]), want[..1]);
        assert!(tables.cues(&[0x81, 0, 0, 0]).is_empty());
        assert!(tables.cues(&[0xff, 0, 0, 0]).is_empty());
        Ok(())
    }

    #[test]
    fn contacts_go_by_kind_weight_and_guard() -> Result<()> {
        let mut data = blank();
        for (kind, sound) in [(1, 1), (5, 2), (13, 3)] {
            put(&mut data, 2, 4 * kind, &[sound]);
        }
        let tables = Tables::read(&data)?;
        assert_eq!(
            [19, 20, 30].map(|d| tables.contact(1, d, false)),
            [4, 5, 6].map(Some)
        );
        assert_eq!(
            [29, 30, 40].map(|d| tables.contact(5, d, false)),
            [7, 8, 9].map(Some)
        );
        assert_eq!(
            [1, 5, 13].map(|k| tables.contact(k, 50, true)),
            [19, 20, 15].map(Some)
        );
        assert_eq!(tables.contact(0, 50, false), None);
        assert_eq!(tables.contact(200, 50, false), None);
        Ok(())
    }

    #[test]
    fn effects_name_their_banks() -> Result<()> {
        let mut data = blank();
        put(&mut data, 0, 6, &[0, 1, 0, 0, 60, 0]);
        put(&mut data, 0, 12, &[15, 1, 1, 0, 61, 0]);
        put(&mut data, 0, 18, &[0, 6, 0, 0, 60, 0]);
        let tables = Tables::read(&data)?;
        assert_eq!(
            tables.effect(1).map(|e| e.source.records()),
            Some([1177, 1178])
        );
        assert_eq!(
            tables.effect(2).map(|e| e.source.records()),
            Some([1208, 1207])
        );
        assert_eq!(tables.effect(3), None);
        assert_eq!(tables.effect(EFFECTS as u16), None);
        assert!(Tables::read(&data[1..]).is_err());
        Ok(())
    }

    #[test]
    fn a_note_an_octave_up_is_half_as_long() -> Result<()> {
        // One program with one tone, and one sample of three blocks.
        let mut header = vec![0; 32 + 128 * 16 + 512 + 512];
        header[..4].copy_from_slice(b"pBAV");
        (header[18], header[22], header[24]) = (1, 1, 127);
        header[32..37].copy_from_slice(&[1, 127, 0, 0, 64]);
        let tone = 32 + 128 * 16;
        header[tone..tone + 8].copy_from_slice(&[0, 0, 127, 64, 60, 0, 48, 72]);
        header[tone + 16..tone + 24].copy_from_slice(&[0xff, 0x80, 0xd2, 0x5f, 0, 0, 1, 0]);
        header[tone + 512 + 2] = 6;
        let mut body = vec![0x11; 48];
        for block in body.as_chunks_mut::<16>().0 {
            (block[0], block[1]) = (0, 0);
        }
        body[33] = 1;
        let bank = Bank::read(&header, &body)?;
        assert_eq!(bank.play(0, 60, 44100).len(), 2 * 84);
        let up = bank.play(0, 72, 44100);
        assert_eq!(up.len(), 2 * 42);
        assert!((up[40] - 4096. / 32768.).abs() < 0.01 && up[40] == up[41]);
        assert!(bank.play(0, 73, 44100).is_empty());
        assert!(bank.play(1, 60, 44100).is_empty());
        assert!(bank.play(200, 60, 44100).is_empty());
        // One that ends in a loop goes on from its mark for as long as it is held.
        assert_eq!(bank.hold(0, 60, 44100, 1).len(), 2 * 84);
        let mut round = body.clone();
        (round[17], round[33]) = (6, 3);
        let bank = Bank::read(&header, &round)?;
        assert_eq!(bank.play(0, 60, 44100).len(), 2 * 84);
        assert_eq!(bank.hold(0, 60, 44100, 1).len(), 2 * 44100);
        assert_eq!(repeats(&round), Some(28));
        let bank = Bank::read(&header, &body)?;
        // Only a marked tone has an echo, which goes on behind it.
        let mut none = bank.echo(0, 60);
        assert!(none.go_on(1));
        let mut effect = up.clone();
        none.add(&mut effect, 44100, 1.);
        assert_eq!(effect, up);
        let mut header = header.clone();
        header[tone + 1] = 4;
        let mut echo = Bank::read(&header, &body)?.echo(0, 60);
        assert!(!echo.go_on(100));
        while !echo.go_on(1000) {}
        echo.add(&mut effect, 48000, 0.5);
        assert!(effect.len() > 4000 && effect[4000..].iter().any(|v| v.abs() > 1. / 4096.));
        Ok(())
    }

    #[test]
    #[ignore = "needs OK_TOBAL2_EXPORT and OK_TOBAL2_CUE"]
    #[cfg(feature = "cli")]
    fn every_effect_of_the_disc_can_be_heard() -> Result<()> {
        use ok_converter_common::disc::{Disc, Iso};
        let env = |name| {
            std::env::var_os(name)
                .map(std::path::PathBuf::from)
                .context(name)
        };
        let root = env("OK_TOBAL2_EXPORT")?;
        let disc = Disc::open_path(&env("OK_TOBAL2_CUE")?)?;
        let mut iso = Iso::open(disc.data()?)?;
        let (at, size) = iso.find("SLPM_860.33").context("exe")?;
        let all = tables(&iso.read_file(at, size)?)?;
        let tables = Tables::read(&all)?;
        let mut files = std::collections::BTreeMap::new();
        for source in sources() {
            let read = |id| std::fs::read(root.join(format!("raw/{id:04}.bin")));
            let [header, body] = source.records().map(read);
            files.insert(source, (header?, body?));
        }
        let mut heard = 0;
        for id in 0..EFFECTS as u16 {
            let Some(e) = tables.effect(id) else { continue };
            let (header, body) = &files[&e.source];
            let pcm = Bank::read(header, body)?.play(e.program, e.note, 48_000);
            let peak = pcm.iter().fold(0f32, |m, v| m.max(v.abs()));
            let clipped = pcm.iter().filter(|v| v.abs() >= 1.).count();
            println!(
                "{id} {e:?} {:.2}s peak {peak:.3} clipped {clipped}",
                pcm.len() as f32 / 96e3
            );
            assert!(clipped * 100 <= pcm.len(), "effect {id}");
            heard += usize::from(peak > 0.01);
        }
        println!("heard {heard}");
        assert!(heard > 300);
        for arena in crate::replay::BATTLE_ARENAS {
            assert!(tables.arena_song(arena).is_some(), "arena {arena}");
        }
        assert_eq!(songs(&tables).len(), 21);
        // Each dance is an action of the record with the fighter's poses.
        for slot in 0..10 {
            let (action, song) = dance(slot).context("no dance")?;
            assert!(tables.song(song).is_some());
            let record = crate::roster::victory(slot).context("no poses")?;
            let bytes = std::fs::read(root.join(format!("raw/{record:04}.bin")))?;
            assert_eq!(bytes[24..26], (action & !1).to_le_bytes(), "{slot}");
        }
        Ok(())
    }
}
