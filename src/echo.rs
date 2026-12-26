//! The echo of the sound chip, as the game sets it up: "Room" of the console's library (0x800f8028 of SLPM-86033), whose
//! strength is the only thing that differs from place to place ([`crate::sound::Tables::echo`]). Effects, voices and the
//! music made of notes go into it, songs and movies do not.

/// What it remembers of each side, at half the rate of the chip.
const LONG: usize = 0x4d8 * 4;
const WALL: f32 = -0x4580 as f32 / 32768.;
const DAMP: f32 = 0x6d80 as f32 / 32768.;
/// Two early echoes of each side: how loud, and where.
const EARLY: [(f32, [usize; 2]); 2] = [
    (0x54b8 as f32 / 32768., [0x3f0 * 4, 0x227 * 4]),
    (-0x4130 as f32 / 32768., [0x374 * 4, 0x1ef * 4]),
];
/// Two filters that spread them: how much, how far back, and where.
const SPREAD: [(f32, usize, [usize; 2]); 2] = [
    (0x5800 as f32 / 32768., 0x7d * 4, [0x1b4 * 4, 0x136 * 4]),
    (0x5300 as f32 / 32768., 0x5b * 4, [0xb8 * 4, 0x5c * 4]),
];
/// Where a side is written, and what comes back from its wall.
const SAME: [[usize; 2]; 2] = [[0x4d6 * 4, 0x334 * 4], [0x333 * 4, 0x1b5 * 4]];
/// The chip's filter between the two rates: every other of its 39 steps, up to the middle one, which is a half.
const HALF: [f32; 10] = [
    -1., 2., -10., 35., -103., 266., -616., 1332., -2960., 10246.,
];
const STEPS: usize = 2 * HALF.len();

/// The last [`STEPS`] of something, twice, so that they are always there in one piece, the oldest first.
#[derive(Clone, Copy)]
struct Past([[f32; 2]; 2 * STEPS]);
impl Past {
    fn put(&mut self, next: usize, v: [f32; 2]) {
        self.0[next] = v;
        self.0[next + STEPS] = v;
    }
    /// The filter over all of them, once the newest is at `next`.
    fn filter(&self, next: usize) -> [f32; 2] {
        let past: &[[f32; 2]; STEPS] = self.0[next + 1..][..STEPS].try_into().unwrap();
        let mut sum = [0.; 2];
        for (i, by) in HALF.iter().enumerate() {
            let (a, b) = (past[i], past[STEPS - 1 - i]);
            sum[0] += (a[0] + b[0]) * by;
            sum[1] += (a[1] + b[1]) * by;
        }
        sum.map(|v| v / 32768.)
    }
    /// The one in the middle, from the newer half.
    fn middle(&self, next: usize) -> [f32; 2] {
        self.0[next + STEPS / 2 + 1]
    }
}

/// Goes on one sample of both sides at 44.1 kHz at a time.
pub struct Echo {
    memory: Vec<f32>,
    at: usize,
    /// What went in last, every other sample apart, and what came out.
    heard: [Past; 2],
    said: Past,
    next: usize,
    odd: bool,
}
impl Default for Echo {
    fn default() -> Self {
        let past = Past([[0.; 2]; 2 * STEPS]);
        Self {
            memory: vec![0.; LONG],
            at: 0,
            heard: [past; 2],
            said: past,
            next: 0,
            odd: false,
        }
    }
}
impl Echo {
    pub fn step(&mut self, sides: [f32; 2]) -> [f32; 2] {
        self.odd ^= true;
        let now = self.next;
        if !self.odd {
            self.heard[1].put(now, sides);
            self.next = (now + 1) % STEPS;
            return self.said.middle(now);
        }
        self.heard[0].put(now, sides);
        // (of those between them the newest is one place behind)
        let (outer, middle) = (self.heard[0].filter(now), self.heard[1].0[now + STEPS / 2]);
        let heard = [0, 1].map(|i| outer[i] + middle[i] / 2.);
        let said = self.room(heard);
        self.said.put(now, said);
        // (twice as loud, as every other sample between them is silent)
        self.said.filter(now).map(|v| 2. * v)
    }
    fn place(&self, offset: usize) -> usize {
        let at = self.at + offset;
        if at < LONG { at } else { at - LONG }
    }
    fn room(&mut self, heard: [f32; 2]) -> [f32; 2] {
        let out = [0, 1].map(|i| {
            let [to, wall] = SAME[i].map(|o| self.place(o));
            let before = self.memory[self.place(SAME[i][0] - 1)];
            // (it goes in upside down)
            let now = (self.memory[wall] * WALL - heard[i] - before) * DAMP + before;
            self.memory[to] = now.clamp(-1., 1.);
            EARLY
                .iter()
                .map(|(by, at)| by * self.memory[self.place(at[i])])
                .sum::<f32>()
        });
        let out = [0, 1].map(|i| {
            SPREAD.iter().fold(out[i], |v, (by, back, at)| {
                let (to, old) = (self.place(at[i]), self.place(at[i] - back));
                let old = self.memory[old];
                let v = (v - by * old).clamp(-1., 1.);
                self.memory[to] = v;
                v * by + old
            })
        });
        self.at = self.place(1);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(click: impl Fn(usize) -> [f32; 2], n: usize) -> Vec<[f32; 2]> {
        let mut echo = Echo::default();
        (0..n).map(|i| echo.step(click(i))).collect()
    }
    #[test]
    fn a_click_comes_back_later_and_fades() {
        let heard = after(|i| if i == 0 { [0.5; 2] } else { [0.; 2] }, 88_200);
        let loud = |from: usize, to: usize| {
            heard[from..to]
                .iter()
                .flatten()
                .fold(0f32, |m, v| m.max(v.abs()))
        };
        // The first of it is back after a hundredth of a second, the last is gone after two.
        assert!(
            loud(0, 200) < 1e-6 && loud(200, 4410) > 0.01,
            "{}",
            loud(200, 4410)
        );
        assert!(loud(22_050, 30_000) < loud(200, 4410) / 10.);
        assert!(loud(80_000, 88_200) < 1e-5);
    }
    #[test]
    fn the_sides_keep_apart_and_nothing_grows() {
        let left = after(|i| [(i as f32 * 0.05).sin() * 0.9, 0.], 44_100);
        assert!(left.iter().any(|v| v[0].abs() > 0.05) && left.iter().all(|v| v[1] == 0.));
        assert!(left.iter().all(|v| v[0].abs() < 4.));
        // Too high a tone for half the rate is not heard at all.
        let high = after(|i| [(i as f32 * 2.6).sin() * 0.9; 2], 44_100);
        assert!(high[22_050..].iter().all(|v| v[0].abs() < 0.005));
    }
}
