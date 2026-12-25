//! Fighters with all moves of their own as GLB files (glTF 2.0): one skinned mesh, its joints and an animation for
//! each move. A frame of the game is 1/60 s. A unit of the disc is taken as a millimetre.
use crate::{pack, rle};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use flate2::{Compression, write::GzEncoder};
use glam::{Affine3A, Quat, Vec3};
use ok_tobal2_converter::{
    action::{Action, Directory, Tables},
    bodies::Bodies,
    geometry::{Dimensions, Geometry},
    motion::{self, Bank, Clip},
    rig::{self, Figure, Joints, Pose, Tail},
    roster::{self, Stats},
    vram::Vram,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::Write,
    path::Path,
};

const U16: u32 = 5123;
const I16: u32 = 5122;
const F32: u32 = 5126;
/// Moves all fighters share, and more of them for the ones only the Quest has.
const SHARED: usize = 4;
const QUEST: usize = 908;
const RATE: f32 = 60.;
const METRE: f32 = 0.001;
/// What moves less than this stays as it is at rest, in radians and in units of the disc.
const TURN: f32 = 0.001;
const SHIFT: f32 = 0.25;
/// How wide the picture with all textures of a fighter is.
const SHEET: usize = 256;

/// The parts of a file with everything but the document itself.
#[derive(Default)]
struct Glb {
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
}
impl Glb {
    fn view(&mut self, data: &[u8]) -> usize {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        self.views
            .push(json!({"buffer":0,"byteOffset":self.bin.len(),"byteLength":data.len()}));
        self.bin.extend(data);
        self.views.len() - 1
    }
    fn accessor(&mut self, data: &[u8], kind: u32, shape: &str, count: usize) -> usize {
        let view = self.view(data);
        let accessor = json!({"bufferView":view,"componentType":kind,"type":shape,"count":count});
        self.accessors.push(accessor);
        self.accessors.len() - 1
    }
    fn floats<const N: usize>(&mut self, rows: &[[f32; N]]) -> usize {
        let shape = ["", "SCALAR", "VEC2", "VEC3", "VEC4"]
            .get(N)
            .copied()
            .unwrap_or("MAT4");
        let bytes: Vec<u8> = rows
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        self.accessor(&bytes, F32, shape, rows.len())
    }
    /// The format asks for the bounds of positions and times.
    fn bounded<const N: usize>(&mut self, rows: &[[f32; N]]) -> usize {
        let index = self.floats(rows);
        let bound = |pick: fn(f32, f32) -> f32| -> Vec<f32> {
            (0..N)
                .map(|i| rows.iter().map(|r| r[i]).reduce(pick).unwrap_or(0.))
                .collect()
        };
        self.accessors[index]["min"] = json!(bound(f32::min));
        self.accessors[index]["max"] = json!(bound(f32::max));
        index
    }
    fn finish(mut self, mut document: Value) -> Vec<u8> {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        document["asset"] = json!({"version":"2.0","generator":"okconv-tobal2"});
        document["buffers"] = json!([{"byteLength":self.bin.len()}]);
        document["bufferViews"] = self.views.into();
        document["accessors"] = self.accessors.into();
        let mut text = document.to_string().into_bytes();
        text.resize(text.len().next_multiple_of(4), b' ');
        let word = |n: usize| (n as u32).to_le_bytes();
        let mut out = Vec::with_capacity(28 + text.len() + self.bin.len());
        out.extend(b"glTF");
        out.extend(word(2));
        out.extend(word(28 + text.len() + self.bin.len()));
        out.extend(word(text.len()));
        out.extend(b"JSON");
        out.extend(text);
        out.extend(word(self.bin.len()));
        out.extend(b"BIN\0");
        out.extend(self.bin);
        out
    }
}

/// The values of all animations, in a view of their own that grows with each track.
struct Tracks<'a> {
    glb: &'a mut Glb,
    view: usize,
    start: usize,
}
impl<'a> Tracks<'a> {
    fn new(glb: &'a mut Glb) -> Self {
        let view = glb.view(&[]);
        let start = glb.bin.len();
        Self { glb, view, start }
    }
    fn add(&mut self, data: impl IntoIterator<Item = u8>, mut accessor: Value) -> usize {
        accessor["bufferView"] = self.view.into();
        accessor["byteOffset"] = (self.glb.bin.len() - self.start).into();
        self.glb.bin.extend(data);
        self.glb.accessors.push(accessor);
        self.glb.accessors.len() - 1
    }
    fn turns(&mut self, turns: &[Quat]) -> usize {
        let short = |q: &Quat| q.to_array().map(|v| (v * 32767.).round() as i16);
        let accessor =
            json!({"componentType":I16,"normalized":true,"type":"VEC4","count":turns.len()});
        self.add(
            turns.iter().flat_map(short).flat_map(i16::to_le_bytes),
            accessor,
        )
    }
    /// Times, or places with three values each. The format asks for the bounds of times.
    fn floats(&mut self, values: &[f32], width: usize) -> usize {
        let mut accessor = json!({"componentType":F32,"type":"VEC3","count":values.len() / width});
        if width == 1 {
            accessor["type"] = "SCALAR".into();
            accessor["min"] = json!([values.first()]);
            accessor["max"] = json!([values.last()]);
        }
        self.add(values.iter().flat_map(|v| v.to_le_bytes()), accessor)
    }
    fn finish(self) {
        self.glb.views[self.view]["byteLength"] = (self.glb.bin.len() - self.start).into();
    }
}

/// All the pieces of texture a mesh uses in one picture: each palette of each page has a rectangle of its own.
struct Sheet {
    height: usize,
    pixels: Vec<u8>,
    /// By page and palette: what to add to a texel of the page to be in the picture.
    places: HashMap<(u16, u16), [i32; 2]>,
}
impl Sheet {
    /// The texels each page and palette is used with, as `[left, top, right, bottom]`.
    fn new(used: &BTreeMap<(u16, u16), [u8; 4]>, mem: &Vram) -> Self {
        let mut order: Vec<_> = used.iter().collect();
        order.sort_by_key(|(key, [_, top, _, bottom])| (std::cmp::Reverse(bottom - top), **key));
        // The first two rows are white, for faces that have a color only.
        let (mut x, mut y, mut row) = (0, 2, 0);
        let mut places = HashMap::new();
        let mut height = y;
        for (key, [left, top, right, bottom]) in &order {
            let size = [right - left, bottom - top].map(|n| usize::from(n) + 1);
            if x + size[0] > SHEET {
                (x, y, row) = (0, y + row, 0);
            }
            places.insert(
                **key,
                [x as i32 - i32::from(*left), y as i32 - i32::from(*top)],
            );
            x += size[0];
            row = row.max(size[1]);
            height = height.max(y + row);
        }
        let height = height.next_power_of_two();
        let mut pixels = vec![0; SHEET * height * 4];
        pixels[..SHEET * 2 * 4].fill(255);
        for (key, [left, top, right, bottom]) in order {
            let texels = mem.sampler(key.0, key.1);
            let [dx, dy] = places[key];
            for v in *top..=*bottom {
                for u in *left..=*right {
                    // (a zero word is transparent)
                    let word = texels.texel(u, v);
                    let channel = |shift: u16| {
                        let c = (word >> shift & 31) as u8;
                        c << 3 | c >> 2
                    };
                    let at = (i32::from(v) + dy) as usize * SHEET + (i32::from(u) + dx) as usize;
                    let alpha = if word == 0 { 0 } else { 255 };
                    pixels[4 * at..][..4].copy_from_slice(&[
                        channel(0),
                        channel(5),
                        channel(10),
                        alpha,
                    ]);
                }
            }
        }
        Self {
            height,
            pixels,
            places,
        }
    }
    fn at(&self, key: Option<(u16, u16)>, [u, v]: [u8; 2]) -> [f32; 2] {
        let [dx, dy] = key.map_or([0; 2], |key| self.places[&key]);
        [
            ((i32::from(u) + dx) as f32 + 0.5) / SHEET as f32,
            ((i32::from(v) + dy) as f32 + 0.5) / self.height as f32,
        ]
    }
    fn png(self) -> Result<Vec<u8>> {
        let picture =
            image::RgbaImage::from_raw(SHEET as u32, self.height as u32, self.pixels).unwrap();
        let mut out = std::io::Cursor::new(vec![]);
        picture.write_to(&mut out, image::ImageFormat::Png)?;
        Ok(out.into_inner())
    }
}

/// One corner of a triangle, as far as it matters whether two are the same.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Corner {
    vertex: usize,
    normal: [i32; 3],
    color: [u8; 3],
    key: Option<(u16, u16)>,
    uv: [u8; 2],
}
struct Mesh<'a> {
    geometry: Geometry<'a>,
    triangles: Vec<[Corner; 3]>,
}
impl<'a> Mesh<'a> {
    fn new(geometry: Geometry<'a>) -> Self {
        let mut triangles = vec![];
        for face in &geometry.faces {
            let data = match face.opcode {
                28..=31 => face.packet.get(8..),
                34 | 35 => face.packet.get(4..),
                _ => None,
            };
            let half = |i: usize| data.map(|d| u16::from_le_bytes([d[i], d[i + 1]]));
            let key = half(6).zip(half(2));
            let corners: Vec<_> = face
                .indices()
                .iter()
                .enumerate()
                .map(|(i, &vertex)| {
                    let v = &geometry.vertices[vertex];
                    Corner {
                        vertex,
                        normal: face.normal.or(v.normal).unwrap_or_default(),
                        color: face.shades[i]
                            .or(face.color)
                            .or(v.color)
                            .unwrap_or([128; 3]),
                        key,
                        uv: data.map_or([0; 2], |d| {
                            let at = [0, 4, 8, 10][i];
                            [d[at], d[at + 1]]
                        }),
                    }
                })
                .collect();
            match corners[..] {
                [a, b, c, d] => triangles.extend([[a, b, d], [b, c, d]]),
                [a, b, c] => triangles.push([a, b, c]),
                _ => {}
            }
        }
        triangles.retain(|[a, b, c]| {
            a.vertex != b.vertex && b.vertex != c.vertex && a.vertex != c.vertex
        });
        Self {
            geometry,
            triangles,
        }
    }
    fn used(&self) -> BTreeMap<(u16, u16), [u8; 4]> {
        let mut used = BTreeMap::new();
        for corner in self.triangles.iter().flatten() {
            let Some(key) = corner.key else { continue };
            let [u, v] = corner.uv;
            let [left, top, right, bottom] = used.entry(key).or_insert([u, v, u, v]);
            (*left, *right) = (u.min(*left), u.max(*right));
            (*top, *bottom) = (v.min(*top), v.max(*bottom));
        }
        used
    }
}

/// The joints a mesh needs, and those they hang on.
struct Skeleton {
    joints: Vec<usize>,
    parents: Vec<Option<usize>>,
    /// The node of each joint.
    nodes: [usize; rig::JOINTS],
}
impl Skeleton {
    fn new(bones: impl Iterator<Item = usize>, figure: &Figure<'_>) -> Self {
        let parent = |joint| rig::parent(joint, figure.frame.neck);
        let mut joints = BTreeSet::from([0]);
        for bone in bones {
            let mut next = Some(usize::from(rig::DRAWN[bone]));
            while let Some(joint) = next.filter(|&j| joints.insert(j)) {
                next = parent(joint);
            }
        }
        let joints: Vec<_> = joints.into_iter().collect();
        let mut nodes = [0; rig::JOINTS];
        for (i, &joint) in joints.iter().enumerate() {
            nodes[joint] = i;
        }
        let parents = joints
            .iter()
            .map(|&j| parent(j).map(|p| nodes[p]))
            .collect();
        Self {
            joints,
            parents,
            nodes,
        }
    }
    /// How each node is placed in the one it hangs on.
    fn local(&self, all: &Joints) -> Vec<(Quat, Vec3)> {
        let place = |i: usize| all[self.joints[i]];
        (0..self.joints.len())
            .map(|i| {
                let own = match self.parents[i] {
                    Some(p) => place(p).inverse() * place(i),
                    None => place(i),
                };
                (
                    Quat::from_mat3a(&own.matrix3).normalize(),
                    own.translation.into(),
                )
            })
            .collect()
    }
}

/// A clip and the first of the moves that play it.
struct Move<'a> {
    name: String,
    clip: Clip<'a>,
    flags: u32,
    markers: [u8; 3],
}
struct Moves<'a> {
    bank: Bank<'a>,
    directory: Directory<'a>,
}
impl<'a> Moves<'a> {
    fn read(blocks: &[&'a [u8]]) -> Result<Self> {
        let block = |i: usize| blocks.get(i).copied().context("missing moves");
        let bank = Bank::read(block(2)?)?;
        let directory = Directory::read(block(1)?, bank.count())?;
        Ok(Self { bank, directory })
    }
    fn one(&self, action: &Action<'_>, name: String) -> Result<Move<'a>> {
        Ok(Move {
            name,
            clip: self.bank.clip(action.clip)?,
            flags: action.flags,
            markers: action.markers,
        })
    }
    fn all(&self, tables: &Tables<'a>) -> Result<Vec<Move<'a>>> {
        let mut seen = BTreeSet::new();
        let mut moves = vec![];
        for id in self.directory.ids() {
            let action = self.directory.action(id, tables)?;
            if seen.insert(action.clip) {
                moves.push(self.one(&action, format!("move {id}"))?);
            }
        }
        Ok(moves)
    }
}

/// Where a fighter is at each frame of a move.
fn play(figure: &Figure<'_>, step: &Move<'_>, creature: bool) -> Result<Vec<Joints>> {
    let mut values = [0; motion::MAX_CHANNELS];
    let mut tail = Tail::default();
    // (0x8004757c: a crouching move, and nobody of the first ten)
    let lifted = creature && step.flags & 8 != 0;
    (0..=step.clip.end_tick)
        .map(|tick| {
            let values = motion::sample(&step.clip, tick, &mut values)?;
            let pose = Pose::read(step.clip.flags, values)?;
            Ok(figure.solve(&pose, &mut tail, usize::from(tick) + 1, lifted))
        })
        .collect()
}
/// Colors are linear in this format. Those of the disc are not, and 128 leaves a texture as it is.
fn linear(color: u8, textured: bool) -> f32 {
    let c = (f32::from(color) / if textured { 128. } else { 255. }).min(1.);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}
/// The angle between two turns. (The arc cosine says nothing about small ones.)
fn apart(a: Quat, b: Quat) -> f32 {
    let q = a.conjugate() * b;
    2. * q.xyz().length().atan2(q.w.abs())
}

/// The first of `moves` is how the fighter stands.
fn figure(
    name: &str,
    figure: &Figure<'_>,
    creature: bool,
    mesh: &Mesh<'_>,
    mem: &Vram,
    moves: &[Move<'_>],
) -> Result<Vec<u8>> {
    let vertices = &mesh.geometry.vertices;
    ensure!(
        vertices.iter().all(|v| v.bone < rig::BONES),
        "unknown joint"
    );
    let corners = || mesh.triangles.iter().flatten();
    let skeleton = Skeleton::new(corners().map(|c| vertices[c.vertex].bone), figure);
    let stance = play(
        figure,
        moves.first().context("a fighter without moves")?,
        creature,
    )?[0];
    let rest = skeleton.local(&stance);
    // The rest pose as the nodes have it, so that both are exactly the same.
    let mut placed: Vec<Affine3A> = vec![Affine3A::IDENTITY; rest.len()];
    fn place(
        i: usize,
        s: &Skeleton,
        rest: &[(Quat, Vec3)],
        placed: &mut Vec<Affine3A>,
    ) -> Affine3A {
        let own = Affine3A::from_rotation_translation(rest[i].0, rest[i].1);
        placed[i] = match s.parents[i] {
            Some(p) => place(p, s, rest, placed) * own,
            None => own,
        };
        placed[i]
    }
    for i in 0..rest.len() {
        place(i, &skeleton, &rest, &mut placed);
    }

    let mut glb = Glb::default();
    let sheet = Sheet::new(&mesh.used(), mem);
    let mut index = HashMap::new();
    let mut order = vec![];
    let mut indices: Vec<u8> = vec![];
    let world = |c: &Corner| {
        let v = &vertices[c.vertex];
        let node = skeleton.nodes[usize::from(rig::DRAWN[v.bone])];
        let vector = |v: [i32; 3]| Vec3::from_array(v.map(|n| n as f32));
        (
            node,
            placed[node].transform_point3(vector(v.position)),
            placed[node]
                .transform_vector3(vector(c.normal))
                .normalize_or(Vec3::Y),
        )
    };
    for triangle in &mesh.triangles {
        let mut triangle = *triangle;
        // The game draws both sides. Here the front is where the normals point.
        let [a, b, c] = triangle.each_ref().map(world);
        if (b.1 - a.1).cross(c.1 - a.1).dot(a.2 + b.2 + c.2) < 0. {
            triangle.swap(1, 2);
        }
        for corner in triangle {
            let next = order.len();
            let i = *index.entry(corner).or_insert(next);
            if i == next {
                order.push(corner);
            }
            indices.extend(u16::try_from(i)?.to_le_bytes());
        }
    }
    let placed_corners: Vec<_> = order.iter().map(world).collect();
    // The game looks along -Z, this format along +Z. The mesh is stored as it stands at rest.
    let front = Affine3A::from_scale_rotation_translation(
        Vec3::splat(METRE),
        Quat::from_array([0., 1., 0., 0.]),
        Vec3::ZERO,
    );
    let positions: Vec<_> = placed_corners
        .iter()
        .map(|c| front.transform_point3(c.1).to_array())
        .collect();
    let normals: Vec<_> = placed_corners
        .iter()
        .map(|c| front.transform_vector3(c.2).normalize().to_array())
        .collect();
    let uvs: Vec<_> = order.iter().map(|c| sheet.at(c.key, c.uv)).collect();
    let colors: Vec<_> = order
        .iter()
        .map(|c| c.color.map(|v| linear(v, c.key.is_some())))
        .collect();
    let joints: Vec<u8> = placed_corners
        .iter()
        .flat_map(|c| [c.0 as u16, 0, 0, 0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let weights = vec![[1., 0., 0., 0.]; order.len()];
    let inverse: Vec<[f32; 16]> = placed
        .iter()
        .map(|m| glam::Mat4::from((front * *m).inverse()).to_cols_array())
        .collect();
    let first = glb.views.len();
    let attributes = json!({
        "POSITION": glb.bounded(&positions),
        "NORMAL": glb.floats(&normals),
        "TEXCOORD_0": glb.floats(&uvs),
        "COLOR_0": glb.floats(&colors),
        "JOINTS_0": glb.accessor(&joints, U16, "VEC4", order.len()),
        "WEIGHTS_0": glb.floats(&weights),
    });
    let faces = glb.accessor(&indices, U16, "SCALAR", indices.len() / 2);
    // (what a view is for: vertices, and at the end the corners of the faces)
    for view in &mut glb.views[first..] {
        view["target"] = 34962.into();
    }
    if let Some(view) = glb.views.last_mut() {
        view["target"] = 34963.into();
    }
    let inverse = glb.floats(&inverse);
    let picture = glb.view(&sheet.png()?);

    // All tracks are in one view, as there are thousands of them.
    let mut tracks = Tracks::new(&mut glb);
    let (mut animations, mut clocks) = (vec![], HashMap::new());
    for step in moves {
        let frames: Vec<_> = play(figure, step, creature)?
            .iter()
            .map(|all| skeleton.local(all))
            .collect();
        let count = frames.len();
        let clock = *clocks.entry(count).or_insert_with(|| {
            let times: Vec<_> = (0..count).map(|i| i as f32 / RATE).collect();
            tracks.floats(&times, 1)
        });
        let mut moving: Vec<(usize, &str, usize)> = vec![];
        for (node, rest) in rest.iter().enumerate() {
            let mut last = rest.0;
            let turns: Vec<_> = frames
                .iter()
                .map(|f| {
                    // (the same turn has two signs, and only one of them is close to the frame before)
                    let q = f[node].0;
                    last = if q.dot(last) < 0. { -q } else { q };
                    last
                })
                .collect();
            if turns.iter().any(|q| apart(*q, rest.0) > TURN) {
                moving.push((node, "rotation", tracks.turns(&turns)));
            }
            // (an animation has at least one track)
            let none = node + 1 == skeleton.joints.len() && moving.is_empty();
            if none || frames.iter().any(|f| f[node].1.distance(rest.1) > SHIFT) {
                let places: Vec<_> = frames.iter().flat_map(|f| f[node].1.to_array()).collect();
                moving.push((node, "translation", tracks.floats(&places, 3)));
            }
        }
        let samplers: Vec<_> = moving
            .iter()
            .map(|t| json!({"input":clock,"output":t.2}))
            .collect();
        let channels: Vec<_> = moving
            .iter()
            .enumerate()
            .map(|(i, t)| json!({"sampler":i,"target":{"node":t.0,"path":t.1}}))
            .collect();
        animations.push(
            json!({"name":step.name,"samplers":samplers,"channels":channels,
            "extras":{"flags":step.flags,"markers":step.markers}}),
        );
    }
    tracks.finish();

    let mut nodes: Vec<_> = rest
        .iter()
        .enumerate()
        .map(|(i, (turn, at))| {
            let mut node = json!({"name":rig::name(skeleton.joints[i]),"rotation":turn.to_array(),"translation":at.to_array()});
            let children: Vec<_> = (0..rest.len()).filter(|&c| skeleton.parents[c] == Some(i)).collect();
            if !children.is_empty() {
                node["children"] = json!(children);
            }
            node
        })
        .collect();
    let count = nodes.len();
    nodes.push(
        json!({"name":name,"rotation":[0,1,0,0],"scale":[METRE, METRE, METRE],"children":[0]}),
    );
    nodes.push(json!({"name":"mesh","mesh":0,"skin":0}));
    Ok(glb.finish(json!({
        "scene":0,
        "scenes":[{"name":name,"nodes":[count,count + 1]}],
        "nodes":nodes,
        "skins":[{"skeleton":count,"joints":(0..count).collect::<Vec<_>>(),"inverseBindMatrices":inverse}],
        "meshes":[{"name":name,"primitives":[{"attributes":attributes,"indices":faces,"material":0}]}],
        "materials":[{"name":name,"doubleSided":true,"alphaMode":"MASK","alphaCutoff":0.5,
            "pbrMetallicRoughness":{"baseColorTexture":{"index":0},"metallicFactor":0,"roughnessFactor":1}}],
        "textures":[{"source":0,"sampler":0}],
        "samplers":[{"magFilter":9728,"minFilter":9728,"wrapS":33071,"wrapT":33071}],
        "images":[{"bufferView":picture,"mimeType":"image/png"}],
        "animations":animations,
    })))
}

/// The file as a script, compressed and in letters.
fn script(model: usize, glb: &[u8]) -> Result<String> {
    let mut packed = GzEncoder::new(vec![], Compression::default());
    packed.write_all(glb)?;
    let letters = BASE64.encode(packed.finish()?);
    Ok(format!("window.tobalMotion({model},\"{letters}\");\n"))
}

/// Every battle model with the moves of its fighter, and a last one with those everybody shares. The gallery cannot
/// open a GLB from a local page, so that a script has the same bytes. Returns what the manifest says about
/// each model.
pub fn export(
    out: &Path,
    archive: &[u8],
    exe: &[u8],
    index: &pack::Index,
) -> Result<BTreeMap<usize, Value>> {
    let packed = ok_tobal2_converter::play::action_tables(exe)?;
    let tables = Tables::read(&packed)?;
    let table = ok_tobal2_converter::bodies::extract(exe)?;
    let bodies = Bodies::read(&table)?;
    let blocks = |id: usize| -> Result<Vec<&[u8]>> {
        let record = index.records.get(id).context("missing record")?;
        Ok(pack::parts(record.bytes(archive)?))
    };
    let shared = [SHARED, QUEST].map(|id| Moves::read(&blocks(id)?));
    let [common, quest] = shared;
    let (common, quest) = (common?, quest?);
    let mut jobs = BTreeMap::new();
    for (slot, fighter) in roster::parse(&roster::catalog(exe)?)?
        .into_iter()
        .enumerate()
    {
        for model in fighter.models {
            jobs.entry(model).or_insert((slot, fighter.clone()));
        }
    }
    let one = |model: usize, slot: usize, fighter: &roster::Character| -> Result<Value> {
        let files = blocks(model)?;
        let file = |i: usize| files.get(i).copied().context("missing model");
        let (body, pixels) = (rle::decode(file(0)?)?, rle::decode(file(2)?)?);
        let stats = Stats::read(file(4)?, &body)?;
        let (own, geometry): (Dimensions, _) = Geometry::fighter(&body).context("no mesh")?;
        let mut mem = Vram::default();
        if pixels != [0; 4] {
            mem.upload(&pixels)?;
        }
        let shape = Figure {
            own: &own,
            frame: bodies.frame(roster::disc_id(slot)),
            scale: stats.scale,
        };
        let bank = blocks(fighter.bank.into())?;
        let commands = bank.first().context("missing commands")?;
        let idle = u16::from_le_bytes(commands.get(..2).context("missing stance")?.try_into()?);
        let own_moves = Moves::read(&bank)?;
        let source = [&own_moves, &quest, &common]
            .into_iter()
            .find(|m| m.directory.ids().contains(&idle))
            .context("unknown stance")?;
        let mut moves =
            vec![source.one(&source.directory.action(idle, &tables)?, "stance".into())?];
        moves.extend(own_moves.all(&tables)?);
        // The first fighter of each kind also shows what all of them share.
        if model == roster::STARTERS[0].models[0] {
            moves.extend(common.all(&tables)?);
        } else if slot == roster::QUEST_START {
            moves.extend(quest.all(&tables)?);
        }
        let creature = slot >= roster::STARTERS.len();
        let mesh = Mesh::new(geometry);
        let glb = figure(&fighter.name, &shape, creature, &mesh, &mem, &moves)?;
        let path = format!("motions/{model:04}.glb");
        fs::write(out.join(&path), &glb)?;
        fs::write(
            out.join(format!("motions/{model:04}.js")),
            script(model, &glb)?,
        )?;
        Ok(json!({"glb":path,"bytes":glb.len(),"moves":moves.len()}))
    };
    let jobs: Vec<_> = jobs.into_iter().collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|scope| {
        let work = || -> Result<Vec<(usize, Value)>> {
            let mut done = vec![];
            while let Some((model, (slot, fighter))) =
                jobs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
            {
                let item = one(*model, *slot, fighter)
                    .with_context(|| format!("moves of {} ({model})", fighter.name))?;
                done.push((*model, item));
            }
            Ok(done)
        };
        let workers: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        let mut all = BTreeMap::new();
        for worker in workers {
            all.extend(worker.join().expect("a worker does not panic")?);
        }
        Ok(all)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn textures_keep_their_palettes_apart_and_a_plain_color_is_white() -> Result<()> {
        // One texel with number 1, and two palettes that have another color for it.
        let mut mem = Vram::default();
        let mut transfers = vec![2, 0, 0, 0];
        for (x, y, w, words) in [
            (64u16, 0u16, 1u16, vec![0x0010u16]),
            (0, 400, 32, {
                let mut colors = vec![0; 32];
                (colors[1], colors[17]) = (31, 31 << 10);
                colors
            }),
        ] {
            for v in [x, y, 0, 0, w, 1].into_iter().chain(words) {
                transfers.extend(v.to_le_bytes());
            }
        }
        mem.upload(&transfers)?;
        let clut = 400 << 6;
        let used = BTreeMap::from([((1, clut), [0, 0, 1, 0]), ((1, clut + 1), [0, 0, 1, 0])]);
        let sheet = Sheet::new(&used, &mem);
        assert!(sheet.height.is_power_of_two());
        let texel = |key, uv| {
            let [u, v] = sheet.at(key, uv);
            let at = (v * sheet.height as f32) as usize * SHEET + (u * SHEET as f32) as usize;
            sheet.pixels[4 * at..][..4].to_vec()
        };
        assert_eq!(texel(Some((1, clut)), [1, 0]), [255, 0, 0, 255]);
        assert_eq!(texel(Some((1, clut + 1)), [1, 0]), [0, 0, 255, 255]);
        assert_eq!(texel(Some((1, clut)), [0, 0]), [0; 4]);
        assert_eq!(texel(None, [0, 0]), [255; 4]);
        Ok(())
    }
    #[test]
    fn a_file_says_how_long_its_parts_are() {
        let mut glb = Glb::default();
        glb.view(&[1, 2, 3]);
        let mut tracks = Tracks::new(&mut glb);
        assert_eq!(tracks.floats(&[0., 0.5], 1), 0);
        assert_eq!(tracks.turns(&[Quat::IDENTITY; 2]), 1);
        tracks.finish();
        let file = glb.finish(json!({"scene":0}));
        let word = |at: usize| u32::from_le_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!(
            (&file[..4], word(4), word(8)),
            (&b"glTF"[..], 2, file.len())
        );
        let text = word(12);
        let document: Value = serde_json::from_slice(&file[20..20 + text]).unwrap();
        assert_eq!(word(20 + text), file.len() - text - 28);
        assert_eq!(document["buffers"][0]["byteLength"], word(20 + text));
        assert_eq!(
            document["bufferViews"][1],
            json!({"buffer":0,"byteOffset":4,"byteLength":24})
        );
        assert_eq!(document["accessors"][0]["max"], json!([0.5]));
        assert_eq!(document["accessors"][1]["byteOffset"], 8);
    }
}
