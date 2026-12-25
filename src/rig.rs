//! Where the joints of a body are, as 0x80046d98 of SLPM-86033 has it. A clip says where the pelvis, both feet, the
//! chest and both hands go, and how the parts of the body are turned. Limbs are bent as those of a standard body, and
//! then the fighter's own bones are laid along them. Beasts have clips of angles only. A mesh is drawn with joints
//! of its own, many of them halfway between two others (0x80071854).
use crate::{
    bodies::{Frame, Neck},
    geometry::Dimensions,
};
use anyhow::{Result, ensure};
use glam::{Affine3A, Mat3, Mat3A, Vec3};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// The bones a mesh can have.
pub const BONES: usize = 65;
/// The joints of the body, and from 41 on those only a mesh has.
pub const JOINTS: usize = 72;
pub type Joints = [Affine3A; JOINTS];

/// Turns are in 4096 parts of a full one on the disc.
pub const PART: f32 = TAU / 4096.;
/// How many joints a clip can turn.
const SLOTS: usize = 19;
/// The standard body: shoulders, arms and legs, of the left side. The right one mirrors `z`.
const SHOULDER: Vec3 = Vec3::new(296., 0., 102.);
const COLLAR: f32 = 143.;
const ARM: [f32; 2] = [245.; 2];
const HIP: Vec3 = Vec3::new(184., 0., 92.);
const LEG: [f32; 2] = [409., 440.];
/// How high a wrist or an ankle is at least.
const FLOOR: f32 = 122.;
/// How high a tail that hangs down stays at its first joint, and how much lower at each further one.
const DRAG: [f32; 2] = [143., 20.];
/// The joint of each bone of a mesh (0x80011c18).
#[rustfmt::skip]
pub const DRAWN: [u8; BONES] = [
    0, 1, 1, 62, 41, 47, 2, 52, 3, 54, 4, 56, 5, 48, 6, 53, 7, 55, 8, 57, 9,
    20, 21, 22, 23, 24, 25, 20, 21, 22, 23, 24, 24,
    49, 12, 58, 13, 60, 14, 50, 15, 59, 16, 61, 17,
    63, 42, 43, 26, 27, 71, 44, 64, 45, 65, 46, 66, 66, 68, 69, 70, 35, 51, 36, 37,
];

/// What a clip says besides targets and the turns of the joints.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Extra {
    /// A beast's clip, of angles only.
    pub beast: bool,
    /// The angles of 14 on are the clip's own.
    pub head: bool,
    /// How both toes are bent. Of a beast: the jaw, both hind and both front legs.
    pub bends: [f32; 5],
    /// How the root of the tail and the rest of it are turned, if the clip says so.
    pub tail: Option<[f32; 4]>,
}

/// One frame of a clip, see [`crate::motion::sample`].
#[derive(Clone, Debug)]
pub struct Pose {
    /// Where the pelvis, both feet, the chest and both hands go.
    points: [Vec3; 6],
    angles: [Vec3; SLOTS],
    extra: Extra,
}
impl Pose {
    /// The flags of the clip say how its channels are laid out.
    pub fn read(flags: u8, values: &[i16]) -> Result<Self> {
        let (points, turns) = match flags & 15 {
            0 => (6, 14),
            1 => (1, 19),
            2 => (6, 16),
            _ => anyhow::bail!("unknown pose layout"),
        };
        ensure!(values.len() >= 3 * (points + turns), "incomplete pose");
        let v = |i: usize| Vec3::from_array(std::array::from_fn(|k| f32::from(values[3 * i + k])));
        let rest: Vec<_> = values[3 * (points + turns)..]
            .iter()
            .map(|&a| f32::from(a) * PART)
            .collect();
        let beast = points == 1;
        let (joints, tail) = if beast { (5, 6) } else { (2, 3) };
        let mut bends = [0.; 5];
        bends
            .iter_mut()
            .zip(rest.iter().take(joints))
            .for_each(|(b, a)| *b = *a);
        let tail = rest.get(tail..tail + 4).and_then(|t| t.try_into().ok());
        Ok(Self {
            points: std::array::from_fn(|i| if i < points { v(i) } else { Vec3::ZERO }),
            angles: std::array::from_fn(|i| {
                if i < turns {
                    v(points + i) * PART
                } else {
                    Vec3::ZERO
                }
            }),
            extra: Extra {
                beast,
                head: turns > 14,
                bends,
                tail,
            },
        })
    }
}

/// A tail sways by itself, from frame to frame.
#[derive(Clone, Copy, Debug)]
pub struct Tail {
    angles: [f32; 4],
    sway: [f32; 2],
}
impl Default for Tail {
    fn default() -> Self {
        Self {
            angles: [-1000., 0., -108., 0.],
            sway: [6.; 2],
        }
    }
}
impl Tail {
    /// One tick of the tail (0x80044ae8).
    fn swing(&mut self, clip: Option<[f32; 4]>, tick: usize) {
        if let Some(tail) = clip {
            self.angles = tail.map(|a| a / PART);
            return;
        }
        let [lift, side, ..] = &mut self.angles;
        let ease = |d: f32| d.clamp(-128., 128.);
        *lift = -1000. - ease(-1000. - *lift - 3.);
        *side = ease(*side + 3.);
        for (i, (angle, by)) in self.angles[2..].iter_mut().zip(&mut self.sway).enumerate() {
            let most = [128., 256.][i];
            if angle.abs() > most {
                *angle = most.copysign(*angle);
                *by = -(2. + ((tick + 5 * i) % 8) as f32).copysign(*angle);
            } else {
                *angle += *by;
            }
        }
    }
}

fn euler(a: Vec3) -> Mat3 {
    Mat3::from_rotation_z(a.z) * Mat3::from_rotation_y(a.y) * Mat3::from_rotation_x(a.x)
}
fn at(point: Vec3, rotation: Mat3) -> Affine3A {
    Affine3A::from_mat3_translation(rotation, point)
}
fn turned(m: Affine3A, r: Mat3) -> Affine3A {
    Affine3A {
        matrix3: m.matrix3 * Mat3A::from(r),
        translation: m.translation,
    }
}
fn moved(m: Affine3A, v: Vec3) -> Affine3A {
    m * Affine3A::from_translation(v)
}
fn along(m: Affine3A, d: &Dimensions, i: usize) -> Affine3A {
    moved(m, Vec3::X * d[i][0] as f32)
}
fn row(d: &Dimensions, i: usize) -> Vec3 {
    Vec3::from_array(d[i].map(|n| n as f32))
}
/// The shortest turn of `m` that brings its X axis to a point seen from it (0x800433f8).
fn aimed(m: Mat3, to: Vec3) -> Mat3 {
    let flat = to.x.hypot(to.y);
    m * Mat3::from_rotation_z(to.y.atan2(to.x)) * Mat3::from_rotation_y((-to.z).atan2(flat))
}
/// Two bones that reach for a point (0x80043a5c): how each is turned.
fn reach(m: Mat3, to: Vec3, [upper, lower]: [f32; 2], elbow: bool) -> [Mat3; 2] {
    let m = aimed(m, to);
    let far = to.length();
    if far >= upper + lower {
        return [m; 2];
    }
    let far = far.max((upper - lower).abs() + 1.);
    let angle = |a: f32, b: f32, c: f32| {
        ((a * a + b * b - c * c) / (2. * a * b))
            .clamp(-1., 1.)
            .acos()
    };
    let (near, open) = (angle(far, lower, upper), angle(lower, upper, far));
    let way = if elbow { 1. } else { -1. };
    let second = m * Mat3::from_rotation_z(way * near);
    [second * Mat3::from_rotation_z(-way * (PI - open)), second]
}
/// Halfway between two joints, at the second one (0x8002a454).
fn half(a: Affine3A, b: Affine3A) -> Affine3A {
    mixed(a.matrix3 + b.matrix3, b)
}
fn mixed(sum: Mat3A, b: Affine3A) -> Affine3A {
    let rows = Mat3::from(sum).transpose();
    let (y, z) = (
        rows.y_axis.normalize_or_zero(),
        rows.x_axis.cross(rows.y_axis).normalize_or_zero(),
    );
    if y == Vec3::ZERO || z == Vec3::ZERO {
        return b;
    }
    Affine3A {
        matrix3: Mat3::from_cols(y.cross(z), y, z).transpose().into(),
        translation: b.translation,
    }
}

/// The body a clip is played on.
#[derive(Clone, Copy, Debug)]
pub struct Figure<'a> {
    pub own: &'a Dimensions,
    pub frame: Frame,
    /// See [`crate::roster::Stats::scale`].
    pub scale: f32,
}
impl Figure<'_> {
    /// Where all joints are at one frame of a clip, in disc units: Y is up, and the front is -Z. The head looks straight
    /// ahead, as nobody is there to look at. `lifted`: see [`Body::lift`].
    pub fn solve(&self, pose: &Pose, tail: &mut Tail, tick: usize, lifted: bool) -> Joints {
        tail.swing(pose.extra.tail, tick);
        let mut body = Body {
            pose,
            tail: *tail,
            own: self.own,
            frame: self.frame,
            out: [Affine3A::IDENTITY; JOINTS],
        };
        body.solve(self.scale, lifted);
        body.out
    }
}

/// Everything about one pose.
struct Body<'a> {
    pose: &'a Pose,
    tail: Tail,
    own: &'a Dimensions,
    frame: Frame,
    out: Joints,
}
impl Body<'_> {
    fn angle(&self, slot: usize) -> Mat3 {
        euler(self.pose.angles[slot])
    }
    fn bend(&self, i: usize) -> Mat3 {
        Mat3::from_rotation_z(self.pose.extra.bends[i])
    }
    fn target(&self, i: usize) -> Vec3 {
        let v = self.pose.points[i];
        if matches!(i, 0 | 3) {
            v
        } else {
            v.with_y(v.y.max(FLOOR))
        }
    }
    fn solve(&mut self, scale: f32, lifted: bool) {
        let points = &self.pose.points;
        let root = at(points[0], self.angle(0));
        self.out = [Affine3A {
            translation: (points[0] * Vec3::new(1., scale, 1.)).into(),
            ..root
        }; JOINTS];
        if self.pose.extra.beast {
            self.chain();
        } else {
            self.reaches(root);
        }
        self.tail();
        if lifted {
            self.lift();
        }
        self.draw();
    }
    /// Whoever crouches and is not one of the first ten keeps the lower toe above the floor (0x8004757c).
    fn lift(&mut self) {
        let low = self.out[5].translation.y.min(self.out[9].translation.y);
        if low < 0. {
            self.out[..41]
                .iter_mut()
                .for_each(|m| m.translation.y -= low);
        }
    }
    /// The common case: with targets.
    fn reaches(&mut self, root: Affine3A) {
        let base = Mat3::from(root.matrix3);
        let start = Vec3::from(root.translation);
        let chest = base * self.angle(6);
        let chest = aimed(chest, chest.transpose() * (self.target(3) - start));
        self.out[10] = Affine3A {
            matrix3: chest.into(),
            ..self.out[0]
        };
        self.head(turned(along(self.out[10], self.own, 11), self.angle(7)));
        for side in 0..2 {
            self.arm(side, at(start, chest));
        }
        self.out[1] = turned(self.out[0], self.angle(1));
        for side in 0..2 {
            self.leg(side, turned(root, self.angle(1)));
        }
    }
    fn head(&mut self, neck: Affine3A) {
        self.out[11] = neck;
        if self.frame.neck == Neck::Short {
            return;
        }
        // The head of a long neck turns, and not the neck.
        let long = self.frame.neck == Neck::Long;
        self.out[28] = turned(moved(neck, row(self.own, 28)), self.angle(14));
        let jaw = if long && self.pose.extra.head {
            self.angle(15)
        } else {
            Mat3::from_rotation_x(FRAC_PI_2)
        };
        self.out[29] = turned(moved(self.out[28], row(self.own, 29)), jaw);
    }
    fn arm(&mut self, side: usize, chest: Affine3A) {
        let (slot, joint, bone) = (9 + 3 * side, 12 + 3 * side, 12 + 4 * side);
        let shoulder = turned(
            moved(chest, SHOULDER * Vec3::new(1., 1., [-1., 1.][side])),
            self.angle(slot - 1),
        );
        let collar = turned(moved(shoulder, Vec3::X * COLLAR), self.angle(slot));
        let seen = collar.inverse().transform_point3(self.target(4 + side));
        let [upper, lower] = reach(collar.matrix3.into(), seen, ARM, true);
        let own = Affine3A {
            matrix3: shoulder.matrix3,
            ..moved(self.out[10], row(self.own, bone))
        };
        self.out[30 + side] = own;
        self.out[joint] = Affine3A {
            matrix3: upper.into(),
            ..along(own, self.own, bone + 1)
        };
        self.out[joint + 1] = Affine3A {
            matrix3: lower.into(),
            ..along(self.out[joint], self.own, bone + 2)
        };
        self.out[joint + 2] = turned(
            along(self.out[joint + 1], self.own, bone + 3),
            self.angle(slot + 1),
        );
        if self.frame.neck == Neck::Beast {
            self.paw(side);
        }
    }
    fn paw(&mut self, side: usize) {
        let end = along(self.out[14 + 3 * side], self.own, 26 + side);
        self.out[26 + side] = Affine3A {
            matrix3: self.angle(17 + side).into(),
            ..end
        };
    }
    fn leg(&mut self, side: usize, pelvis: Affine3A) {
        let (slot, joint) = (2 + 2 * side, 2 + 4 * side);
        let mut hip = moved(pelvis, HIP * Vec3::new(1., 1., [-1., 1.][side]));
        if self.frame.turned {
            hip = turned(hip, Mat3::from_rotation_y(PI));
        }
        let hip = turned(hip, self.angle(slot));
        let seen = hip.inverse().transform_point3(self.target(1 + side));
        let [upper, lower] = reach(hip.matrix3.into(), seen, LEG, false);
        self.out[joint] = Affine3A {
            matrix3: upper.into(),
            ..moved(self.out[1], row(self.own, joint))
        };
        self.out[joint + 1] = Affine3A {
            matrix3: lower.into(),
            ..along(self.out[joint], self.own, joint + 1)
        };
        self.out[joint + 2] = Affine3A {
            matrix3: self.angle(slot + 1).into(),
            ..along(self.out[joint + 1], self.own, joint + 2)
        };
        self.toe(joint, self.bend(side));
    }
    fn toe(&mut self, joint: usize, bend: Mat3) {
        self.out[joint + 3] = turned(moved(self.out[joint + 2], row(self.own, joint + 3)), bend);
    }
    /// A beast's clip (0x800480a4): each joint is turned against the one before it.
    fn chain(&mut self) {
        let root = self.out[0];
        self.out[10] = turned(root, self.angle(6));
        self.out[11] = turned(along(self.out[10], self.own, 11), self.angle(7));
        self.out[28] = turned(moved(self.out[11], row(self.own, 28)), self.angle(14));
        self.out[29] = turned(
            moved(self.out[28], row(self.own, 29)),
            Mat3::from_rotation_x(FRAC_PI_2) * self.bend(0),
        );
        self.out[1] = turned(root, self.angle(1));
        for side in 0..2 {
            let (slot, joint, bone) = (8 + 3 * side, 12 + 3 * side, 12 + 4 * side);
            let shoulder = turned(moved(self.out[10], row(self.own, bone)), self.angle(slot));
            self.out[30 + side] = shoulder;
            self.out[joint] = turned(along(shoulder, self.own, bone + 1), self.angle(slot + 1));
            self.out[joint + 1] = turned(
                along(self.out[joint], self.own, bone + 2),
                self.bend(3 + side),
            );
            self.out[joint + 2] = turned(
                along(self.out[joint + 1], self.own, bone + 3),
                self.angle(slot + 2),
            );
            self.paw(side);
            let (slot, joint) = (2 + 2 * side, 2 + 4 * side);
            self.out[joint] = turned(moved(self.out[1], row(self.own, joint)), self.angle(slot));
            self.out[joint + 1] = turned(
                along(self.out[joint], self.own, joint + 1),
                self.bend(1 + side),
            );
            self.out[joint + 2] = turned(
                along(self.out[joint + 1], self.own, joint + 2),
                self.angle(slot + 1),
            );
            self.toe(joint, Mat3::IDENTITY);
            self.out[joint + 3].matrix3 = self.angle(15 + side).into();
        }
    }
    /// One that a clip turns (0x80047630), or one that hangs and does not sink into the floor (0x80044ae8).
    fn tail(&mut self) {
        let led = self.pose.extra.tail.is_some();
        if !(self.frame.tail || led) {
            return;
        }
        let [lift, side, mut curl, mut sweep] = self.tail.angles.map(|a| a * PART);
        let turn = |a: f32, b: f32| Mat3::from_rotation_z(a) * Mat3::from_rotation_y(b);
        let mut m = turned(moved(self.out[1], row(self.own, 20)), turn(lift, side));
        self.out[20] = m;
        for i in 21..25 {
            let length = self.own[i][0] as f32;
            let lowest = DRAG[0] - DRAG[1] * (i - 21) as f32;
            let end = moved(m, Vec3::X * length);
            let height = Vec3::from(m.translation).y;
            let lies = !led && end.translation.y < lowest;
            if lies {
                let x = m.matrix3.x_axis;
                let heading = Mat3::from_rotation_y((-x.z).atan2(x.x));
                let dip = ((height - lowest).max(0.) / length.max(1.)).min(1.).asin();
                m.matrix3 = (heading * Mat3::from_rotation_z(-dip)).into();
                self.out[i - 1].matrix3 = m.matrix3;
            }
            m = moved(m, Vec3::X * length);
            if i == 23 {
                (curl, sweep) = (curl * 1.5, sweep * 1.5);
            }
            if !lies {
                m = turned(m, turn(curl, sweep));
            }
            self.out[i] = m;
        }
    }
    /// The joints of the mesh.
    fn draw(&mut self) {
        let j = &mut self.out;
        let cols = |m: Affine3A, f: fn(Mat3A) -> Mat3A| Affine3A {
            matrix3: f(m.matrix3),
            ..m
        };
        j[41] = cols(j[10], |m| Mat3A::from_cols(-m.x_axis, -m.y_axis, m.z_axis));
        for (to, from) in [(42, 11), (43, 28), (44, 29)] {
            j[to] = cols(j[from], |m| {
                Mat3A::from_cols(-m.z_axis, m.x_axis, -m.y_axis)
            });
        }
        for (to, y) in [(45, -FRAC_PI_2), (46, FRAC_PI_2)] {
            j[to] = turned(
                j[to - 15],
                Mat3::from_rotation_x(-FRAC_PI_2) * Mat3::from_rotation_y(y),
            );
        }
        if self.frame.neck == Neck::Short {
            j[43] = j[42];
        }
        let halves = [
            (62, 1, 41),
            (47, 1, 2),
            (48, 1, 6),
            (52, 2, 3),
            (53, 6, 7),
            (54, 3, 4),
            (55, 7, 8),
            (56, 4, 5),
            (57, 8, 9),
            (64, 41, 45),
            (65, 41, 46),
            (49, 41, 12),
            (50, 41, 15),
            (58, 12, 13),
            (59, 15, 16),
            (63, 41, 42),
            (70, 42, 43),
            (71, 43, 44),
            (51, 2, 6),
        ];
        for (to, a, b) in halves {
            j[to] = half(j[a], j[b]);
        }
        j[51].translation = (j[2].translation + j[6].translation) / 2.;
        for (to, from) in [(60, 14), (61, 17), (66, 26), (67, 27)] {
            j[to] = j[from];
        }
        j[68] = mixed(j[1].matrix3 * 0.5 + j[41].matrix3, j[41]);
        j[69] = mixed(j[1].matrix3 + j[41].matrix3 * 0.5, j[41]);
        for i in [36, 37] {
            j[i] = moved(j[11], row(self.own, i));
        }
    }
}

/// The joint each one hangs on, so that a limb keeps its length. None: the pelvis, which moves freely.
pub fn parent(joint: usize, neck: Neck) -> Option<usize> {
    Some(match joint {
        // (nothing ever moves the last two from the pelvis)
        1 | 10 | 25 | 35 => 0,
        2 | 6 | 20 | 51 => 1,
        11 | 30 | 31 | 41 | 62 | 68 | 69 => 10,
        28 | 36 | 37 | 42 | 63 => 11,
        // (a short neck has no second joint, and what is drawn there is at the first one)
        43 | 70 if neck == Neck::Short => 11,
        12 | 45 | 64 => 30,
        15 | 46 | 65 => 31,
        29 | 43 | 70 => 28,
        44 | 71 => 29,
        3..=5 | 7..=9 | 13 | 14 | 16 | 17 | 21..=24 => joint - 1,
        26 | 60 => 14,
        27 | 61 => 17,
        47 => 2,
        48 => 6,
        49 => 12,
        50 => 15,
        52 => 3,
        53 => 7,
        54 => 4,
        55 => 8,
        56 => 5,
        57 => 9,
        58 => 13,
        59 => 16,
        66 => 26,
        67 => 27,
        _ => return None,
    })
}
/// What a joint is called. Those only a mesh has are at the joint before them, often turned halfway.
pub fn name(joint: usize) -> String {
    #[rustfmt::skip]
    const NAMES: [&str; 32] = [
        "pelvis", "hips", "thigh.L", "shin.L", "foot.L", "toe.L", "thigh.R", "shin.R", "foot.R", "toe.R",
        "chest", "neck", "upper_arm.L", "forearm.L", "hand.L", "upper_arm.R", "forearm.R", "hand.R", "", "",
        "tail.1", "tail.2", "tail.3", "tail.4", "tail.5", "", "paw.L", "paw.R", "head", "jaw",
        "shoulder.L", "shoulder.R",
    ];
    match NAMES.get(joint) {
        Some(name) if !name.is_empty() => (*name).into(),
        _ => format!("skin.{joint}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const NECKS: [Neck; 3] = [Neck::Short, Neck::Beast, Neck::Long];
    #[test]
    fn all_joints_of_a_mesh_hang_on_the_pelvis_and_have_a_name_of_their_own() {
        for neck in NECKS {
            for joint in DRAWN {
                let mut chain = vec![usize::from(joint)];
                while let Some(next) = parent(chain[chain.len() - 1], neck) {
                    assert!(!chain.contains(&next), "{chain:?}");
                    chain.push(next);
                }
                assert_eq!(chain[chain.len() - 1], 0, "{chain:?}");
            }
        }
        let names: std::collections::HashSet<_> = (0..JOINTS).map(name).collect();
        assert_eq!(names.len(), JOINTS);
    }
    #[test]
    fn a_limb_reaches_its_target_and_keeps_its_length() -> Result<()> {
        // The body the clips are made for, so that a hand and a foot get where they should.
        let mut own = [[0; 3]; 38];
        own[1] = [0, 0, 0];
        for (side, z) in [(0, -1), (1, 1)] {
            own[2 + 4 * side] = [184, 0, 92 * z];
            own[3 + 4 * side] = [409, 0, 0];
            own[4 + 4 * side] = [440, 0, 0];
            own[12 + 4 * side] = [296, 0, 102 * z];
            own[13 + 4 * side] = [143, 0, 0];
            own[14 + 4 * side] = [245, 0, 0];
            own[15 + 4 * side] = [245, 0, 0];
        }
        let figure = Figure {
            own: &own,
            frame: Frame::default(),
            scale: 1.,
        };
        let mut values = [0; 73];
        // The pelvis, the feet, the chest and the hands, and then the pelvis upright with the hips down.
        for (i, v) in [0, 900, 0, 150, 200, 60, -150, 20, 0, 0, 1500, 0]
            .into_iter()
            .enumerate()
        {
            values[i] = v;
        }
        values[12..18].copy_from_slice(&[200, 1200, -200, -250, 1100, -150]);
        values[18..24].copy_from_slice(&[0, 0, 1024, 0, 0, 2048]);
        let pose = Pose::read(0, &values)?;
        let all = figure.solve(&pose, &mut Tail::default(), 1, false);
        let far = |a: usize, b: usize| all[a].translation.distance(all[b].translation);
        for (a, b, length) in [
            (2, 3, 409.),
            (3, 4, 440.),
            (12, 13, 245.),
            (13, 14, 245.),
            (15, 16, 245.),
        ] {
            assert!((far(a, b) - length).abs() < 0.1, "{a} {b} {}", far(a, b));
        }
        // (an ankle lower than it can be is raised)
        for (joint, to) in [
            (4, [150., 200., 60.]),
            (8, [-150., 122., 0.]),
            (14, [200., 1200., -200.]),
            (17, [-250., 1100., -150.]),
        ] {
            let at = Vec3::from(all[joint].translation);
            assert!(at.distance(to.into()) < 0.5, "{joint} {at}");
        }
        for m in all {
            assert!((m.matrix3.determinant() - 1.).abs() < 0.001);
        }
        assert!(Pose::read(0, &values[..59]).is_err());
        assert!(Pose::read(3, &values).is_err());
        Ok(())
    }
}
